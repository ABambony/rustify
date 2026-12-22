//! RawCoreStreamSegment reporting so Spotify records local playback in recently-played.
use super::*;
use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
use rustify_core::user_data::data_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const URL: &str = "https://spclient.wg.spotify.com/gabo-receiver-service/v3/events/";
const CLIENT_ID: [u8; 16] = [
    0x65, 0xb7, 0x08, 0x07, 0x3f, 0xc0, 0x48, 0x0e, 0xa9, 0x2a, 0x07, 0x72, 0x33, 0xca, 0x87, 0xbd,
];
const OPAQUE1: [u8; 16] = [
    0x0a, 0x07, 0xd9, 0x39, 0x03, 0xe0, 0x15, 0x95, 0xd9, 0x71, 0xcb, 0x1c, 0xa5, 0x1a, 0xa7, 0xe2,
];
const OPAQUE2: [u8; 16] = [
    0x77, 0xf2, 0x8d, 0x8c, 0x88, 0x29, 0xe7, 0x30, 0x8b, 0x3d, 0x0a, 0xec, 0xa5, 0xcf, 0xa6, 0x42,
];
const OPAQUE3: [u8; 16] = [
    0x4c, 0x26, 0x9c, 0xe7, 0xad, 0xd4, 0x77, 0x76, 0xa4, 0x1a, 0xf1, 0x4c, 0xf6, 0x8d, 0x9c, 0xac,
];

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    installation_id: String,
    sequence: u64,
}

#[derive(Clone)]
pub struct Sender {
    session: AuthSession,
    http: reqwest::Client,
    device_id: String,
    install: [u8; 16],
    saved: Arc<Mutex<Saved>>,
}

pub struct PlayReport {
    pub track_uri: String,
    pub context_uri: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub duration_ms: u64,
}

struct Playing {
    track_uri: String,
    context_uri: String,
    finished_serial: u64,
    context_index: usize,
    listened_ms: u64,
    duration_ms: u64,
    last_tick: Instant,
    was_playing: bool,
}

pub struct PlayTracker {
    current: Option<Playing>,
}

impl PlayTracker {
    pub fn new() -> Self {
        Self { current: None }
    }

    pub fn observe(&mut self, s: &PlayerState, now: Instant, wall_ms: u64) -> Option<PlayReport> {
        let uri = s.now_playing.as_ref().map(|t| t.uri.clone());
        let valid = uri.as_deref().is_some_and(reportable);
        let context = if s.context_uri.starts_with("spotify:")
            && !s.context_uri.starts_with("spotify:local")
        {
            s.context_uri.clone()
        } else {
            uri.clone().unwrap_or_default()
        };
        let same = valid
            && self.current.as_ref().is_some_and(|c| {
                Some(c.track_uri.as_str()) == uri.as_deref()
                    && c.finished_serial == s.finished_serial
                    && c.context_index == s.context_index
                    && c.context_uri == context
            });
        let playing = s.is_playing() && !s.audio_loading;
        let mut report = None;
        if let Some(mut cur) = self.current.take() {
            let elapsed = now.saturating_duration_since(cur.last_tick).as_millis() as u64;
            if cur.was_playing {
                cur.listened_ms = cur.listened_ms.saturating_add(elapsed);
            }
            if same {
                cur.duration_ms = s.duration_ms;
                cur.last_tick = now;
                cur.was_playing = playing;
                self.current = Some(cur);
                return None;
            }
            if cur.was_playing && should_report(cur.listened_ms, cur.duration_ms) {
                report = Some(PlayReport {
                    track_uri: cur.track_uri,
                    context_uri: cur.context_uri,
                    start_ms: wall_ms.saturating_sub(cur.listened_ms),
                    end_ms: wall_ms,
                    duration_ms: cur.listened_ms.max(1),
                });
            }
        }
        if valid {
            let track_uri = uri.unwrap();
            self.current = Some(Playing {
                context_uri: if context.is_empty() {
                    track_uri.clone()
                } else {
                    context
                },
                track_uri,
                finished_serial: s.finished_serial,
                context_index: s.context_index,
                listened_ms: 0,
                duration_ms: s.duration_ms,
                last_tick: now,
                was_playing: playing,
            });
        }
        report
    }
}

fn reportable(uri: &str) -> bool {
    uri.starts_with("spotify:track:") || uri.starts_with("spotify:episode:")
}

fn should_report(listened_ms: u64, duration_ms: u64) -> bool {
    listened_ms >= 30_000 || (duration_ms > 0 && listened_ms.saturating_mul(2) >= duration_ms)
}

