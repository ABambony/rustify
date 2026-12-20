use crate::eq::{EqRuntime, EqShared, EQ_BANDS};
use crate::ogg::{ogg_stream_bounds, vorbis_info};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const FADE_SECS: f32 = 0.12;

pub struct Player {
    inner: PlayerInner,
}

enum PlayerInner {
    Full(FullInner),
    Stream(StreamInner),
}

struct FullInner {
    _stream: cpal::Stream,
    _device: cpal::Device,
    out_rate: u32,
    src_frames: u64,
    src_rate: u32,
    position: Arc<AtomicU64>,
    playing: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    volume: Arc<AtomicU32>,
    gain: Arc<AtomicU32>,
    eq: Arc<EqShared>,
}

struct StreamShared {
    queue: Mutex<VecDeque<f32>>,
    position_out: AtomicU64,
    playing: AtomicBool,
    finished: AtomicBool,
    volume: AtomicU32,
    gain: AtomicU32,
    eq: Arc<EqShared>,
    eof: AtomicBool,
    seek_gen: AtomicU64,
    seek_target_out: AtomicU64,
    stop: AtomicBool,
}

struct StreamInner {
    _stream: cpal::Stream,
    _device: cpal::Device,
    shared: Arc<StreamShared>,
    out_rate: u32,
    duration_ms: u64,
}

impl Drop for StreamInner {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// Read+Seek over an Ogg byte range held in an `Arc<Vec<u8>>`.
struct ArcCursor {
    data: Arc<Vec<u8>>,
    start: usize,
    end: usize,
    pos: u64,
}

impl ArcCursor {
    fn new(data: Arc<Vec<u8>>, start: usize, end: usize) -> Self {
        Self {
            data,
            start,
            end,
            pos: 0,
        }
    }

