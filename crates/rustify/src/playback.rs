use super::*;
use menus::Menu;
use worker::{FPS, VH, VW};
const CANVAS_RETRY_DELAYS: [f64; 3] = [1.5, 4., 10.];
fn canvas_retry_delay(failures: u32) -> f64 {
    CANVAS_RETRY_DELAYS[(failures.saturating_sub(1) as usize).min(CANVAS_RETRY_DELAYS.len() - 1)]
}
pub fn stream_badge(format_label: &str) -> Option<&'static str> {
    if format_label.starts_with("FLAC ") {
        Some(tr("Lossless"))
    } else if format_label.starts_with("Ogg Vorbis 320") {
        Some(tr("320 kbps"))
    } else if format_label.starts_with("Ogg Vorbis 160") {
        Some(tr("160 kbps"))
    } else if format_label.starts_with("Ogg Vorbis 96") {
        Some(tr("96 kbps"))
    } else {
        None
    }
}
#[derive(Default)]
pub struct Movie {
    pub uri: String,
    pub available: Option<bool>,
    pub info: Option<canvas::CanvasInfo>,
    pub meta_task: Option<tokio::task::JoinHandle<()>>,
    pub task: Option<tokio::task::JoinHandle<()>>,
    pub frames: Vec<Arc<Vec<u8>>>,
    pub start: f64,
    pub last_visible: f64,
    pub token: u64,
    pub meta_retry_at: f64,
    pub meta_failures: u32,
    pub video_retry_at: f64,
    pub video_failures: u32,
    tex: Option<ImageId>,
    last: usize,
}
impl Movie {
    pub fn busy(&self) -> bool {
        self.meta_task.is_some() || self.task.is_some()
    }
    pub fn clear(&mut self, ctx: &mut Context) {
        if let Some(t) = self.meta_task.take() {
            t.abort()
        }
        self.release_video(ctx);
        let token = self.token;
        *self = Self::default();
        self.token = token;
    }
    pub fn release_video(&mut self, ctx: &mut Context) {
        if let Some(t) = self.task.take() {
            t.abort()
        }
        if let Some(id) = self.tex.take() {
            ctx.remove_image(id)
        }
        self.frames.clear();
        self.last = 0;
        self.video_retry_at = 0.;
        self.video_failures = 0;
    }
    pub fn next_token(&mut self) -> u64 {
        self.token = self.token.wrapping_add(1).max(1);
        self.token
    }
    pub fn meta_due(&self, now: f64) -> bool {
        now >= self.meta_retry_at
    }
    pub fn video_due(&self, now: f64) -> bool {
        now >= self.video_retry_at
    }
    pub fn meta_loaded(&mut self, info: canvas::CanvasInfo) {
        self.info = Some(info);
        self.available = Some(true);
        self.meta_failures = 0;
        self.meta_retry_at = 0.;
    }
    pub fn meta_missing(&mut self) {
        self.info = None;
        self.available = Some(false);
        self.meta_failures = 0;
        self.meta_retry_at = 0.;
    }
    pub fn meta_failed(&mut self, now: f64) {
        self.info = None;
        self.available = None;
        self.meta_failures = self.meta_failures.saturating_add(1);
        self.meta_retry_at = now + canvas_retry_delay(self.meta_failures);
    }
    pub fn video_loaded(&mut self, now: f64, frames: Vec<Arc<Vec<u8>>>) {
        self.frames = frames;
        self.available = Some(true);
        self.video_failures = 0;
        self.video_retry_at = 0.;
        self.start = now;
        self.last = 0;
    }
    pub fn video_failed(&mut self, now: f64) {
        self.frames.clear();
        self.last = 0;
        self.video_failures = self.video_failures.saturating_add(1);
        if self.video_failures >= 3 {
            self.available = Some(false);
            self.video_retry_at = f64::INFINITY;
        } else {
            self.video_retry_at = now + canvas_retry_delay(self.video_failures);
        }
    }
    pub fn light(&self) -> Option<(Color, Color)> {
        let data = self.frames.get(self.last)?;
        let w = VW as usize;
        let h = VH as usize;
        let sample = |ox: usize| {
            let (mut y, mut u, mut v) = (0., 0., 0.);
            for j in 0..8 {
                for i in 0..8 {
                    let row = (j * 2 + 1) * h / 16;
                    let col = ox + (i * 2 + 1) * w / 32;
                    let uv = w * h + row / 2 * w + (col & !1);
                    y += data[row * w + col] as f32;
                    u += data[uv] as f32;
                    v += data[uv + 1] as f32
                }
            }
            let (y, u, v) = (y / 64., (u / 64. - 128.) * 1.72, (v / 64. - 128.) * 1.72);
            let channel = |x: f32| x.clamp(0., 255.) as u32;
            Color::hex(
                (channel(y + 1.57 * v) << 16)
                    | (channel(y - 0.18 * u - 0.47 * v) << 8)
                    | channel(y + 1.85 * u),
            )
        };
        Some((sample(0), sample(w / 2)))
    }
    pub fn draw(&mut self, ui: &mut Ui, a: Rect, playing: bool) {
        if self.frames.is_empty() {
            return;
        }
        if playing {
            let dt = (ui.ctx.time - self.start) * FPS;
            ui.ctx.request_repaint_after(Duration::from_secs_f64(
                ((1. - dt.fract()) / FPS).max(0.005),
            ))
        } else {
            self.start = ui.ctx.time - self.last as f64 / FPS
        }
        let idx = if playing {
            ((ui.ctx.time - self.start) * FPS) as usize % self.frames.len()
        } else {
            self.last
        };
        if idx != self.last || self.tex.is_none() {
            self.tex = ui
                .ctx
                .upload_nv12(self.tex, VW, VH, self.frames[idx].clone());
            self.last = idx
        }
        if let Some(id) = self.tex {
            let mut p = ui.painter();
            let mask = p.add_mask(a, 30., false, Default::default());
            p.with_mask(mask, |p| p.video_nv12(a, id, VW, VH))
        }
    }
}
fn displayed_progress(position_ms: u64, duration_ms: u64, seek: Option<f32>) -> f32 {
    if let Some(seek) = seek {
        return seek.clamp(0., 1.);
    }
    // Match the normal 8 Hz playback tick so a 60 fps lyric sweep does not
    // redraw the distant progress bar and its glass every frame.
    let ms = position_ms / 125 * 125;
    (ms as f32 / duration_ms.max(1) as f32).clamp(0., 1.)
}
pub fn active_line(l: &lyrics::Lyrics, ms: u64) -> Option<usize> {
    if l.sync_type == "UNSYNCED" {
        return None;
    }
    l.lines.partition_point(|x| x.start_ms <= ms).checked_sub(1)
}
const INLINE_VOLUME_MIN: f32 = 81.;
fn compact_volume(width: f32) -> bool { width <= INLINE_VOLUME_MIN }
// Work in player-local coordinates, so window centering cannot change the
// width breakpoint or the reserved space for the volume speaker.
fn volume_region_width(bar_width: f32) -> f32 {
    let small = bar_width < 930.;
    let x = bar_width * 0.5 - if small { 13. } else { 0. };
    let width = (bar_width * 0.37).clamp(267., 600.);
    let xx = bar_width - 14. - if small { 32. * 4. } else { 37. * 5. };
    (xx - (x + width * 0.5 + 5.) - 50.).clamp(34., 193.)
}
fn volume_after_wheel(v: f32, dy: f32) -> f32 {
    (v + dy / 56. * 0.05).clamp(0., 1.)
}
fn volume_icon(v: f32) -> (Icon, &'static str) {
    if v == 0. { (Icon::VolumeX, tr("Unmute  ·  M")) }
    else if v < 0.5 { (Icon::VolumeLow, tr("Mute  ·  M")) }
    else { (Icon::Volume, tr("Mute  ·  M")) }
}
fn volume_popup_rect(screen: Rect, anchor: Rect) -> Rect {
    let w = 240.0_f32.min((screen.width() - 16.).max(0.));
    let x = (anchor.center().x - w * 0.5)
        .clamp(screen.left() + 8., (screen.right() - w - 8.).max(screen.left() + 8.));
    let y = (anchor.top() - 38. - 86.).max(screen.top() + 8.);
    rect(x, y, w, 86.)
}
fn volume_slider(ui: &mut Ui, b: Rect, v: &mut f32, locked: bool) -> bool {
    ui.in_rect("volume", b, |ui| {
        let from = ui.ctx.access_nodes().len();
        let mut changed = ui.add_enabled(!locked, |ui| {
            ui.add(Slider::new(v, 0.0..=1.0).scale(0.59).width(b.width())
                .tint(WHITE).track_color(Color::white(0.18)))
        }).changed();
        ui.ctx.access_label_since(from, tr("Volume"));
        if !locked {
            let wheel = ui.scroll_wheel(ui.make_id("volume-wheel"), b, false, true);
            let next = volume_after_wheel(*v, wheel.y);
            if next != *v {
                *v = next;
                changed = true;
            }
        }
        changed
    })
}
#[cfg(test)]
mod volume_layout_tests {
    use super::*;
    #[test]
    fn compact_volume_boundary_is_explicit() {
        for w in [34., 45.32, 80.915, 81.] { assert!(compact_volume(w)); }
        for w in [81.23, 89.42, 139.12, 193.] { assert!(!compact_volume(w)); }
        // The original wide-layout breakpoint is non-monotonic: both compact
        // ranges must retain volume access, not merely the smallest window.
        for (logical_w, compact) in [
            (640., true), (760., true), (873., true), (874., false),
            (900., false), (961., false), (962., true), (1000., true),
            (1095., true), (1096., false), (1280., false), (2560., false),
        ] {
            let b = (logical_w - 32.0_f32).min(1610.);
            let available = volume_region_width(b);
            assert!(available >= 34. && available <= 193.);
            assert_eq!(compact_volume(available), compact, "viewport {logical_w}");
        }
    }
    #[test]
    fn compact_popup_stays_above_player_and_inside_screen() {
        for (w,h) in [(640.,360.),(760.,540.),(900.,600.),(962.,600.),(1280.,720.),(2560.,1440.)] {
            let screen = rect(0., 0., w, h);
            for x in [16., w * 0.5, w - 50.] {
                let anchor = rect(x, h - 78., 34., 34.);
                let pop = volume_popup_rect(screen, anchor);
                let player_top = anchor.top() - 30.;
                assert!(pop.left() >= screen.left());
                assert!(pop.right() <= screen.right());
                assert!(pop.top() >= screen.top());
                assert!(pop.bottom() < player_top);
                assert!(pop.width() - 24. - 36. > INLINE_VOLUME_MIN);
            }
        }
    }
    #[test]
    fn speaker_and_slider_wheel_adjust_and_clamp() {
        assert!((volume_after_wheel(0.5, 56.) - 0.55).abs() < 1e-6);
        assert!((volume_after_wheel(0.5, -56.) - 0.45).abs() < 1e-6);
        assert_eq!(volume_after_wheel(0.99, 112.), 1.);
        assert_eq!(volume_after_wheel(0.01, -112.), 0.);
        assert_eq!(volume_after_wheel(0.4, 0.), 0.4);
    }
}
/// Marker controls are separate from the existing shuffle/repeat controls.
fn ab_marker_button(ui: &mut Ui, key: &str, a: Rect, symbol: &str, label: &str, selected: bool, enabled: bool) -> bool {
    if !enabled {
        let id = ui.make_id(key);
        if let Some(n) = ui.access(id, rust_glass::accessibility::Role::Button, a) {
            n.label(label);
            n.disabled = true;
        }
        center(ui, a, symbol, 13., Weight::Semibold, MUTED.fade(0.55));
        return false;
    }
    let (r, h) = hit(ui, key, a, label);
    if selected || h > 0. {
        ui.painter().fill(a, Corner::Capsule, if selected { ACCENT.fade(0.22) } else { Color::white(h * 0.1) });
    }
    center(ui, a, symbol, 13., Weight::Semibold, if selected { ACCENT } else { WHITE });
    if r.hovered {
        tooltip(ui.ctx, r.id, a, label);
    }
    r.clicked()
}