impl Sender {
    pub fn new(session: &AuthSession, http: reqwest::Client, device_id: &str) -> Self {
        let path = data_dir().join("event_sender.json");
        let mut saved = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Saved>(&b).ok())
            .unwrap_or_default();
        let mut install = decode_hex16(&saved.installation_id);
        if install.is_none() {
            let bytes = Uuid::new_v4().into_bytes();
            let mut id = [0u8; 16];
            id.copy_from_slice(&bytes);
            install = Some(id);
            saved.installation_id = hex(&id);
        }
        if saved.sequence == 0 {
            saved.sequence = 1;
        }
        let install = install.unwrap();
        let _ = fs::write(&path, serde_json::to_vec(&saved).unwrap_or_default());
        Self {
            session: session.clone(),
            http,
            device_id: device_id.into(),
            install,
            saved: Arc::new(Mutex::new(saved)),
        }
    }

    pub fn report(&self, report: PlayReport) {
        let sender = self.clone();
        tokio::spawn(async move { sender.send(report).await });
    }

    async fn send(&self, report: PlayReport) {
        let Some(username) = self.session.username().filter(|u| !u.is_empty()) else {
            return;
        };
        let Ok(token) = self.session.token().await else {
            return;
        };
        let seq = {
            let mut saved = self.saved.lock().unwrap_or_else(|e| e.into_inner());
            let seq = saved.sequence.max(1);
            saved.sequence = saved.sequence.wrapping_add(1).max(1);
            let path = data_dir().join("event_sender.json");
            let _ = fs::write(&path, serde_json::to_vec(&*saved).unwrap_or_default());
            seq
        };
        let mut seq_input = Vec::with_capacity(self.install.len() + 1 + username.len());
        seq_input.extend_from_slice(&self.install);
        seq_input.push(b'_');
        seq_input.extend_from_slice(username.as_bytes());
        let sequence_id = digest(&SHA1_FOR_LEGACY_USE_ONLY, &seq_input);
        let body = event_body(
            &report,
            &self.device_id,
            &self.install,
            sequence_id.as_ref(),
            seq,
        );
        let result = self
            .http
            .post(URL)
            .bearer_auth(&token)
            .header("Content-Type", "application/x-protobuf")
            .header("Accept", "application/x-protobuf")
            .body(body)
            .send()
            .await;
        match result {
            Ok(r) if r.status().is_success() => {}
            Ok(r) => {
                #[cfg(not(test))]
                super::diagnostic("History HTTP", r.status().as_u16() as u64);
            }
            Err(_) => {
                #[cfg(not(test))]
                super::diagnostic("History HTTP", 0);
            }
        }
    }
}

fn event_body(
    r: &PlayReport,
    device_id: &str,
    install: &[u8; 16],
    sequence_id: &[u8],
    sequence: u64,
) -> Vec<u8> {
    let mut env = Vec::new();
    put_str(&mut env, 2, "RawCoreStreamSegment");
    ctx(&mut env, "message", &core_data(r, device_id));
    let mut client = Vec::new();
    put_bytes(&mut client, 1, &CLIENT_ID);
    ctx(&mut env, "context_client_id", &client);
    let mut inst = Vec::new();
    put_bytes(&mut inst, 1, install);
    ctx(&mut env, "context_installation_id", &inst);
    ctx(&mut env, "context_application_desktop", &app_desktop());
    ctx(&mut env, "context_device_desktop", &device_desktop());
    let mut clock = Vec::new();
    put_varint_field(&mut clock, 1, 312);
    put_varint_field(&mut clock, 2, 470_130_752);
    ctx(&mut env, "context_monotonic_clock", &clock);
    let mut sdk = Vec::new();
    put_str(
        &mut sdk,
        1,
        "0.9.4-rl-essopt-loginsend-onlinesend-bcdsend-heartbeat300.0s/30.0s-modern-payload125kB-batch100",
    );
    put_str(&mut sdk, 2, "cpp");
    ctx(&mut env, "context_sdk", &sdk);
    ctx(&mut env, "context_client_context_id", &[]);
    let mut time = Vec::new();
    put_varint_field(&mut time, 1, r.end_ms);
    ctx(&mut env, "context_time", &time);
    put_bytes(&mut env, 4, sequence_id);
    put_varint_field(&mut env, 5, sequence);
    let mut body = Vec::new();
    put_bytes(&mut body, 1, &env);
    body
}

fn app_desktop() -> Vec<u8> {
    let mut v = Vec::new();
    put_str(&mut v, 1, env!("CARGO_PKG_VERSION"));
    put_varint_field(&mut v, 2, 0);
    put_bytes(&mut v, 3, &OPAQUE3);
    v
}

fn device_desktop() -> Vec<u8> {
    let mut v = Vec::new();
    put_str(
        &mut v,
        1,
        if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        },
    );
    put_str(&mut v, 2, "Rustify");
    put_str(&mut v, 3, "PC");
    put_str(&mut v, 4, "");
    put_str(&mut v, 5, "");
    v
}