    fn len(&self) -> u64 {
        self.end.saturating_sub(self.start) as u64
    }
}

impl Read for ArcCursor {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let len = self.len();
        if self.pos >= len {
            return Ok(0);
        }
        let avail = (len - self.pos) as usize;
        let n = avail.min(buf.len());
        let off = self.start + self.pos as usize;
        buf[..n].copy_from_slice(&self.data[off..off + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for ArcCursor {
    fn seek(&mut self, style: SeekFrom) -> std::io::Result<u64> {
        let len = self.len() as i64;
        let cur = self.pos as i64;
        let next = match style {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::End(d) => len + d,
            SeekFrom::Current(d) => cur + d,
        };
        if next < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "negative seek",
            ));
        }
        self.pos = (next as u64).min(self.len());
        Ok(self.pos)
    }
}

fn run_stream_producer(
    data: Arc<Vec<u8>>,
    start: usize,
    end: usize,
    shared: Arc<StreamShared>,
    out_rate: u32,
    out_channels: u16,
) {
    let cursor = ArcCursor::new(data, start, end);
    let mut reader = match lewton::inside_ogg::OggStreamReader::new(cursor) {
        Ok(r) => r,
        Err(_) => {
            shared.eof.store(true, Ordering::Relaxed);
            return;
        }
    };
    let src_rate = reader.ident_hdr.audio_sample_rate.max(1);
    let src_ch = (reader.ident_hdr.audio_channels as usize).max(1);
    let dst_ch = out_channels.max(1) as usize;
    let dst_rate = out_rate.max(1) as u64;
    let max_queue_samples = (dst_rate as usize * dst_ch) / 4; // ~250 ms
    let mut buf: Vec<f32> = Vec::new();
    let mut buf_start: u64 = 0;
    let mut out_idx: u64 = 0;
    let mut last_gen = shared.seek_gen.load(Ordering::Relaxed);

    loop {
        if shared.stop.load(Ordering::Relaxed) {
            return;
        }
        let gen = shared.seek_gen.load(Ordering::Relaxed);
        if gen != last_gen {
            last_gen = gen;
            let target_out = shared.seek_target_out.load(Ordering::Relaxed);
            let target_src = target_out * src_rate as u64 / dst_rate;
            let _ = reader.seek_absgp_pg(target_src);
            buf.clear();
            buf_start = 0;
            out_idx = 0;
            shared
                .position_out
                .store(target_out, Ordering::Relaxed);
            shared.eof.store(false, Ordering::Relaxed);
            shared.finished.store(false, Ordering::Relaxed);
            if let Ok(mut q) = shared.queue.lock() {
                q.clear();
            }
            continue;
        }
        let queued = shared
            .queue
            .lock()
            .map(|q| q.len())
            .unwrap_or(usize::MAX);
        if queued >= max_queue_samples {
            thread::sleep(Duration::from_millis(10));
            continue;
        }
        match reader.read_dec_packet_itl() {
            Ok(Some(packet)) => {
                if packet.is_empty() {
                    continue;
                }
                let frames = packet.len() / src_ch;
                if frames == 0 {
                    continue;
                }
                buf.reserve(frames * src_ch);
                for s in packet {
                    buf.push(s as f32 / 32768.0);
                }
                let total_frames = buf_start + (buf.len() / src_ch) as u64;
                let mut chunk: Vec<f32> = Vec::new();
                loop {
                    let src_index = (out_idx * src_rate as u64) / dst_rate;
                    if src_index + 1 >= total_frames {
                        break;
                    }
                    let local = (src_index - buf_start) as usize;
                    let rem_num = (out_idx * src_rate as u64) % dst_rate;
                    let frac = rem_num as f32 / dst_rate as f32;
                    for c in 0..dst_ch {
                        let sc = c % src_ch;
                        let s0 = buf[local * src_ch + sc];
                        let s1 = buf[(local + 1) * src_ch + sc];
                        chunk.push(s0 + (s1 - s0) * frac);
                    }
                    out_idx += 1;
                    if chunk.len() > max_queue_samples {
                        break;
                    }
                }
                let needed = (out_idx * src_rate as u64) / dst_rate;
                if needed > buf_start {
                    let drop_frames =
                        ((needed - buf_start) as usize).min(buf.len() / src_ch);
                    if drop_frames > 0 {
                        buf.drain(0..drop_frames * src_ch);
                        buf_start += drop_frames as u64;
                    }
                }
                if !chunk.is_empty() {
                    if let Ok(mut q) = shared.queue.lock() {
                        q.extend(chunk);
                    }
                }
            }
            Ok(None) => {
                shared.eof.store(true, Ordering::Relaxed);
                break;
            }
            Err(_) => {
                shared.eof.store(true, Ordering::Relaxed);
                break;
            }
        }
    }
}

fn output(id: Option<&str>) -> Result<cpal::Device, String> {
    let host = cpal::default_host();
    match id {
        Some(raw) => raw.parse().ok().and_then(|id| host.device_by_id(&id)),
        None => host.default_output_device(),
    }.ok_or_else(|| "audio output device unavailable".into())
}

impl Player {
    /// Stable host ID and user-facing name of each local audio output.
    pub fn outputs() -> Vec<(String, String)> {
        let host = cpal::default_host();
        let Ok(devices) = host.output_devices() else { return Vec::new() };
        devices.filter_map(|d| Some((d.id().ok()?.to_string(), d.description().ok()?.name().to_owned()))).collect()
    }

    pub fn play(samples: &[f32], sample_rate: u32, channels: u16) -> Result<Self, String> {
        Self::play_on(samples, sample_rate, channels, None)
    }

    pub fn play_on(samples: &[f32], sample_rate: u32, channels: u16, id: Option<&str>) -> Result<Self, String> {
        Self::play_with_eq(samples, sample_rate, channels, id, Arc::new(EqShared::new()))
    }

