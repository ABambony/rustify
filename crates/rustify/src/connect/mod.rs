//! Same-account Spotify Connect receiver. No LAN listener or pairing credentials.
mod commands;
mod state;
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{SinkExt, StreamExt};
include!(concat!(env!("OUT_DIR"), "/connect/mod.rs"));
use protobuf::{Message, MessageField};
use serde_json::{json, Value};
use std::io::Read;
use tokio::sync::watch;
use tokio::time::timeout;
use tokio_tungstenite::{
    connect_async, tungstenite::Message as Frame, MaybeTlsStream, WebSocketStream,
};
use uuid::Uuid;
use wire::*;

const BASE: &str = "https://spclient.wg.spotify.com/connect-state/v1";
type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;
type Result<T> = std::result::Result<T, &'static str>;

fn timestamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

// Only static labels and numbers. Transport errors may contain the access token.
fn diagnostic(event: &'static str, detail: u64) {
    use std::io::Write;
    if cfg!(test) {
        return;
    }
    let path = user_data::data_dir().join("connect.log");
    let reset = path.metadata().is_ok_and(|m| m.len() >= 64 * 1024);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(reset)
        .append(!reset)
        .open(path)
    {
        let _ = writeln!(file, "{} {event} {detail}", timestamp());
    }
}