fn core_data(r: &PlayReport, device_id: &str) -> Vec<u8> {
    let dur = r.duration_ms.max(1);
    let start = r.start_ms;
    let end = r.end_ms;
    let mut d = Vec::new();
    put_bytes(&mut d, 1, &OPAQUE1);
    put_varint_field(&mut d, 2, 0);
    put_varint_field(&mut d, 3, dur);
    put_varint_field(&mut d, 4, dur);
    put_str(&mut d, 5, "fwdbtn");
    put_str(&mut d, 6, "fwdbtn");
    put_fixed64(&mut d, 7, 1.0f64.to_bits());
    put_varint_field(&mut d, 8, start);
    put_varint_field(&mut d, 9, end);
    put_varint_field(&mut d, 10, 0);
    put_varint_field(&mut d, 11, 0);
    put_varint_field(&mut d, 12, 0);
    put_str(&mut d, 13, "audio");
    put_varint_field(&mut d, 14, 6_007_200_000_000_000);
    put_str(&mut d, 15, &r.track_uri);
    put_varint_field(&mut d, 16, 470_107_845);
    put_varint_field(&mut d, 17, 470_130_752);
    put_varint_field(&mut d, 18, 1);
    put_str(&mut d, 19, "context");
    put_str(&mut d, 20, "boombox");
    put_str(&mut d, 21, "");
    put_bytes(&mut d, 22, &OPAQUE2);
    put_str(&mut d, 23, "");
    put_str(&mut d, 24, "");
    put_str(&mut d, 25, &r.context_uri);
    put_varint_field(&mut d, 26, start);
    put_varint_field(&mut d, 27, end);
    put_varint_field(&mut d, 28, 0);
    put_varint_field(&mut d, 30, 0);
    put_str(&mut d, 31, "unknown");
    put_varint_field(&mut d, 33, dur);
    put_varint_field(&mut d, 34, dur);
    put_varint_field(&mut d, 36, 0);
    put_bytes(&mut d, 38, &OPAQUE3);
    put_str(&mut d, 39, "list-player");
    put_str(&mut d, 40, &r.context_uri);
    put_str(&mut d, 43, "speaker");
    put_str(&mut d, 44, "unknown");
    for f in [45, 46, 47, 48, 50, 51, 54] {
        put_varint_field(&mut d, f, 0);
    }
    put_str(&mut d, 56, "Vorbis 160 kbps");
    put_str(&mut d, 58, "none");
    put_str(&mut d, 59, "app_integration");
    put_str(&mut d, 62, "partner_api_client");
    put_str(&mut d, 63, "partner_api_client");
    put_str(&mut d, 64, "5KxtNaVMeuins1PBBJ1Xmo");
    put_str(&mut d, 65, "ssp~06632f296dfe70e75f1dc056df71039fa71f");
    put_str(&mut d, 66, "");
    put_str(&mut d, 67, "");
    put_varint_field(&mut d, 70, 1);
    put_varint_field(&mut d, 71, 0);
    put_varint_field(&mut d, 72, 1);
    put_varint_field(&mut d, 73, start);
    for f in [74, 76, 77, 78] {
        put_varint_field(&mut d, f, 0);
    }
    put_str(&mut d, 79, "spotify");
    put_str(&mut d, 80, "PC desktop");
    put_str(&mut d, 81, "computer");
    put_str(&mut d, 82, "");
    put_str(&mut d, 84, "local");
    put_str(&mut d, 87, "fwdbtn");
    put_str(&mut d, 88, device_id);
    d
}

fn ctx(out: &mut Vec<u8>, name: &str, data: &[u8]) {
    let mut f = Vec::new();
    put_str(&mut f, 1, name);
    put_bytes(&mut f, 2, data);
    put_bytes(out, 3, &f);
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn put_key(out: &mut Vec<u8>, field: u32, wire: u8) {
    put_varint(out, ((field as u64) << 3) | wire as u64);
}

fn put_varint_field(out: &mut Vec<u8>, field: u32, v: u64) {
    put_key(out, field, 0);
    put_varint(out, v);
}

fn put_bytes(out: &mut Vec<u8>, field: u32, data: &[u8]) {
    put_key(out, field, 2);
    put_varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

fn put_str(out: &mut Vec<u8>, field: u32, s: &str) {
    put_bytes(out, field, s.as_bytes());
}

fn put_fixed64(out: &mut Vec<u8>, field: u32, v: u64) {
    put_key(out, field, 1);
    out.extend_from_slice(&v.to_le_bytes());
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn decode_hex16(s: &str) -> Option<[u8; 16]> {
    if s.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for i in 0..16 {
        out[i] = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}