    pub fn play_with_eq(samples: &[f32], sample_rate: u32, channels: u16, id: Option<&str>, eq: Arc<EqShared>) -> Result<Self, String> {
        let device = output(id)?;
        let supported = device
            .default_output_config()
            .map_err(|e| format!("default output config: {e}"))?;
        let config: cpal::StreamConfig = supported.config();
        let out_rate = config.sample_rate;
        let out_channels = config.channels;
        let source = Arc::new(samples.to_vec());
        let src_channels = channels.max(1) as usize;
        let src_rate = sample_rate.max(1);
        let src_frames = (source.len() / src_channels) as u64;
        let total_out_frames = src_frames as u64 * out_rate as u64 / src_rate as u64;
        let ratio = src_rate as f64 / out_rate as f64;
        let position = Arc::new(AtomicU64::new(0));
        let playing = Arc::new(AtomicBool::new(true));
        let finished = Arc::new(AtomicBool::new(false));
        let volume = Arc::new(AtomicU32::new(1.0f32.to_bits()));
        let gain = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let pos = position.clone();
        let plying = playing.clone();
        let fin = finished.clone();
        let vol = volume.clone();
        let gain_state = gain.clone();
        let eq_rt = eq.clone();
        let fade_step = 1.0 / (FADE_SECS * out_rate.max(1) as f32).max(1.0);
        let mut fx = EqRuntime::new(eq_rt, out_rate as f32, out_channels as usize);
        let stream = device
            .build_output_stream(
                config,
                move |output: &mut [f32], _| {
                    fx.begin_buffer();
                    let frames = output.len() / out_channels as usize;
                    let out_ch = out_channels as usize;
                    let playing_now = plying.load(Ordering::Relaxed);
                    let mut fade = f32::from_bits(gain_state.load(Ordering::Relaxed));
                    if !playing_now && fade <= 0.0001 {
                        gain_state.store(0f32.to_bits(), Ordering::Relaxed);
                        for x in output.iter_mut() {
                            *x = 0.0;
                        }
                        return;
                    }
                    let target = if playing_now { 1.0 } else { 0.0 };
                    let volume = f32::from_bits(vol.load(Ordering::Relaxed));
                    let mut frame = pos.load(Ordering::Relaxed);
                    for i in 0..frames {
                        if !playing_now && fade <= 0.0001 {
                            for x in &mut output[i * out_ch..] {
                                *x = 0.0;
                            }
                            break;
                        }
                        if fade < target {
                            fade = (fade + fade_step).min(target);
                        } else if fade > target {
                            fade = (fade - fade_step).max(target);
                        }
                        if !playing_now && fade <= 0.0001 {
                            for x in &mut output[i * out_ch..] {
                                *x = 0.0;
                            }
                            break;
                        }
                        if frame >= total_out_frames {
                            fin.store(true, Ordering::Relaxed);
                            for x in &mut output[i * out_ch..] {
                                *x = 0.0;
                            }
                            break;
                        }
                        let src_pos = frame as f64 * ratio;
                        let i0 = src_pos.floor() as u64;
                        let frac = (src_pos - i0 as f64) as f32;
                        let i1 = (i0 + 1).min(src_frames.saturating_sub(1));
                        let base0 = i0 as usize * src_channels;
                        let base1 = i1 as usize * src_channels;
                        let effective = volume * fade;
                        for c in 0..out_ch {
                            let sc = c % src_channels;
                            let s0 = *source.get(base0 + sc).unwrap_or(&0.0);
                            let s1 = *source.get(base1 + sc).unwrap_or(&s0);
                            output[i * out_ch + c] = s0 + (s1 - s0) * frac;
                        }
                        fx.frame(&mut output[i * out_ch..(i + 1) * out_ch], effective);
                        frame += 1;
                    }
                    pos.store(frame, Ordering::Relaxed);
                    gain_state.store(fade.to_bits(), Ordering::Relaxed);
                },
                |err| eprintln!("audio stream error: {err}"),
                None,
            )
            .map_err(|e| format!("build output stream: {e}"))?;
        stream.play().map_err(|e| format!("play stream: {e}"))?;
        Ok(Self {
            inner: PlayerInner::Full(FullInner {
                _stream: stream,
                _device: device,
                out_rate,
                src_frames,
                src_rate,
                position,
                playing,
                finished,
                volume,
                gain,
                eq,
            }),
        })
    }

    /// Streaming playback: decodes and resamples Vorbis packets on a worker
    /// thread into a small ring buffer while cpal consumes it. Keeps startup
    /// latency low and supports multi-hour podcasts/audiobooks without holding
    /// the full decoded PCM in memory. Seeking is page-granular.
    pub fn play_stream(data: Arc<Vec<u8>>, duration_ms: u64) -> Result<Self, String> {
        Self::play_stream_on(data, duration_ms, None)
    }

    pub fn play_stream_on(data: Arc<Vec<u8>>, duration_ms: u64, id: Option<&str>) -> Result<Self, String> {
        Self::play_stream_with_eq(data, duration_ms, id, Arc::new(EqShared::new()))
    }