fn device(id: &str, volume: f32) -> DeviceInfo {
    DeviceInfo {
        name: "Rustify".into(),
        device_id: id.into(),
        device_type: DeviceType::COMPUTER.into(),
        device_software_version: env!("CARGO_PKG_VERSION").into(),
        spirc_version: "3.2.6".into(),
        volume: (volume.clamp(0., 1.) * 65535.).round() as u32,
        can_play: true,
        // Keep Connect control while Spotify/Discord do not mirror playback
        // as a separate "Listening Spotify" activity.
        is_private_session: true,
        capabilities: MessageField::some(Capabilities {
            can_be_player: true,
            is_controllable: true,
            is_observable: true,
            volume_steps: 100,
            command_acks: true,
            needs_full_player_state: true,
            supports_playlist_v2: true,
            supports_transfer_command: true,
            supports_command_request: true,
            supports_set_options_command: true,
            supports_gzip_pushes: true,
            supports_ping_request: true,
            supported_types: vec!["audio/track".into(), "audio/episode".into()],
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn payload(value: &Value) -> Option<Vec<u8>> {
    const LIMIT: usize = 2 * 1024 * 1024;
    let encoded = value.as_str()?;
    if encoded.len() > LIMIT * 2 {
        return None;
    }
    let data = STANDARD.decode(encoded).ok()?;
    if !data.starts_with(&[0x1f, 0x8b]) {
        return (data.len() <= LIMIT).then_some(data);
    }
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(&data[..])
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut out)
        .ok()?;
    (out.len() <= LIMIT).then_some(out)
}

async fn receive(socket: &mut Socket) -> Result<Value> {
    loop {
        match socket.next().await {
            Some(Ok(Frame::Text(text))) => {
                if let Ok(value) = serde_json::from_str(&text) {
                    return Ok(value);
                }
            }
            Some(Ok(Frame::Ping(_))) => socket.flush().await.map_err(|_| "Disconnected")?,
            Some(Ok(Frame::Pong(_))) => return Ok(json!({"type":"pong"})),
            Some(Ok(Frame::Close(frame))) => {
                diagnostic(
                    "Dealer close code",
                    frame.map_or(0, |f| u16::from(f.code) as u64),
                );
                return Err("Dealer closed connection");
            }
            Some(Ok(_)) => continue,
            _ => return Err("Disconnected"),
        }
    }
}

struct Link {
    socket: Socket,
    connection: String,
    id: String,
    session: AuthSession,
    http: reqwest::Client,
}

impl Link {
    async fn open(session: &AuthSession, id: &str) -> Result<Self> {
        // Never propagate transport errors: the handshake URL contains a bearer token.
        let token = session.token().await.map_err(|_| "Sign in again")?;
        let mut url = reqwest::Url::parse("wss://dealer.g2.spotify.com:443/").unwrap();
        url.query_pairs_mut().append_pair("access_token", &token);
        let (mut socket, _) = connect_async(url.as_str())
            .await
            .map_err(|_| "Dealer unavailable")?;
        let hello = receive(&mut socket).await?;
        let connection = hello["headers"]["Spotify-Connection-Id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Missing connection ID")?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .pool_idle_timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("Rustify/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| "HTTP unavailable")?;
        Ok(Self {
            socket,
            connection: connection.into(),
            id: id.into(),
            session: session.clone(),
            http,
        })
    }

    async fn request(&self, method: reqwest::Method, path: &str, body: Vec<u8>) -> Result<Vec<u8>> {
        let token = self.session.token().await.map_err(|_| "Sign in again")?;
        let resp = self
            .http
            .request(method, format!("{BASE}/{path}"))
            .bearer_auth(&token)
            .header("X-Spotify-Connection-Id", &self.connection)
            .header("Content-Type", "application/x-protobuf")
            .header("Accept", "application/x-protobuf")
            .header(reqwest::header::CONTENT_LENGTH, body.len())
            .body(body)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    "State request timed out"
                } else {
                    "Connect unavailable"
                }
            })?;
        if !resp.status().is_success() {
            diagnostic("Connect HTTP", resp.status().as_u16() as u64);
        }
        match resp.status().as_u16() {
            200..=299 => resp
                .bytes()
                .await
                .map(|b| b.to_vec())
                .map_err(|_| "Incomplete response"),
            401 => {
                let _ = self.session.refresh_after_unauthorized(&token).await;
                Err("Refreshing session")
            }
            403 => Err("Connect access denied"),
            429 => Err("Rate limited"),
            _ => Err("Connect request failed"),
        }
    }

    async fn put(&self, state: &PutStateRequest) -> Result<Cluster> {
        let body = state.write_to_bytes().map_err(|_| "Invalid state")?;
        let data = self
            .request(reqwest::Method::PUT, &format!("devices/{}", self.id), body)
            .await?;
        Cluster::parse_from_bytes(&data).map_err(|_| "Invalid cluster")
    }

    async fn cluster(&self) -> Result<Cluster> {
        let data = self
            .request(
                reqwest::Method::GET,
                &format!("cluster?device_id={}", self.id),
                vec![],
            )
            .await?;
        Cluster::parse_from_bytes(&data).map_err(|_| "Invalid cluster")
    }

    async fn close(&mut self) -> Result<()> {
        let result = self
            .request(
                reqwest::Method::DELETE,
                &format!("devices/{}", self.id),
                vec![],
            )
            .await;
        let _ = self.socket.close(None).await;
        result.map(|_| ())
    }
}

fn initial(id: &str, volume: f32) -> PutStateRequest {
    PutStateRequest {
        member_type: MemberType::CONNECT_STATE.into(),
        put_state_reason: PutStateReason::NEW_CONNECTION.into(),
        client_side_timestamp: timestamp(),
        message_id: 1,
        device: MessageField::some(Device {
            device_info: MessageField::some(device(id, volume)),
            player_state: MessageField::some(RemoteState::new()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub struct Receiver {
    enabled: watch::Sender<bool>,
    status: watch::Receiver<&'static str>,
}

impl Receiver {
    pub fn spawn(session: AuthSession, jobs: Jobs, player: Player, id: String, on: bool) -> Self {
        let (enabled, mut flag) = watch::channel(on);
        let (tx, status) = watch::channel("Connecting…");
        tokio::spawn(async move {
            while flag.wait_for(|v| *v).await.is_ok() && flag.has_changed().is_ok() {
                let mut delay = 1;
                let mut state = state::Publisher::new(&id, player.snapshot());
                loop {
                    tx.send_replace("Connecting…");
                    let opened = tokio::select! {
                        biased;
                        _ = flag.changed() => break,
                        r = timeout(Duration::from_secs(15), Link::open(&session, &id)) => r.unwrap_or(Err("Connection timed out")),
                    };
                    let err = match opened {
                        Err(e) => e,
                        Ok(mut link) => {
                            let start = Instant::now();
                            let result = tokio::select! {
                                biased;
                                _ = flag.changed() => None,
                                r = link.listen(&jobs, &player, &tx, &mut state) => Some(r),
                            };
                            let Some(result) = result else {
                                diagnostic("Disabled", 0);
                                let _ = timeout(Duration::from_secs(3), link.close()).await;
                                break;
                            };
                            if start.elapsed().as_secs() > 30 {
                                delay = 1;
                            }
                            result.err().unwrap_or("Disconnected")
                        }
                    };
                    tx.send_replace(err);
                    if matches!(err, "Rate limited" | "Connect access denied") {
                        delay = 120;
                    }
                    diagnostic(err, delay);
                    tokio::select! {
                        _ = flag.changed() => break,
                        _ = tokio::time::sleep(Duration::from_secs(delay)) => delay = (delay * 2).min(15),
                    }
                }
            }
        });
        Self { enabled, status }
    }

    pub fn enable(&self, on: bool) {
        self.enabled.send_replace(on);
    }
    pub fn status(&self) -> &'static str {
        *self.status.borrow()
    }
}

fn command(v: &Value) -> Option<Value> {
    if let Some(data) = v["payload"].get("compressed") {
        serde_json::from_slice(&payload(data)?).ok()
    } else {
        v["payload"].as_object().map(|_| v["payload"].clone())
    }
}

impl Link {
    async fn send(&mut self, value: Value) -> Result<()> {
        timeout(
            Duration::from_secs(5),
            self.socket.send(Frame::text(value.to_string())),
        )
        .await
        .map_err(|_| "Send timed out")?
        .map_err(|_| "Disconnected")
    }

    async fn listen(
        &mut self,
        jobs: &Jobs,
        player: &Player,
        status: &watch::Sender<&'static str>,
        state: &mut state::Publisher,
    ) -> Result<()> {
        let cluster = self
            .put(&initial(&self.id, player.snapshot().volume))
            .await?;
        if cluster.device.get(&self.id).is_none_or(|d| d.is_offline) {
            return Err("Device registration failed");
        }
        diagnostic("Registered", 0);
        if state.registered(&cluster) {
            diagnostic("Handoff during reconnect", 0);
            player.send(PlayerCommand::SetPaused(true));
        }
        status.send_replace("Ready · Select Rustify in Spotify on your phone");
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut heartbeat = tokio::time::interval(Duration::from_secs(15));
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut last_check = Instant::now();
        let mut ping = None::<Instant>;
        let mut last_state = None;
        let mut last_key = String::new();
        loop {
            let v = tokio::select! {
                _ = heartbeat.tick() => {
                    if ping.is_some() { return Err("Dealer heartbeat timed out"); }
                    self.send(json!({"type":"ping"})).await?;
                    ping = Some(Instant::now());
                    continue;
                }
                _ = tick.tick() => {
                    if ping.is_some_and(|p| p.elapsed() > Duration::from_secs(10)) {
                        return Err("Dealer heartbeat timed out");
                    }
                    if state.update(player.snapshot()) {
                        if state.request.put_state_reason.enum_value_or_default() == PutStateReason::BECAME_INACTIVE {
                            self.request(reqwest::Method::PUT, &format!("devices/{}/inactive?notify=false",self.id), vec![]).await?;
                        } else {
                            let cluster = self.put(&state.request).await?;
                            if state.observe(&cluster) {
                                diagnostic("Handoff after state update", 0);
                                player.send(PlayerCommand::SetPaused(true));
                            }
                        }
                        last_check = Instant::now();
                        let current = (state.request.is_active, state.request.device.player_state.is_paused);
                        if last_state != Some(current) {
                            diagnostic(match current {
                                (false, _) => "Inactive",
                                (true, true) => "Paused",
                                (true, false) => "Playing",
                            }, 0);
                            last_state = Some(current);
                        }
                        status.send_replace(if state.request.is_active {
                            "Connected · Control Rustify from Spotify"
                        } else { "Ready · Select Rustify in Spotify on your phone" });
                    } else if state.request.is_active && state.request.device.player_state.is_paused
                        && last_check.elapsed() >= Duration::from_secs(60) {
                        last_check = Instant::now();
                        let cluster = match self.cluster().await {
                            Ok(c) => c,
                            Err(e) => {
                                diagnostic(e, 0);
                                continue;
                            }
                        };
                        if state.observe(&cluster) {
                            diagnostic("Handoff on pause", 0);
                            player.send(PlayerCommand::SetPaused(true));
                        }
                        if cluster.device.get(&self.id).is_none_or(|d| d.is_offline) {
                            return Err("Device missing on pause");
                        }
                    }
                    continue;
                }
                r = receive(&mut self.socket) => r?,
            };
            match v["type"].as_str() {
                Some("pong") => ping = None,
                Some("ping") => self.send(json!({"type":"pong"})).await?,
                Some("message") => {
                    let Some(uri) = v["uri"]
                        .as_str()
                        .and_then(|u| u.strip_prefix("hm://connect-state/v1/"))
                    else {
                        continue;
                    };
                    let Some(bytes) = payload(&v["payloads"][0]) else {
                        continue;
                    };
                    if uri == "cluster" {
                        if let Ok(update) = ClusterUpdate::parse_from_bytes(&bytes) {
                            if state.observe(&update.cluster) {
                                diagnostic("Handoff to another device", 0);
                                player.send(PlayerCommand::SetPaused(true));
                            }
                        }
                    } else if uri == "connect/volume" {
                        if let Ok(cmd) = SetVolumeCommand::parse_from_bytes(&bytes) {
                            player.set_volume(cmd.volume.clamp(0, 65535) as f32 / 65535.);
                            state.acknowledge(
                                cmd.sent_by_device_id,
                                cmd.command_options.message_id as u32,
                            );
                        }
                    }
                }
                Some("request") => {
                    let Some(key) = v["key"].as_str().filter(|s| !s.is_empty()) else {
                        continue;
                    };
                    let mut success =
                        key == last_key || v["message_ident"] == "hm://connect-state/v1/ping";
                    if !success && v["message_ident"] == "hm://connect-state/v1/player/command" {
                        if let Some(body) = command(&v) {
                            let cmd = &body["command"];
                            let start =
                                matches!(cmd["endpoint"].as_str(), Some("transfer" | "play"));
                            if (start || (state.request.is_active && !state.yielding))
                                && timeout(
                                    Duration::from_secs(8),
                                    commands::apply(cmd, jobs, player),
                                )
                                .await
                                .ok()
                                .flatten()
                                .is_some()
                            {
                                state.acknowledge(
                                    body["sent_by_device_id"]
                                        .as_str()
                                        .unwrap_or_default()
                                        .into(),
                                    body["message_id"].as_u64().unwrap_or_default() as u32,
                                );
                                if start {
                                    state.activate();
                                }
                                last_key = key.into();
                                success = true;
                            }
                        }
                    }
                    self.send(json!({"type":"reply","key":key,"payload":{"success":success}}))
                        .await?;
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dealer_gzip_and_invalid_request() {
        use std::io::Write;
        let body = json!({"command":{"endpoint":"skip_next"},"message_id":12});
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(body.to_string().as_bytes()).unwrap();
        let request = json!({"payload":{"compressed":STANDARD.encode(gz.finish().unwrap())}});
        assert_eq!(command(&request), Some(body));
        assert!(command(&json!({"payload":{"compressed":"!"}})).is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "uses two temporary devices on a signed-in account; requires no active device"]
    async fn live_connect_command() {
        let session = AuthSession::from_default()
            .await
            .map_err(|_| "session unavailable")
            .expect("signed-in session");
        let id = Uuid::new_v4().simple().to_string();
        let controller = Uuid::new_v4().simple().to_string();
        let mut target = Link::open(&session, &id).await.unwrap();
        let mut phone = Link::open(&session, &controller).await.unwrap();
        let player = Player::spawn(session.clone());
        player.set_volume(0.);
        let jobs = Jobs {
            api: ApiClient::from_session(&session),
            user: session.username().unwrap_or_default(),
            tx: mpsc::channel().0,
            limit: Arc::new(tokio::sync::Semaphore::new(1)),
        };
        let (tx, mut status) = watch::channel("");
        let (interrupt, disconnect) = tokio::sync::oneshot::channel();
        let (reopened, ready) = tokio::sync::oneshot::channel();
        let scenario = async {
            let cluster = phone.put(&initial(&controller, 0.)).await?;
            if !cluster.active_device_id.is_empty() {
                return Err("Another device is active");
            }
            status.changed().await.map_err(|_| "No receiver")?;
            let token = session.token().await.map_err(|_| "No session")?;
            let uri = "spotify:track:3zOYmiNOuyDL0ClxJcEJ0T";
            let send = |cmd: Value| {
                phone.http.post(format!("{BASE}/player/command/from/{controller}/to/{id}"))
                .bearer_auth(&token).header("X-Spotify-Connection-Id", &phone.connection)
                .json(&json!({"command":cmd,"connection_type":"CONNECT","intent_id":Uuid::new_v4().to_string()}))
            };
            let play = json!({"endpoint":"play","context":{"uri":uri,"url":format!("context://{uri}")},
                "play_origin":{"feature_identifier":"test"},"options":{"initially_paused":true,"seek_to":5000}});
            let resp = send(play)
                .send()
                .await
                .map_err(|_| "Command request failed")?;
            if !resp.status().is_success() {
                eprintln!("play HTTP {}", resp.status());
                return Err("Command refused");
            }
            let _ = status
                .wait_for(|s| s.starts_with("Connected"))
                .await
                .map_err(|_| "No state update")?;
            let s = player.snapshot();
            if !s.paused
                || s.position_ms != 5000
                || s.now_playing.as_ref().is_none_or(|t| t.uri != uri)
            {
                return Err("Paused selection did not reach player");
            }
            let cluster = phone.put(&initial(&controller, 0.)).await?;
            if cluster.active_device_id != id || cluster.player_state.track.uri != uri {
                return Err("Controller did not see track");
            }
            interrupt.send(()).map_err(|_| "Receiver stopped")?;
            ready.await.map_err(|_| "Reconnect failed")?;
            let _ = status
                .wait_for(|s| s.starts_with("Connected"))
                .await
                .map_err(|_| "No reconnect")?;
            let restored = phone.cluster().await?;
            if restored.active_device_id != id
                || !restored.player_state.is_paused
                || restored.player_state.position_as_of_timestamp != 5000
                || restored.player_state.playback_id != cluster.player_state.playback_id
            {
                return Err("Paused playback lost on reconnect");
            }
            let seek = json!({"endpoint":"seek_to","value":12345,"position":12345});
            let resp = send(seek).send().await.map_err(|_| "Seek request failed")?;
            if !resp.status().is_success() {
                return Err("Seek refused");
            }
            status.changed().await.map_err(|_| "No seek update")?;
            if player.snapshot().position_ms != 12345 {
                return Err("Seek did not reach player");
            }
            for endpoint in ["resume", "pause"] {
                let resp = send(json!({"endpoint":endpoint}))
                    .send()
                    .await
                    .map_err(|_| "Transport error")?;
                if !resp.status().is_success() {
                    return Err("Transport command refused");
                }
                loop {
                    status.changed().await.map_err(|_| "No update")?;
                    let s = player.snapshot();
                    if s.error.is_some() {
                        return Err("Audio unavailable");
                    }
                    if (endpoint == "resume" && s.is_playing()) || (endpoint == "pause" && s.paused)
                    {
                        break;
                    }
                }
            }
            let cluster = phone.put(&initial(&controller, 0.)).await?;
            if cluster.active_device_id != id
                || !cluster.player_state.is_paused
                || cluster.player_state.position_as_of_timestamp < 12000
            {
                return Err("Controller did not see paused playback");
            }
            let mut source = state::Publisher::new(&controller, Arc::new(PlayerState::default()));
            let mut playing = (*player.snapshot()).clone();
            playing.playing = true;
            playing.paused = false;
            playing.position_ms = 27000;
            source.update(Arc::new(playing));
            let cluster = phone.put(&source.request).await?;
            if cluster.active_device_id != controller {
                return Err("Transfer source not active");
            }
            let _ = status
                .wait_for(|s| s.starts_with("Ready"))
                .await
                .map_err(|_| "No handoff")?;
            let resp = phone.http.post(format!("{BASE}/connect/transfer/from/{controller}/to/{id}"))
                .bearer_auth(&token).header("X-Spotify-Connection-Id",&phone.connection)
                .json(&json!({"transfer_options":{"restore_paused":"pause","restore_position":"last_known"}}))
                .send().await.map_err(|_| "Transfer request failed")?;
            if !resp.status().is_success() {
                eprintln!("transfer HTTP {}", resp.status());
                return Err("Transfer refused");
            }
            let _ = status
                .wait_for(|s| s.starts_with("Connected"))
                .await
                .map_err(|_| "No transfer")?;
            if !player.snapshot().paused || player.snapshot().position_ms.abs_diff(27000) > 2000 {
                return Err("Transfer position incorrect");
            }
            let volume = phone
                .http
                .put(format!("{BASE}/connect/volume/from/{controller}/to/{id}"))
                .bearer_auth(&token)
                .header("X-Spotify-Connection-Id", &phone.connection)
                .json(&json!({"volume": 1024, "connection_type":"CONNECT"}))
                .send()
                .await
                .map_err(|_| "Volume request failed")?;
            if !volume.status().is_success() {
                eprintln!("volume HTTP {}", volume.status());
                return Err("Volume refused");
            }
            status.changed().await.map_err(|_| "No volume update")?;
            if (player.snapshot().volume * 65535. - 1024.).abs() > 1. {
                return Err("Incorrect player volume");
            }
            // Stay paused through four Dealer heartbeats and the registration check.
            tokio::time::sleep(Duration::from_secs(65)).await;
            let check = Link::open(&session, &Uuid::new_v4().simple().to_string())
                .await?
                .cluster()
                .await?;
            if check.active_device_id != id
                || !check.player_state.is_paused
                || check.device.get(&id).is_none_or(|d| d.is_offline)
                || check.player_state.position_as_of_timestamp.abs_diff(27000) > 2000
            {
                return Err("Paused receiver disappeared");
            }
            Ok(())
        };
        let mut state = state::Publisher::new(&id, player.snapshot());
        let receiver = async {
            tokio::select! {
                r = target.listen(&jobs,&player,&tx,&mut state) => return r,
                _ = disconnect => {}
            }
            target.close().await?;
            target = Link::open(&session, &id).await?;
            tx.send_replace("Connecting…");
            let _ = reopened.send(());
            target.listen(&jobs, &player, &tx, &mut state).await
        };
        let outcome = tokio::select! {
            r = receiver => r,
            r = timeout(Duration::from_secs(100), scenario) => r.unwrap_or(Err("Timed out")),
        };
        player.stop();
        let _ = tokio::join!(target.close(), phone.close());
        outcome.unwrap();
    }

    #[tokio::test]
    #[ignore = "registers a temporary inactive device in the signed-in Spotify account"]
    async fn live_connect_registration() {
        let s = AuthSession::from_default()
            .await
            .map_err(|_| "session unavailable")
            .expect("signed-in session");
        let id = Uuid::new_v4().simple().to_string();
        let mut link = timeout(Duration::from_secs(15), Link::open(&s, &id))
            .await
            .unwrap()
            .unwrap();
        let registered = link.put(&initial(&id, 0.0)).await;
        let removed = link.close().await;
        let cluster = registered.unwrap();
        assert!(cluster
            .device
            .get(&id)
            .is_some_and(|d| d.name == "Rustify" && d.can_play));
        assert!(cluster.active_device_id != id);
        removed.unwrap();
    }

    #[tokio::test]
    #[ignore = "requires Rustify running with Spotify Connect enabled"]
    async fn live_running_receiver() {
        let prefs: Extras = serde_json::from_slice(
            &std::fs::read(user_data::data_dir().join("interface.json")).unwrap(),
        )
        .unwrap();
        let s = AuthSession::from_default()
            .await
            .map_err(|_| "session unavailable")
            .unwrap();
        let id = Uuid::new_v4().simple().to_string();
        let link = Link::open(&s, &id).await.unwrap();
        let cluster = link.cluster().await.unwrap();
        eprintln!(
            "desktop active={}, paused={}, other active={}",
            cluster.active_device_id == prefs.connect_id,
            cluster.player_state.is_paused,
            !cluster.active_device_id.is_empty() && cluster.active_device_id != prefs.connect_id
        );
        let desktop = cluster
            .device
            .get(&prefs.connect_id)
            .expect("desktop missing from cluster");
        assert!(
            !desktop.is_offline
                && desktop.can_play
                && desktop.name == "Rustify"
                && desktop.capabilities.is_controllable
        );
    }
}
