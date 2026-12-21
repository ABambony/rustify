use super::*;
use menus::Menu;
use worker::{FPS, VH, VW};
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
        *self = Self::default()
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
pub fn active_line(l: &lyrics::Lyrics, ms: u64) -> Option<usize> {
    if l.sync_type == "UNSYNCED" {
        return None;
    }
    l.lines.partition_point(|x| x.start_ms <= ms).checked_sub(1)
}
impl Desk {
    pub fn progress(&mut self, ui: &mut Ui, a: Rect) {
        let duration = self.audio.duration_ms;
        let mut pos = self
            .v
            .seek
            .unwrap_or(self.audio.position_ms as f32 / duration.max(1) as f32)
            .clamp(0., 1.);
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
        if r.held {
            self.v.seek = Some(pos)
        }
        if r.released || r.changed && !r.held {
            self.v.seek = None;
            if duration > 0 {
                self.player.seek_ms((duration as f32 * pos) as u64)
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
    pub fn mute(&mut self) {
        self.player
            .set_volume(self.extra.toggle_mute(self.audio.volume))
    }
    pub fn volume(&mut self, ui: &mut Ui, a: Rect) {
        let mut v = self.audio.volume;
        if icon(
            ui,
            "mute",
            sub(a, 0., 0., 34., 34.),
            if v == 0.0 {
                Icon::VolumeX
            } else {
                Icon::Volume
            },
            "Mute  ·  M",
            false,
        ) {
            self.mute()
        }
        let b = sub(a, 36., 1., a.width() - 36., 32.);
        if ui
            .in_rect("volume", b, |ui| {
                ui.add(
                    Slider::new(&mut v, 0.0..=1.0)
                        .scale(0.59)
                        .width(b.width())
                        .tint(WHITE)
                        .track_color(Color::white(0.18)),
                )
            })
            .changed()
        {
            self.player.set_volume(v)
        }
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
            if hit(ui, "full", cover, "Now Playing").0.clicked() {
                self.expand_player(ui.ctx.time)
            }
            let tw = edge - a.left() - if small { 95. } else { 141. };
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
                if let Some(uri) = artist_links(
                    ui,
                    ui.make_id("bar-artists"),
                    ar,
                    &t.artists,
                    &t.artist_names,
                    14.,
                    Weight::Regular,
                    MUTED,
                ) {
                    self.open(ui.ctx, &uri)
                }
                secondary = r.secondary_clicked
                    || ui.ctx.input.secondary_clicked
                        && ui.ctx.input.pointer.is_some_and(|p| {
                            cover.contains(p) || title.contains(p) || ar.contains(p)
                        });
            }
            if !small
                && t.narration.is_none()
                && !local_files::is_local_uri(&t.uri)
                && icon(
                    ui,
                    "fav",
                    rect(edge - 44., a.top() + 28., 38., 38.),
                    Icon::Heart,
                    "Like",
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
                "Liked Songs",
                16.,
                Weight::Semibold,
                WHITE,
            );
            text(
                ui,
                sub(a, 92., 45., tw, 26.),
                "Ready to play",
                14.,
                Weight::Regular,
                MUTED,
            );
            if hit(ui, "liked", cover, "Liked Songs").0.clicked() {
                self.go(Route::item(LIKED))
            }
        }
        let y = a.top() + 11.;
        if play(
            ui,
            "play",
            rect(x - 22., y, 44., 44.),
            audio.is_playing(),
            audio.audio_loading || self.v.pending_play.is_some(),
        ) {
            self.toggle()
        }
        for (dx, i, s, on) in [
            (-110., Icon::Shuffle, "Shuffle", audio.shuffle),
            (-57., Icon::Backward, "Previous", false),
            (57., Icon::Forward, "Next", false),
            (
                110.,
                if audio.repeat == RepeatMode::Track {
                    Icon::RepeatOne
                } else {
                    Icon::Repeat
                },
                "Repeat",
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
                        rect(x + dx - 19., y + 3., 38., 38.),
                        Icon::Music,
                        "Skip speech",
                        false,
                    )
                {
                    self.dj_skip_speech(ui.ctx);
                }
                continue;
            }
            if icon(ui, s, rect(x + dx - 19., y + 3., 38., 38.), i, s, on) {
                match i {
                    Icon::Shuffle => self.player.toggle_shuffle(),
                    Icon::Backward => self.skip(-1),
                    Icon::Forward => self.skip(1),
                    _ => self.player.cycle_repeat(),
                }
            }
        }
        self.progress(ui, rect(edge, a.top() + 55., width, 32.));
        let right = a.right() - 14.;
        let start = x + width * 0.5 + 5.;
        let step = if small { 32. } else { 37. };
        let n = if small { 4. } else { 5. };
        let mut xx = right - step * n;
        let vol = (xx - start - 50.).clamp(34., 193.);
        let start = xx - 6. - vol;
        self.dj_button(rect(start - 43., a.center().y - 19., 38., 38.));
        if vol > 81. {
            self.volume(ui, rect(start, a.top() + 30., vol, 34.))
        } else if vol > 33.
            && icon(
                ui,
                "mute",
                rect(start, a.top() + 30., 34., 34.),
                Icon::Volume,
                "Mute",
                false,
            )
        {
            self.mute()
        }
        for (i, s, on) in [
            (Icon::Info, "Track details", self.v.pane == Pane::Details),
            (
                Icon::Mic,
                "Lyrics",
                self.v.pane == Pane::Lyrics || self.v.expanded && self.v.stage.mode == 1,
            ),
            (Icon::Queue, "Queue", self.v.pane == Pane::Queue),
            (Icon::Devices, "Audio output", self.v.pane == Pane::Devices),
            (
                if self.v.expanded {
                    Icon::ChevronDown
                } else {
                    Icon::Expand
                },
                "Now Playing",
                self.v.expanded,
            ),
        ] {
            if i == Icon::Info && small {
                continue;
            }
            let b = rect(xx, a.center().y - step * 0.5, step, step);
            if icon(ui, s, b, i, s, on) {
                match i {
                    Icon::Info => self.v.pane = if on { Pane::None } else { Pane::Details },
                    Icon::Devices => {
                        self.v.pane = if on {
                            Pane::None
                        } else {
                            self.jobs.outputs();
                            Pane::Devices
                        }
                    }
                    Icon::Mic if self.v.expanded => {
                        self.show_mode(if self.v.stage.mode == 1 { 0 } else { 1 }, ui.ctx.time)
                    }
                    Icon::Mic => self.v.pane = if on { Pane::None } else { Pane::Lyrics },
                    Icon::Queue => self.v.pane = if on { Pane::None } else { Pane::Queue },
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
                            Segmented::new(&mut self.v.history_tab, &["Queue", "Recents"])
                                .width(tabs.width()),
                        )
                    });
                } else if matches!(pane, Pane::Devices | Pane::Details) {
                    text(
                        ui,
                        b,
                        if pane == Pane::Devices {
                            "Audio output"
                        } else {
                            "Now Playing"
                        },
                        21.,
                        Weight::Bold,
                        WHITE,
                    );
                } else {
                    text(ui, b, "Lyrics", 23., Weight::Bold, WHITE);
                    if icon(
                        ui,
                        "expand",
                        sub(b, b.width() - 80., 2., 36., 36.),
                        Icon::Expand,
                        "Expand lyrics",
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
                    "Close",
                    false,
                ) {
                    self.v.pane = Pane::None
                }
                let audio = self.audio.clone();
                if pane == Pane::Devices {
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
                        surface(ui, b, 17., 0.3);
                        self.cover(ui, sub(b, 7., 7., 54., 54.), &t.art, false, Icon::Music);
                        text(
                            ui,
                            sub(b, 73., 10., b.width() - 80., 23.),
                            "NOW PLAYING",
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
                        if hit(ui, "current", b, &t.title).0.clicked() {
                            self.v.expanded = true;
                            self.v.pane = Pane::None
                        }
                    }
                    if audio.upcoming.is_empty() {
                        empty(
                            ui,
                            Icon::Queue,
                            "Queue is empty",
                            "Add a track from its menu.",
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
                                    1 => "Next in queue",
                                    2 => "Autoplay",
                                    _ => audio.context_label.as_str(),
                                };
                                text(ui, b, label, 14., Weight::Semibold, ACCENT);
                                if kind == 1
                                    && pill(
                                        ui,
                                        "clear",
                                        sub(b, b.width() - 75., 0., 75., 30.),
                                        "Clear",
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
                            let artists = sub(b, 61., 30., b.width() - 66., 21.);
                            if let Some(uri) = artist_links(
                                ui,
                                ui.make_id(("queue-artists", n)),
                                artists,
                                &t.artists,
                                &t.artist_names,
                                13.,
                                Weight::Regular,
                                MUTED,
                            ) {
                                self.open(ui.ctx, &uri)
                            }
                            if r.clicked() {
                                self.player.play_upcoming(n)
                            }
                            if r.secondary_clicked {
                                self.popup(ui.ctx, Menu::track(t.clone(), None))
                            }
                        }
                    })
                } else {
                    if let Some(song) = &audio.now_playing {
                        self.verse(ui, ui.available(), song, audio.position_ms, false, false)
                    } else {
                        empty(ui, Icon::Mic, "Lyrics", "Select a song from Spotify.")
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
}