    pub fn play_stream_with_eq(data: Arc<Vec<u8>>, duration_ms: u64, id: Option<&str>, eq: Arc<EqShared>) -> Result<Self, String> {
        let (start, end) = ogg_stream_bounds(&data)?;
        let (src_rate, _src_ch) = vorbis_info(&data)?;
        let _ = src_rate;
        let device = output(id)?;
        let supported = device
            .default_output_config()
            .map_err(|e| format!("default output config: {e}"))?;
        let config: cpal::StreamConfig = supported.config();
        let out_rate = config.sample_rate;
        let out_channels = config.channels;
        let shared = Arc::new(StreamShared {
            queue: Mutex::new(VecDeque::new()),
            position_out: AtomicU64::new(0),
            playing: AtomicBool::new(true),
            finished: AtomicBool::new(false),
            volume: AtomicU32::new(1.0f32.to_bits()),
            gain: AtomicU32::new(0.0f32.to_bits()),
            eq,
            eof: AtomicBool::new(false),
            seek_gen: AtomicU64::new(0),
            seek_target_out: AtomicU64::new(0),
            stop: AtomicBool::new(false),
        });
        let sh = shared.clone();
        let out_ch = out_channels.max(1) as usize;
        let fade_step = 1.0 / (FADE_SECS * out_rate.max(1) as f32).max(1.0);
        let eq_rt = shared.eq.clone();
        let mut fx = EqRuntime::new(eq_rt, out_rate as f32, out_ch);
        let stream = device
            .build_output_stream(
                config,
                move |output: &mut [f32], _| {
                    fx.begin_buffer();
                    let frames = output.len() / out_ch;
                    let playing_now = sh.playing.load(Ordering::Relaxed);
                    let mut fade = f32::from_bits(sh.gain.load(Ordering::Relaxed));
                    if !playing_now && fade <= 0.0001 {
                        sh.gain.store(0f32.to_bits(), Ordering::Relaxed);
                        for x in output.iter_mut() {
                            *x = 0.0;
                        }
                        return;
                    }
                    let target = if playing_now { 1.0 } else { 0.0 };
                    let volume = f32::from_bits(sh.volume.load(Ordering::Relaxed));
                    let mut produced = 0u64;
                    if let Ok(mut q) = sh.queue.lock() {
                        for i in 0..frames {
                            if !playing_now && fade <= 0.0001 {
                                for x in &mut output[i * out_ch..] {
                                    *x = 0.0;
                                }
                                break;
                            }
                            if fade < target {
                                fade = (fade + fade_step).min(target);
                            } else if fade > target {
                                fade = (fade - fade_step).max(target);
                            }
                            if !playing_now && fade <= 0.0001 {
                                for x in &mut output[i * out_ch..] {
                                    *x = 0.0;
                                }
                                break;
                            }
                            let base = i * out_ch;
                            if q.len() >= out_ch {
                                let effective = volume * fade;
                                for c in 0..out_ch {
                                    let x = q.pop_front().unwrap_or(0.0);
                                    output[base + c] = x;
                                }
                                fx.frame(&mut output[base..base + out_ch], effective);
                                produced += 1;
                            } else {
                                for c in 0..out_ch {
                                    output[base + c] = 0.0;
                                }
                                if sh.eof.load(Ordering::Relaxed) {
                                    sh.finished.store(true, Ordering::Relaxed);
                                }
                            }
                        }
                    } else {
                        for x in output.iter_mut() {
                            *x = 0.0;
                        }
                    }
                    sh.gain.store(fade.to_bits(), Ordering::Relaxed);
                    if produced > 0 {
                        sh.position_out.fetch_add(produced, Ordering::Relaxed);
                    }
                },
                |err| eprintln!("audio stream error: {err}"),
                None,
            )
            .map_err(|e| format!("build output stream: {e}"))?;
        stream.play().map_err(|e| format!("play stream: {e}"))?;
        let producer_shared = shared.clone();
        thread::spawn(move || {
            run_stream_producer(data, start, end, producer_shared, out_rate, out_channels)
        });
        Ok(Self {
            inner: PlayerInner::Stream(StreamInner {
                _stream: stream,
                _device: device,
                shared,
                out_rate,
                duration_ms,
            }),
        })
    }

    pub fn set_volume(&self, value: f32) {
        let bits = value.clamp(0.0, 1.5).to_bits();
        match &self.inner {
            PlayerInner::Full(f) => f.volume.store(bits, Ordering::Relaxed),
            PlayerInner::Stream(s) => s.shared.volume.store(bits, Ordering::Relaxed),
        }
    }