impl Desk {
    pub fn ab_available(&self) -> bool {
        self.audio.ab_repeat_available && !self.audio.audio_loading
            && (self.audio.playing || self.audio.paused)
            && (self.remote_target().is_none() || self.v.connect_pending.is_none())
    }

    pub fn ab_action(&mut self, action: rustify_player::AbRepeatAction) {
        if let Some(id) = self.remote_target().map(str::to_owned) {
            if self.v.connect_pending.is_some() {
                self.v.remote_ab.clear();
                return;
            }
            if let Some(cluster) = self.v.connect.cluster.as_ref() {
                let key = connect::AbKey::current(&self.v.connect, &id);
                if let Some((key, ms)) = self.v.remote_ab.action(key, action, &cluster.player, connect::ab_clock_ms()) {
                    let receipt = self.connect.seek_ab(key, ms);
                    self.v.remote_ab.requested(receipt, Instant::now(), ms);
                }
            } else {
                self.v.remote_ab.clear();
            }
        } else if self.ab_available() {
            self.player.send(PlayerCommand::SetAbRepeat {
                generation: self.audio.playback_generation,
                action,
            });
        }
    }

    fn ab_controls(&mut self, ui: &mut Ui, x: f32, y: f32) {
        use rustify_player::{AbRepeat, AbRepeatAction, MIN_AB_GAP_MS};
        let audio = self.audio.clone();
        let start = match audio.ab_repeat {
            AbRepeat::Off => None,
            AbRepeat::Start(ms) | AbRepeat::Active { start_ms: ms, .. } => Some(ms),
        };
        let a_label = match start {
            Some(ms) => tf("Clear A–B repeat (A: {time})", &[("time", &format_ms(ms))]),
            None => tr("Set loop start A").to_string(),
        };
        let a_ready = start.is_some() || audio.position_ms <= audio.duration_ms.saturating_sub(MIN_AB_GAP_MS);
        if ab_marker_button(ui, "ab-start", rect(x - 23., y, 22., 38.), "A", &a_label, start.is_some(), a_ready) {
            self.ab_action(if start.is_some() { AbRepeatAction::Clear } else { AbRepeatAction::SetStart });
        }
        let end = audio.ab_repeat.bounds().map(|(_, b)| b);
        let b_label = match end {
            Some(ms) => tf("Clear A–B repeat (B: {time})", &[("time", &format_ms(ms))]),
            None => tr("Set loop end B (at least 0.5 s after A)").to_string(),
        };
        let b_ready = end.is_some() || start.is_some_and(|a| audio.position_ms >= a.saturating_add(MIN_AB_GAP_MS));
        if ab_marker_button(ui, "ab-end", rect(x + 1., y, 22., 38.), "B", &b_label, end.is_some(), b_ready) {
            self.ab_action(if end.is_some() { AbRepeatAction::Clear } else { AbRepeatAction::SetEnd });
        }
    }