    pub fn volume(&self) -> f32 {
        let bits = match &self.inner {
            PlayerInner::Full(f) => f.volume.load(Ordering::Relaxed),
            PlayerInner::Stream(s) => s.shared.volume.load(Ordering::Relaxed),
        };
        f32::from_bits(bits)
    }

    /// Updates the six-band equalizer; changes are picked up smoothly by the
    /// realtime callback without restarting playback.
    pub fn set_equalizer(&self, enabled: bool, gains: &[f32; EQ_BANDS]) {
        match &self.inner {
            PlayerInner::Full(f) => f.eq.set(enabled, gains),
            PlayerInner::Stream(s) => s.shared.eq.set(enabled, gains),
        }
    }

    pub fn position_ms(&self) -> u64 {
        match &self.inner {
            PlayerInner::Full(f) => {
                f.position.load(Ordering::Relaxed) * 1000 / f.out_rate.max(1) as u64
            }
            PlayerInner::Stream(s) => {
                s.shared.position_out.load(Ordering::Relaxed) * 1000
                    / s.out_rate.max(1) as u64
            }
        }
    }

    pub fn total_ms(&self) -> u64 {
        match &self.inner {
            PlayerInner::Full(f) => f.src_frames * 1000 / f.src_rate.max(1) as u64,
            PlayerInner::Stream(s) => s.duration_ms,
        }
    }

    pub fn is_finished(&self) -> bool {
        match &self.inner {
            PlayerInner::Full(f) => f.finished.load(Ordering::Relaxed),
            PlayerInner::Stream(s) => s.shared.finished.load(Ordering::Relaxed),
        }
    }

    pub fn toggle_pause(&self) -> bool {
        match &self.inner {
            PlayerInner::Full(f) => {
                let now = !f.playing.load(Ordering::Relaxed);
                f.playing.store(now, Ordering::Relaxed);
                now
            }
            PlayerInner::Stream(s) => {
                let now = !s.shared.playing.load(Ordering::Relaxed);
                s.shared.playing.store(now, Ordering::Relaxed);
                now
            }
        }
    }

    pub fn pause(&self) {
        match &self.inner {
            PlayerInner::Full(f) => f.playing.store(false, Ordering::Relaxed),
            PlayerInner::Stream(s) => s.shared.playing.store(false, Ordering::Relaxed),
        }
    }

    pub fn resume(&self) {
        match &self.inner {
            PlayerInner::Full(f) => f.playing.store(true, Ordering::Relaxed),
            PlayerInner::Stream(s) => s.shared.playing.store(true, Ordering::Relaxed),
        }
    }

    /// Fades the current output to silence without cutting the waveform, then
    /// waits up to `wait` for the audio callback to reach zero gain.
    pub fn fade_out(&self, wait: Duration) {
        match &self.inner {
            PlayerInner::Full(f) => f.playing.store(false, Ordering::Relaxed),
            PlayerInner::Stream(s) => s.shared.playing.store(false, Ordering::Relaxed),
        }
        let start = Instant::now();
        while start.elapsed() < wait {
            let gain = match &self.inner {
                PlayerInner::Full(f) => f32::from_bits(f.gain.load(Ordering::Relaxed)),
                PlayerInner::Stream(s) => {
                    f32::from_bits(s.shared.gain.load(Ordering::Relaxed))
                }
            };
            if gain <= 0.001 {
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
    }

    pub fn seek_ms(&self, ms: u64) -> Result<(), String> {
        match &self.inner {
            PlayerInner::Full(f) => {
                let total_out = f.src_frames * f.out_rate as u64 / f.src_rate as u64;
                let frame = (ms * f.out_rate as u64 / 1000).min(total_out);
                f.position.store(frame, Ordering::Relaxed);
                f.finished.store(false, Ordering::Relaxed);
                Ok(())
            }
            PlayerInner::Stream(s) => {
                let target = ms * s.out_rate as u64 / 1000;
                let total = if s.duration_ms > 0 {
                    s.duration_ms * s.out_rate as u64 / 1000
                } else {
                    target
                };
                let target = target.min(total);
                s.shared.position_out.store(target, Ordering::Relaxed);
                s.shared.seek_target_out.store(target, Ordering::Relaxed);
                s.shared.eof.store(false, Ordering::Relaxed);
                s.shared.finished.store(false, Ordering::Relaxed);
                if let Ok(mut q) = s.shared.queue.lock() {
                    q.clear();
                }
                s.shared.seek_gen.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
        }
    }
}