    pub fn progress(&mut self, ui: &mut Ui, a: Rect) {
        let duration = self.audio.duration_ms.max(1);
        let mut pos = displayed_progress(self.audio.position_ms, duration, self.v.seek);
        let pad = if duration >= 3600000 { 62. } else { 46. };
        let b = sub(a, pad, 0., a.width() - 2. * pad, 32.);
        let r = ui.in_rect("seek", b, |ui| {
            ui.add(
                Slider::new(&mut pos, 0.0..=1.0)
                    .tracking()
                    .scale(0.52)
                    .width(b.width())
                    .tint(WHITE)
                    .track_color(Color::white(0.18)),
            )
        });
        if self.ab_available() {
            let start = match self.audio.ab_repeat {
                rustify_player::AbRepeat::Off => None,
                rustify_player::AbRepeat::Start(ms) | rustify_player::AbRepeat::Active { start_ms: ms, .. } => Some(ms),
            };
            if let Some(start) = start {
                let x = |ms: u64| b.left() + b.width() * (ms as f32 / duration as f32).clamp(0., 1.);
                let ax = x(start);
                ui.painter().fill(rect(ax - 1., b.top() + 3., 2., 6.), 1., ACCENT);
                if let Some((_, end)) = self.audio.ab_repeat.bounds() {
                    let bx = x(end);
                    ui.painter().fill(rect(ax, b.top() + 4., (bx - ax).max(0.), 3.), 1., ACCENT.fade(0.7));
                    ui.painter().fill(rect(bx - 1., b.top() + 3., 2., 6.), 1., ACCENT);
                }
            }
        }
        if r.held {
            self.v.seek = Some(pos)
        }
        if r.released || r.changed && !r.held {
            self.v.seek = None;
            if duration > 0 {
                self.seek_active((duration as f32 * pos) as u64)
            }
        }
        center(
            ui,
            sub(a, 0., 0., pad, 32.),
            &format_ms((duration as f32 * pos) as u64),
            12.,
            Weight::Medium,
            MUTED,
        );
        center(
            ui,
            sub(a, a.width() - pad, 0., pad, 32.),
            &format_ms(duration),
            12.,
            Weight::Medium,
            MUTED,
        )
    }
    fn remote_volume_locked(&self) -> bool {
        self.remote_target().is_some_and(|id| {
            self.v
                .connect
                .cluster
                .as_ref()
                .and_then(|c| c.active())
                .is_some_and(|d| d.id == id && d.disable_volume)
        })
    }
    pub fn mute(&mut self) {
        if self.remote_volume_locked() {
            return;
        }
        let volume = self.extra.toggle_mute(self.audio.volume);
        self.set_volume_active(volume);
    }
    fn current_volume(&self, remote: Option<&str>) -> f32 {
        remote.and_then(|id| self.v.connect_volume.as_ref()
            .filter(|rv| rv.target == id).map(|rv| rv.value))
            .unwrap_or(self.audio.volume)
    }
    // Keep the existing coalesced remote-volume update path for both controls.
    pub(crate) fn change_volume(&mut self, remote: Option<String>, v: f32, now: f64) {
        if self.remote_volume_locked() {
            return;
        }
        if let Some(target) = remote {
            if let Some(rv) = self.v.connect_volume.as_mut() {
                rv.target = target;
                rv.value = v;
                rv.changed_at = now;
            } else {
                self.v.connect_volume = Some(RemoteVolume {
                    target, value: v, changed_at: now, sent_at: f64::NEG_INFINITY,
                });
            }
        } else {
            self.player.set_volume(v)
        }
    }
    pub fn volume(&mut self, ui: &mut Ui, a: Rect) {
        let remote = self.remote_target().map(str::to_owned);
        let locked = self.remote_volume_locked();
        let mut v = self.current_volume(remote.as_deref());
        let (speaker, mute_label) = volume_icon(v);
        let compact = compact_volume(a.width());
        let anchor = sub(a, 0., 0., 34., 34.);
        let label = if compact {
            tr("Volume controls  ·  scroll to adjust  ·  M to mute")
        } else {
            mute_label
        };
        let clicked = ui.add_enabled(!locked, |ui| {
            icon(ui, "mute", anchor, speaker, label, self.v.volume_popup_anchor.is_some())
        });
        if locked || !compact {
            self.v.volume_popup_anchor = None;
        } else if self.v.volume_popup_anchor.is_some() {
            self.v.volume_popup_anchor = Some(anchor);
        }
        if clicked {
            if compact {
                self.v.volume_popup_anchor =
                    if self.v.volume_popup_anchor.is_some() { None } else { Some(anchor) };
            } else {
                self.mute();
            }
        }
        let mut changed = false;
        if !locked {
            let wheel = ui.scroll_wheel(ui.make_id("speaker-wheel"), anchor, false, true);
            let next = volume_after_wheel(v, wheel.y);
            changed = next != v;
            v = next;
        }
        if !compact {
            let b = sub(a, 36., 1., a.width() - 36., 32.);
            changed |= volume_slider(ui, b, &mut v, locked);
        }
        if changed {
            self.change_volume(remote, v, ui.ctx.time);
        }
    }
    pub fn volume_popup(&mut self, ctx: &mut Context) {
        let Some(anchor) = self.v.volume_popup_anchor else { return };
        if self.remote_volume_locked() || !ctx.input.focused || self.v.menu.is_some()
            || self.dj.open || self.updater.visible() || self.v.artist_modal.is_some() {
            self.v.volume_popup_anchor = None;
            return;
        }
        let b = volume_popup_rect(ctx.screen, anchor);
        if ctx.input.pressed && ctx.input.pointer.is_some_and(|p| !b.contains(p) && !anchor.contains(p)) {
            self.v.volume_popup_anchor = None;
            return;
        }
        let remote = self.remote_target().map(str::to_owned);
        let mut v = self.current_volume(remote.as_deref());
        Panel::new("volume-popup", b).corner(18.).padding(12.).order(Order::Popover)
            .show(ctx, |ui| {
                let a = ui.available();
                let percent = ((v * 100.).round() as i32).to_string();
                text(ui, sub(a, 0., 0., a.width(), 24.),
                    &tf("Volume {percent}%", &[("percent", &percent)]),
                    15., Weight::Semibold, WHITE);
                let (speaker, label) = volume_icon(v);
                if icon(ui, "popup-mute", sub(a, 0., 28., 34., 34.), speaker, label, false) {
                    self.mute();
                }
                let slider = sub(a, 36., 29., a.width() - 36., 32.);
                if volume_slider(ui, slider, &mut v, false) {
                    self.change_volume(remote, v, ui.ctx.time);
                }
            });
    }
    fn expand_player(&mut self, now: f64) {
        self.v.expanded ^= true;
        if self.v.expanded {
            self.v.stage.reset = true;
            self.v.stage.jump = false;
            if self.v.pane == Pane::Lyrics {
                self.show_mode(1, now)
            }
            self.v.pane = Pane::None;
        } else {
            self.v.fullscreen = false
        }
    }
    pub fn bar(&mut self, ui: &mut Ui, a: Rect) {
        let audio = self.audio.clone();
        let w = a.width();
        let small = w < 930.;
        let x = a.center().x - if small { 13. } else { 0. };
        let width = (w * 0.37).clamp(267., 600.);
        let edge = x - width * 0.5;
        let cover = sub(a, 15., 15., 64., 64.);
        if let Some(t) = &audio.now_playing {
            let old = self.v.bar_old.clone();
            let sign = self.v.bar_sign;
            let ease = if old.is_some() && !self.extra.reduce {
                stage::phase(ui.ctx.time, self.v.bar_since, 0.34)
            } else {
                1.
            };
            let sliding = ease < 1. && old.is_some();
            if sliding {
                ui.ctx.request_repaint();
            }
            if sliding {
                if ease < 0.5 {
                    if let Some(old) = &old {
                        let p = (ease / 0.5).clamp(0., 1.);
                        let ang = p * std::f32::consts::FRAC_PI_2;
                        let c = vec2(
                            cover.center().x - sign * cover.width() * 0.10 * ang.sin(),
                            cover.center().y,
                        );
                        let cb = Rect::from_center_size(
                            c,
                            vec2(
                                cover.width() * ang.cos().max(0.03),
                                cover.height() * (1. - 0.05 * ang.sin()),
                            ),
                        );
                        self.cover_squashed(
                            ui,
                            cb,
                            &old.art,
                            false,
                            Icon::Music,
                            1.,
                            ang.sin() * 0.4,
                        );
                    }
                } else {
                    let q = ((ease - 0.5) / 0.5).clamp(0., 1.);
                    let ang = (1. - q) * std::f32::consts::FRAC_PI_2;
                    let c = vec2(
                        cover.center().x + sign * cover.width() * 0.10 * ang.sin(),
                        cover.center().y,
                    );
                    let cb = Rect::from_center_size(
                        c,
                        vec2(
                            cover.width() * ang.cos().max(0.03),
                            cover.height() * (1. - 0.05 * ang.sin()),
                        ),
                    );
                    self.cover_squashed(ui, cb, &t.art, false, Icon::Music, 1., ang.sin() * 0.32);
                }
            } else if t.narration.is_some() {
                dj::artwork(ui, cover, &audio);
            } else {
                self.cover(ui, cover, &t.art, false, Icon::Music);
            }
            if hit(ui, "full", cover, tr("Now Playing")).0.clicked() {
                self.expand_player(ui.ctx.time)
            }
            let lossless = audio.format_label.starts_with("FLAC ");
            let badge = if sliding {
                None
            } else {
                stream_badge(&audio.format_label)
            };
            let badge_w = badge
                .map(|b| ui.ctx.measure(b, 11., Weight::Semibold).x + 18.)
                .unwrap_or(0.);
            let reserve = if badge.is_some() && !small {
                badge_w + 8.
            } else {
                0.
            };
            let tw = edge - a.left() - if small { 95. } else { 141. } - reserve;
            let title = sub(a, 92., 17., tw, 28.);
            let ar = sub(a, 92., 45., tw, 26.);
            let mut secondary = false;
            if sliding {
                let clip = ui.clip;
                let base = ui.opacity;
                let dx_old = -sign * 26. * ease;
                let dx_new = sign * 26. * (1. - ease);
                let old_alpha = (1. - ease).clamp(0., 1.);
                let new_alpha = ease.clamp(0., 1.);
                ui.clip = clip.intersect(title);
                if let Some(old) = &old {
                    ui.opacity = base * old_alpha;
                    text(
                        ui,
                        title.translate(vec2(dx_old, 0.)),
                        &old.title,
                        16.,
                        Weight::Semibold,
                        WHITE,
                    );
                }
                ui.opacity = base * new_alpha;
                text(
                    ui,
                    title.translate(vec2(dx_new, 0.)),
                    &t.title,
                    16.,
                    Weight::Semibold,
                    WHITE,
                );
                ui.clip = clip.intersect(ar);
                if let Some(old) = &old {
                    ui.opacity = base * old_alpha;
                    text(
                        ui,
                        ar.translate(vec2(dx_old, 0.)),
                        &old.artist_names,
                        14.,
                        Weight::Regular,
                        MUTED,
                    );
                }
                ui.opacity = base * new_alpha;
                text(
                    ui,
                    ar.translate(vec2(dx_new, 0.)),
                    &t.artist_names,
                    14.,
                    Weight::Regular,
                    MUTED,
                );
                ui.opacity = base;
                ui.clip = clip;
            } else {
                let (r, h) = hit(ui, "title", title, &t.title);
                text(
                    ui,
                    title,
                    &t.title,
                    16.,
                    Weight::Semibold,
                    WHITE.lerp(ACCENT, h),
                );
                if r.clicked() {
                    self.expand_player(ui.ctx.time)
                }
                self.v
                    .right_targets
                    .push((cover.union(title).union(ar), Menu::track(t.clone(), None)));
                let mut artist_targets = Vec::new();
                let artist_hit = artist_links(
                    ui,
                    ui.make_id("bar-artists"),
                    ar,
                    &t.artists,
                    &t.artist_names,
                    14.,
                    Weight::Regular,
                    MUTED,
                    &mut artist_targets,
                );
                for (rect, artist) in artist_targets {
                    self.v.right_targets.push((rect, Menu::artist(artist)));
                }
                let mut artist_menu = false;
                if let Some(hit) = artist_hit {
                    if hit.secondary {
                        self.popup(ui.ctx, Menu::artist(hit.artist));
                        artist_menu = true;
                    } else {
                        self.open(ui.ctx, &hit.artist.uri);
                    }
                }
                secondary = self.v.menu.is_none()
                    && !artist_menu
                    && (r.secondary_clicked
                        || ui.ctx.input.secondary_clicked
                            && ui.ctx.input.pointer.is_some_and(|p| {
                                cover.contains(p) || title.contains(p) || ar.contains(p)
                            }));
            }
            if let Some(label) = badge.filter(|_| !small) {
                let b = rect(title.right() + 6., title.center().y - 10., badge_w, 20.);
                let (bg, border, fg) = if lossless {
                    (
                        Color::hex(0x19e68c).fade(0.20),
                        Color::hex(0x19e68c).fade(0.48),
                        Color::hex(0xb9ffdd),
                    )
                } else {
                    (Color::white(0.10), Color::white(0.18), MUTED)
                };
                ui.painter().fill(b, Corner::Capsule, bg);
                ui.painter().stroke(b, Corner::Capsule, 1., border);
                center(ui, b, label, 11., Weight::Semibold, fg);
            }
            if !small
                && t.narration.is_none()
                && !local_files::is_local_uri(&t.uri)
                && icon(
                    ui,
                    "fav",
                    rect(edge - 44., a.top() + 28., 38., 38.),
                    Icon::Heart,
                    tr("Like"),
                    self.saved(&t.uri),
                )
            {
                self.like(ui.ctx, t)
            }
            if secondary && t.narration.is_none() {
                self.popup(ui.ctx, Menu::track(t.clone(), None))
            }
        } else {
            self.cover(ui, cover, &ImageSet::default(), false, Icon::Heart);
            let tw = edge - a.left() - 94.;
            text(
                ui,
                sub(a, 92., 17., tw, 28.),
                tr("Liked Songs"),
                16.,
                Weight::Semibold,
                WHITE,
            );
            text(
                ui,
                sub(a, 92., 45., tw, 26.),
                tr("Ready to play"),
                14.,
                Weight::Regular,
                MUTED,
            );
            if hit(ui, "liked", cover, tr("Liked Songs")).0.clicked() {
                self.go(Route::item(LIKED))
            }
        }
        let y = a.top() + 11.;
        // Six transport items fit the existing minimum 267-DIP row.
        let ab_available = self.ab_available();
        let transport_x = if ab_available { x - 24. } else { x };
        let outer = if ab_available { 86. } else { 110. };
        let inner = if ab_available { 49. } else { 57. };
        if play(
            ui,
            "play",
            rect(transport_x - 22., y, 44., 44.),
            audio.is_playing(),
            audio.audio_loading || self.v.pending_play.is_some(),
        ) {
            self.toggle()
        }
        for (dx, i, s, on) in [
            (-outer, Icon::Shuffle, tr("Shuffle"), audio.shuffle),
            (-inner, Icon::Backward, tr("Previous"), false),
            (inner, Icon::Forward, tr("Next"), false),
            (
                outer,
                if audio.repeat == RepeatMode::Track {
                    Icon::RepeatOne
                } else {
                    Icon::Repeat
                },
                tr("Repeat"),
                audio.repeat != RepeatMode::Off,
            ),
        ] {
            if audio.context_uri == rustify_core::dj::URI
                && matches!(i, Icon::Shuffle | Icon::Repeat | Icon::RepeatOne)
            {
                if dx > 0.
                    && audio
                        .now_playing
                        .as_ref()
                        .is_some_and(|t| t.narration.is_some())
                    && icon(
                        ui,
                        "skip-dj",
                        rect(transport_x + dx - 19., y + 3., 38., 38.),
                        Icon::Music,
                        tr("Skip speech"),
                        false,
                    )
                {
                    self.dj_skip_speech(ui.ctx);
                }
                continue;
            }
            if icon(ui, s, rect(transport_x + dx - 19., y + 3., 38., 38.), i, s, on) {
                match i {
                    Icon::Shuffle => self.toggle_shuffle_active(),
                    Icon::Backward => self.skip(-1),
                    Icon::Forward => self.skip(1),
                    _ => self.cycle_repeat_active(),
                }
            }
        }
        if ab_available {
            self.ab_controls(ui, x + 111., y + 3.);
        }
        self.progress(ui, rect(edge, a.top() + 55., width, 32.));
        let right = a.right() - 14.;
        let step = if small { 32. } else { 37. };
        let n = if small { 4. } else { 5. };
        let mut xx = right - step * n;
        let vol = volume_region_width(w);
        let start = xx - 6. - vol;
        self.dj_button(rect(start - 43., a.center().y - 19., 38., 38.));
        self.volume(ui, rect(start, a.top() + 30., vol, 34.));
        for (i, s, on) in [
            (
                Icon::TrackDetails,
                tr("Track details"),
                self.v.pane == Pane::Details,
            ),
            (
                Icon::Lyrics,
                tr("Lyrics"),
                self.v.pane == Pane::Lyrics || self.v.expanded && self.v.stage.mode == 1,
            ),
            (Icon::MusicQueue, tr("Queue"), self.v.pane == Pane::Queue),
            (Icon::Connect, tr("Connect"), self.v.pane == Pane::Connect),
            (
                if self.v.expanded {
                    Icon::ArrowsIn
                } else {
                    Icon::ArrowsOut
                },
                tr("Now Playing"),
                self.v.expanded,
            ),
        ] {
            if i == Icon::TrackDetails && small {
                continue;
            }
            let b = rect(xx, a.center().y - step * 0.5, step, step);
            if icon(ui, s, b, i, s, on) {
                match i {
                    Icon::TrackDetails => self.v.pane = if on { Pane::None } else { Pane::Details },
                    Icon::Connect => {
                        self.v.pane = if on {
                            Pane::None
                        } else {
                            self.connect.refresh();
                            Pane::Connect
                        }
                    }
                    Icon::Lyrics if self.v.expanded => {
                        self.show_mode(if self.v.stage.mode == 1 { 0 } else { 1 }, ui.ctx.time)
                    }
                    Icon::Lyrics => self.v.pane = if on { Pane::None } else { Pane::Lyrics },
                    Icon::MusicQueue => self.v.pane = if on { Pane::None } else { Pane::Queue },
                    _ => self.expand_player(ui.ctx.time),
                }
            }
            xx += step;
        }
    }
    pub fn drawer(&mut self, ctx: &mut Context, a: Rect, pane_t: f32) {
        if self.v.pane != Pane::None {
            self.v.last_pane = self.v.pane
        }
        let pane = self.v.last_pane;
        Panel::new("drawer", a)
            .presence(pane_t)
            .order(Order::Window)
            .padding(17.)
            .corner(28.)
            .show(ctx, |ui| {
                ui.clip = a.scale_from_center(0.86 + 0.14 * pane_t, 0.64 + 0.36 * pane_t);
                let b = row(ui, 40.);
                if pane == Pane::Queue {
                    let tabs = sub(b, 0., 1., b.width() - 45., 36.);
                    ui.in_rect("queue-tabs", tabs, |ui| {
                        ui.add(
                            Segmented::new(&mut self.v.history_tab, &[tr("Queue"), tr("Recents")])
                                .width(tabs.width()),
                        )
                    });
                } else if matches!(pane, Pane::Connect | Pane::AudioOutput | Pane::Details) {
                    let title = match pane {
                        Pane::Connect => tr("Connect"),
                        Pane::AudioOutput => tr("Audio output"),
                        _ => tr("Now Playing"),
                    };
                    text(
                        ui,
                        sub(b, 0., 0., b.width() - 45., 40.),
                        title,
                        21.,
                        Weight::Bold,
                        WHITE,
                    );
                } else {
                    text(ui, b, tr("Lyrics"), 23., Weight::Bold, WHITE);
                    if icon(
                        ui,
                        "expand",
                        sub(b, b.width() - 80., 2., 36., 36.),
                        Icon::Expand,
                        tr("Expand lyrics"),
                        false,
                    ) {
                        self.v.pane = Pane::None;
                        self.v.expanded = true;
                        self.show_mode(1, ui.ctx.time)
                    }
                }
                if icon(
                    ui,
                    "close",
                    sub(b, b.width() - 36., 2., 36., 36.),
                    Icon::Close,
                    tr("Close"),
                    false,
                ) {
                    self.v.pane = Pane::None
                }
                let audio = self.audio.clone();
                if pane == Pane::Connect {
                    self.connect_pane(ui);
                    return;
                }
                if pane == Pane::AudioOutput {
                    self.devices(ui);
                    return;
                }
                if pane == Pane::Details {
                    self.companion(ui);
                    return;
                }
                if pane == Pane::Queue {
                    if self.v.history_tab == 1 {
                        self.recent_drawer(ui);
                        return;
                    }
                    if let Some(t) = &audio.now_playing {
                        let b = row(ui, 68.);
                        self.v.right_targets.push((b, Menu::track(t.clone(), None)));
                        surface(ui, b, 17., 0.3);
                        self.cover(ui, sub(b, 7., 7., 54., 54.), &t.art, false, Icon::Music);
                        text(
                            ui,
                            sub(b, 73., 10., b.width() - 80., 23.),
                            tr("NOW PLAYING"),
                            11.,
                            Weight::Bold,
                            ACCENT,
                        );
                        text(
                            ui,
                            sub(b, 73., 32., b.width() - 80., 25.),
                            &t.title,
                            16.,
                            Weight::Semibold,
                            WHITE,
                        );
                        let current = hit(ui, "current", b, &t.title).0;
                        if current.clicked() {
                            self.v.expanded = true;
                            self.v.pane = Pane::None
                        } else if current.secondary_clicked {
                            self.popup(ui.ctx, Menu::track(t.clone(), None))
                        }
                    }
                    if audio.upcoming.is_empty() {
                        let a = row(ui, 144.);
                        center(ui, a, tr("Queue is empty"), 19., Weight::Semibold, WHITE);
                        center(
                            ui,
                            a.translate(vec2(0., 30.)),
                            tr("Add a track from its menu."),
                            14.,
                            Weight::Regular,
                            MUTED,
                        );
                        return;
                    }
                    ScrollArea::new().id("songs").fade(6., 24.).show(ui, |ui| {
                        ui.spacing = 3.;
                        let mut prev = None;
                        for (n, item) in audio.upcoming.iter().enumerate() {
                            let kind = match item.source {
                                rustify_player::UpcomingSource::UserQueue(_) => 1,
                                rustify_player::UpcomingSource::Autoplay(_) => 2,
                                _ => 0,
                            };
                            if prev != Some(kind) {
                                prev = Some(kind);
                                let b = row(ui, 30.);
                                let label = match kind {
                                    1 => tr("Next in queue"),
                                    2 => tr("Autoplay"),
                                    _ => audio.context_label.as_str(),
                                };
                                text(ui, b, label, 14., Weight::Semibold, ACCENT);
                                if kind == 1
                                    && self.remote_target().is_none()
                                    && pill(
                                        ui,
                                        "clear",
                                        sub(b, b.width() - 75., 0., 75., 30.),
                                        tr("Clear"),
                                        None,
                                        false,
                                    )
                                {
                                    self.player.send(PlayerCommand::ClearQueue)
                                }
                            }
                            let b = row(ui, 58.);
                            if !b.intersects(&ui.clip) {
                                continue;
                            }
                            let t = &item.track;
                            self.v.right_targets.push((b, Menu::track(t.clone(), None)));
                            let (r, h) = hit(ui, n, b, &t.title);
                            ui.painter().fill(b, 14., Color::white(h * 0.09));
                            self.cover(ui, sub(b, 4., 6., 46., 46.), &t.art, false, Icon::Music);
                            text(
                                ui,
                                sub(b, 61., 4., b.width() - 66., 26.),
                                &t.title,
                                15.,
                                Weight::Semibold,
                                WHITE,
                            );
                            let local = local_files::is_playable_local(&t.uri);
                            if local {
                                let badge = sub(b, b.width() - 97., 31., 90., 20.);
                                center(ui, badge, tr("Local file"), 11., Weight::Medium, ACCENT);
                            }
                            let artists = sub(b, 61., 30., b.width() - 66. - if local { 95. } else { 0. }, 21.);
                            let mut artist_targets = Vec::new();
                            let artist_hit = artist_links(
                                ui,
                                ui.make_id(("queue-artists", n)),
                                artists,
                                &t.artists,
                                &t.artist_names,
                                13.,
                                Weight::Regular,
                                MUTED,
                                &mut artist_targets,
                            );
                            for (rect, artist) in artist_targets {
                                self.v.right_targets.push((rect, Menu::artist(artist)));
                            }
                            let mut artist_menu = false;
                            if let Some(hit) = artist_hit {
                                if hit.secondary {
                                    self.popup(ui.ctx, Menu::artist(hit.artist));
                                    artist_menu = true;
                                } else {
                                    self.open(ui.ctx, &hit.artist.uri);
                                }
                            }
                            if r.clicked() {
                                if self.remote_target().is_some() {
                                    ui.ctx.toast(
                                        Some(Icon::Info),
                                        tr("Queue is controlled on the active device."),
                                    );
                                } else {
                                    self.player.play_upcoming(n)
                                }
                            }
                            if r.secondary_clicked && !artist_menu {
                                self.popup(ui.ctx, Menu::track(t.clone(), None))
                            }
                        }
                    })
                } else {
                    if let Some(song) = &audio.now_playing {
                        self.verse(ui, ui.available(), song, audio.position_ms, false, false)
                    } else {
                        empty(
                            ui,
                            Icon::Mic,
                            tr("Lyrics"),
                            tr("Select a song from Spotify."),
                        )
                    }
                }
            });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lyric_boundaries() {
        let mut l = lyrics::Lyrics::default();
        l.lines = vec![
            lyrics::LyricLine {
                start_ms: 600,
                ..Default::default()
            },
            lyrics::LyricLine {
                start_ms: 1400,
                ..Default::default()
            },
        ];
        assert_eq!(active_line(&l, 501), None);
        assert_eq!(active_line(&l, 600), Some(0));
        assert_eq!(active_line(&l, 1400), Some(1));
        l.sync_type = "UNSYNCED".into();
        assert_eq!(active_line(&l, 1400), None)
    }
    #[test]
    fn progress_updates_once_per_playback_tick() {
        assert_eq!(displayed_progress(124, 1000, None), 0.);
        assert_eq!(displayed_progress(125, 1000, None), 0.125);
        assert_eq!(displayed_progress(999, 1000, None), 0.875);
        assert_eq!(displayed_progress(999, 1000, Some(0.42)), 0.42);
    }
    #[test]
    fn canvas_metadata_errors_are_retried_not_cached_missing() {
        let mut m = Movie::default();
        m.meta_failed(10.);
        assert_eq!(m.available, None);
        assert!(!m.meta_due(11.4));
        assert!(m.meta_due(12.));
        m.meta_failed(12.);
        assert!(!m.meta_due(15.9));
        assert!(m.meta_due(16.));
        m.meta_loaded(canvas::CanvasInfo::default());
        assert_eq!(m.available, Some(true));
        assert!(m.info.is_some());
        assert!(m.meta_due(0.));
        m.meta_missing();
        assert_eq!(m.available, Some(false));
        assert!(m.info.is_none());
    }
    #[test]
    fn canvas_tokens_and_video_failures_keep_canvas_known() {
        let mut m = Movie::default();
        let first = m.next_token();
        let second = m.next_token();
        assert!(second > first);
        m.meta_loaded(canvas::CanvasInfo::default());
        m.video_failed(5.);
        assert_eq!(m.available, Some(true));
        assert!(!m.video_due(6.4));
        assert!(m.video_due(6.5));
        m.video_failed(7.);
        assert_eq!(m.available, Some(true));
        m.video_failed(12.);
        assert_eq!(m.available, Some(false));
        assert!(!m.video_due(100.));
        m.video_loaded(20., vec![Arc::new(vec![0; 16])]);
        assert_eq!(m.available, Some(true));
        assert_eq!(m.frames.len(), 1);
        assert!(m.video_due(20.));
    }
}
