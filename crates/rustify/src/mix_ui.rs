//! Spotify's Mix interface: the Edit transition panel and its full-screen editor.
use super::*;
use crate::mixer::{self, Editor};
use rust_glass::accessibility::Role;
use rust_glass::context::Cursor;
use rust_glass::geometry::lerp;
use rustify_core::mix::{Beatmatch, FxStyle, LoopStyle, Preset, Tempo, Transition};
use rustify_player::{Blend, EqBlend, FilterBlend, VolumeBlend};
use std::hash::Hash;

const CARD_BG: u32 = 0x1f1f1f;
const HOVER_BG: u32 = 0x303030;
const GREEN: u32 = 0x1ed760;
const WAVE_ORANGE: u32 = 0xc98335;
const WAVE_BLUE: u32 = 0x1737b1;
const WAVE_CREAM: u32 = 0xf0e6d2;
const CURVE_CYAN: u32 = 0x39b8e8;
const CURVE_YELLOW: u32 = 0xf8c828;
const CURVE_PURPLE: u32 = 0xb56cf0;

fn green_button(ui: &mut Ui, key: impl Hash, a: Rect, label: &str, enabled: bool) -> bool {
    let (r, h) = hit(ui, key, a, label);
    let d = press(ui, &r);
    let b = a.shrink(d * 1.2);
    let top = Color::hex(GREEN).lerp(Color::hex(0x3be478), h * 0.8);
    let bottom = Color::hex(GREEN).lerp(Color::hex(0x18c557), h * 0.5);
    let op = if enabled { 1. } else { 0.78 };
    ui.painter().gradient(b, Corner::Capsule, top.fade(op), bottom.fade(op), vec2(0., 1.));
    center(ui, b, label, 13., Weight::Bold, Color::hex(0x121212).fade(op));
    if r.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }
    r.clicked() && enabled
}

fn mix_icon_button(ui: &mut Ui, key: impl Hash, a: Rect, i: Icon, label: &str, enabled: bool) -> bool {
    if !enabled {
        ui.painter().icon(a.center(), 19., i, muted_color().fade(0.45));
        return false;
    }
    let (r, h) = hit(ui, key, a, label);
    ui.painter().fill(a, Corner::Capsule, Color::white(0.11 * h));
    ui.painter().icon(a.center(), 19., i, muted_color().lerp(text_color(), h));
    if r.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }
    r.clicked()
}

fn label_chip(ui: &mut Ui, a: Rect, s: &str, size: f32, weight: Weight, fill: Color, fg: Color) {
    ui.painter().fill(a, 4., fill);
    let l = ui.layout_text(s, &TextStyle::new(size).weight(weight));
    ui.painter().text(a.center() - l.size * 0.5, &l, fg);
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

fn volume_gains(volume: VolumeBlend, p: f32) -> (f32, f32) {
    let p = p.clamp(0., 1.);
    let smooth = |x: f32| x * x * (3. - 2. * x);
    let ramp = |from: f32, to: f32| ((p - from) / (to - from)).clamp(0., 1.);
    match volume {
        VolumeBlend::Smooth => ((p * std::f32::consts::FRAC_PI_2).cos(), (p * std::f32::consts::FRAC_PI_2).sin()),
        VolumeBlend::Linear => (1. - p, p),
        VolumeBlend::Overlap => ((3. * (1. - p)).min(1.), (3. * p).min(1.)),
        VolumeBlend::Cut => {
            let enters = ((p - 0.495) / 0.01).clamp(0., 1.);
            (1. - enters, enters)
        }
        VolumeBlend::FadeInFadeOut => (1. - smooth(p), smooth(p)),
        VolumeBlend::CutInFadeOut => (1. - smooth(p), (3. * p).min(1.)),
        VolumeBlend::FadeInCutOut => (1. - ramp(0.66, 1.0), smooth(p)),
        VolumeBlend::FadeInFastOut => ((1. - p).powf(1.5), p * p),
        VolumeBlend::SlowInFastOut => ((1. - p).sqrt(), p * p),
        VolumeBlend::Switcheroo => ((1. - p).powi(4), p.powi(4)),
    }
}

fn volume_gain(which: usize, volume: VolumeBlend, u: f32) -> f32 {
    let (out, into) = volume_gains(volume, u);
    if which == 0 { out } else { into }
}

/// The EQ curve shown in yellow. `None` when there is no EQ motion.
fn eq_gain(which: usize, eq: EqBlend, u: f32) -> Option<f32> {
    let step = |at: f32| Some(if which == 0 { (u < at) as u8 as f32 } else { (u >= at) as u8 as f32 });
    let cross = |from: f32, to: f32| {
        let v = smooth(((u - from) / (to - from)).clamp(0., 1.));
        Some(if which == 0 { 1. - v } else { v })
    };
    match eq {
        EqBlend::None => None,
        EqBlend::BassSwap => step(0.5),
        EqBlend::BassSwapAtEnd => step(0.75),
        EqBlend::BassSwapAtStart => step(0.2),
        EqBlend::BassCuts => step(0.5),
        EqBlend::NoBass => cross(0.33, 0.66),
        EqBlend::StartFadeOut => cross(0.05, 0.35),
        EqBlend::BassFadeOut => cross(0.2, 0.9),
        EqBlend::Rise | EqBlend::EqSwap => Some(if which == 0 { 1. - smooth(u) } else { smooth(u) }),
    }
}

fn filter_curve(which: usize, filter: FilterBlend, u: f32) -> Option<f32> {
    let out = matches!(filter, FilterBlend::LowPass | FilterBlend::HighPass | FilterBlend::LowPassInLowPass | FilterBlend::LowPassInHighPass | FilterBlend::HighPassInHighPass | FilterBlend::HighPassInLowPass | FilterBlend::HighPassHalf);
    let into = matches!(filter, FilterBlend::LowPassIn | FilterBlend::HighPassIn | FilterBlend::LowPassInLowPass | FilterBlend::LowPassInHighPass | FilterBlend::HighPassInHighPass | FilterBlend::HighPassInLowPass);
    if (which == 0 && out) || (which == 1 && into) { Some(1. - u) } else { None }
}

fn mix_select(ui: &mut Ui, id: Id, anchor: Rect, options: &[&str], selected: usize) -> Option<usize> {
    let mut picked = None;
    let width = anchor.width().clamp(240., 360.);
    popup(ui.ctx, id, anchor, width, |ui| {
        for (i, label) in options.iter().enumerate() {
            if ui.add(MenuItem::new(label).checked(i == selected)).clicked {
                picked = Some(i);
            }
        }
    });
    if picked.is_some() {
        ui.ctx.set_popup(id, false);
    }
    picked
}

fn mix_control(
    ui: &mut Ui,
    key: (&'static str, u8),
    a: Rect,
    label: &str,
    color: Color,
    options: &[&str],
    selected: usize,
    enabled: bool,
) -> Option<usize> {
    let id = ui.make_id(key);
    let (r, h) = if enabled {
        let (r, h) = hit(ui, key, a, label);
        (Some(r), h)
    } else {
        (None, 0.)
    };
    let d = r.as_ref().map_or(0., |r| press(ui, r));
    let b = a.shrink(d * 0.8);
    let bg = Color::hex(0x1f1f1f).lerp(Color::hex(0x2a2a2a), h);
    ui.painter().fill(b, 8., bg.fade(if enabled { 1. } else { 0.55 }));
    let cy = a.center().y;
    ui.painter().fill(Rect::from_center_size(vec2(a.left() + 17., cy), vec2(3., 14.)), 2., color.fade(if enabled { 1. } else { 0.45 }));
    text(ui, sub(a, 28., 0., a.width() - 80., a.height()), label, 14., Weight::Regular, if enabled { WHITE } else { MUTED.fade(0.6) });
    let value = options.get(selected).copied().unwrap_or("");
    let lv = ui.layout_text(value, &TextStyle::new(14.).weight(Weight::Regular));
    let maxw = (a.width() - 128.).max(24.);
    let value = if lv.size.x > maxw {
        let l = clamp(ui, value, 14., Weight::Regular, maxw, 1);
        (l.size.x, l)
    } else {
        (lv.size.x, lv)
    };
    ui.painter().text(vec2(a.right() - 32. - value.0, (cy - value.1.size.y * 0.5).round()), &value.1, muted_color().lerp(text_color(), h * 0.6).fade(if enabled { 1. } else { 0.5 }));
    ui.painter().icon(vec2(a.right() - 18., cy), 14., Icon::ChevronDown, muted_color().fade(if enabled { 1. } else { 0.45 }));
    if let Some(r) = r {
        if r.clicked() {
            ui.ctx.set_popup(id, !ui.ctx.popup_open(id));
        }
    }
    if enabled {
        mix_select(ui, id, a, options, selected)
    } else {
        None
    }
}

fn mix_toggle_row(ui: &mut Ui, key: (&'static str, u8), a: Rect, label: &str, on: bool, enabled: bool, unavailable: bool) -> bool {
    if !enabled {
        ui.painter().fill(a, 6., Color::hex(0x1f1f1f).fade(0.55));
        text(ui, sub(a, 16., 0., a.width() - 68., a.height()), label, 14., Weight::Regular, MUTED.fade(0.6));
        let sw = Rect::from_center_size(vec2(a.right() - 34., a.center().y), vec2(42., 24.));
        ui.painter().fill(sw, Corner::Capsule, Color::hex(0x535353).fade(0.5));
        ui.painter().fill(Rect::from_center_size(vec2(sw.left() + 12., sw.center().y), Vec2::splat(20.)), Corner::Capsule, Color::white(0.55));
        if unavailable {
            let r = ui.interact(ui.make_id(key), a, Sense::Hover);
            if r.hovered {
                tooltip(ui.ctx, r.id, a, tr("Beat matching not possible between these tracks"));
            }
        }
        return false;
    }
    let (r, h) = hit(ui, key, a, label);
    let d = press(ui, &r);
    let bg = Color::hex(0x1f1f1f).lerp(Color::hex(0x2a2a2a), h);
    ui.painter().fill(a.shrink(d * 0.8), 6., bg);
    text(ui, sub(a, 16., 0., a.width() - 68., a.height()), label, 14., Weight::Regular, WHITE);
    let t = ui.ctx.animate_bool(r.id.with("on"), on, Tuning::SNAP);
    let sw = Rect::from_center_size(vec2(a.right() - 34., a.center().y), vec2(42., 24.));
    ui.painter().fill(sw, Corner::Capsule, Color::hex(0x535353).lerp(Color::hex(0x1db954), t));
    let knob_x = lerp(sw.left() + 12., sw.right() - 12., t);
    ui.painter().fill(Rect::from_center_size(vec2(knob_x, sw.center().y), Vec2::splat(20.)), Corner::Capsule, Color::WHITE);
    if r.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }
    r.clicked()
}

impl Desk {
    /// How far the Mix editor and its full-screen form are open, 0 to 1.
    pub fn mix_panel_motion(&mut self, ctx: &mut Context) -> (f32, f32) {
        let active = self.mixer.editor.as_ref().map(|e| e.list.clone());
        if let Some(list) = active {
            if !self.extra.mixes.get(&list).is_some_and(|m| m.on) {
                if let Some(e) = self.mixer.editor.as_mut().filter(|e| e.closing.is_none()) {
                    e.closing = Some(ctx.time);
                }
            }
        }
        let open = self.mixer.editor.as_ref().is_some_and(|e| e.closing.is_none());
        let expanded = self.mixer.editor.as_ref().is_some_and(|e| e.expanded && e.closing.is_none());
        let t = ctx.animate_bool(Id::new("mix-panel-vis"), open, Tuning::new(0.24, 1.)).clamp(0., 1.);
        let full = ctx.animate_bool(Id::new("mix-panel-full"), expanded, Tuning::new(0.26, 1.)).clamp(0., 1.);
        if !open && t <= 0.001 {
            if self.mixer.editor.as_ref().is_some_and(|e| e.closing.is_some()) {
                self.mixer.editor = None;
            }
        }
        if (open && t < 1.) || (!open && t > 0.001) || (expanded && full < 1.) || (!expanded && full > 0.001) {
            ctx.request_repaint();
        }
        (t, full)
    }

    fn can_beatmatch(&self, songs: &[Track; 2]) -> bool {
        let ready = songs.iter().all(|s| self.mixer.grids.get(&s.uri).is_some_and(|g| g.is_some()));
        let (Some(a), Some(b)) = (self.tempo(&songs[0].uri), self.tempo(&songs[1].uri)) else { return false };
        if !ready || a.bpm <= 0. || b.bpm <= 0. {
            return false;
        }
        let ratio = a.bpm / b.bpm;
        [1., 2., 0.5].iter().any(|k| (0.92..=1.08).contains(&(ratio * k)))
    }

    fn mix_draw_tempo(&self, ui: &mut Ui, right: f32, cy: f32, tempo: &Tempo, warn: bool) -> f32 {
        let mut x = right;
        if !tempo.key.is_empty() {
            let kw = ui.ctx.measure(&tempo.key, 11., Weight::Bold).x + 10.;
            let kr = sub(Rect { min: vec2(x - kw, cy - 9.), max: vec2(x, cy + 9.) }, 0., 0., kw, 18.);
            mixer::key_chip(ui, kr, tempo);
            x -= kw + 8.;
        }
        let bpm = format!("{:.0} BPM", tempo.bpm);
        let bw = ui.ctx.measure(&bpm, 13., Weight::Regular).x;
        let l = ui.layout_text(&bpm, &TextStyle::new(13.).weight(Weight::Regular));
        let c = if warn { Color::hex(0xffa42b) } else { muted_color() };
        ui.painter().text(vec2(x - bw, (cy - l.size.y * 0.5).round()), &l, c);
        x -= bw + 5.;
        if warn {
            ui.painter().icon(vec2(x - 7., cy), 14., Icon::WarningCircle, c);
            x -= 16.;
        }
        x
    }

    fn mix_track_row(&mut self, ui: &mut Ui, a: Rect, song: &Track, warn: bool) {
        let cover = Rect::from_center_size(vec2(a.left() + 12., a.center().y), Vec2::splat(24.));
        self.cover(ui, cover, &song.art, false, Icon::Music);
        let tempo = self.tempo(&song.uri).cloned();
        let right = if let Some(t) = &tempo { self.mix_draw_tempo(ui, a.right(), a.center().y, t, warn) } else { a.right() };
        let x0 = a.left() + 30.;
        let w = (right - x0 - 8.).max(10.);
        let title = if song.title.is_empty() { tr("Untitled") } else { song.title.as_str() };
        let title_full = ui.ctx.measure(title, 13., Weight::Bold).x;
        let artists = i18n::label(&song.artist_names);
        let title_w = title_full.min(w);
        let lt = clamp(ui, title, 13., Weight::Bold, w, 1);
        ui.painter().text(vec2(x0, (a.center().y - lt.size.y * 0.5).round()), &lt, WHITE);
        let sep = " · ";
        let sep_w = ui.ctx.measure(sep, 12.5, Weight::Regular).x;
        if !artists.is_empty() && w - title_w > sep_w + 22. {
            let ax = x0 + title_w + 2.;
            let aw = (right - ax - 4.).max(10.);
            let ls = ui.layout_text(sep, &TextStyle::new(12.5).weight(Weight::Regular));
            ui.painter().text(vec2(ax, (a.center().y - ls.size.y * 0.5).round()), &ls, muted_color().fade(0.75));
            let la = clamp(ui, artists, 12.5, Weight::Regular, (aw - sep_w).max(8.), 1);
            ui.painter().text(vec2(ax + sep_w, (a.center().y - la.size.y * 0.5).round()), &la, muted_color());
        }
    }

    fn mix_minimap(&mut self, ui: &mut Ui, a: Rect, songs: &[Track; 2], blend: &Blend) {
        ui.painter().fill(a, 6., Color::hex(CARD_BG));
        ui.painter().stroke(a, 6., 2., Color::hex(0x333333));
        let pad = 8.;
        let w = (a.width() - 2. * pad).max(10.);
        let grids = [self.grid(&songs[0].uri), self.grid(&songs[1].uri)];
        let speed = blend.speed.max(0.01);
        let dur_a = songs[0].duration_ms.max(1) as f64;
        let dur_b = songs[1].duration_ms.max(1) as f64;
        let b_start = blend.leave_ms as f64 - blend.enter_ms as f64 / speed as f64;
        let b_end = b_start + dur_b;
        let t0 = 0f64.min(b_start);
        let t1 = dur_a.max(b_end);
        let span = (t1 - t0).max(1.);
        let map_x = |ms: f64| a.left() + pad + ((ms - t0) / span) as f32 * w;
        let lane_h = (a.height() - 20.) * 0.5;
        let top_cy = a.top() + 9. + lane_h * 0.5;
        let bot_cy = a.center().y + 1. + lane_h * 0.5;
        let step = 1.8;
        let n = (w / step).max(1.) as usize;
        let mut p = ui.painter();
        for i in 0..n {
            let x = a.left() + pad + i as f32 * step;
            let wall = t0 + (i as f64 / n as f64) * span;
            for (lane, grid, song) in [(0, &grids[0], &songs[0]), (1, &grids[1], &songs[1])] {
                let Some(grid) = grid.as_ref().filter(|g| !g.wave.is_empty()) else { continue };
                let pos = if lane == 0 {
                    if wall < 0. || wall > dur_a { continue; }
                    wall as f32
                } else {
                    let rel = wall - b_start;
                    if rel < 0. || rel > dur_b { continue; }
                    (rel as f32 * speed).min(song.duration_ms as f32)
                };
                let frac = (pos / song.duration_ms.max(1) as f32).clamp(0., 1.);
                let b = grid.wave[((frac * grid.wave.len() as f32) as usize).min(grid.wave.len() - 1)];
                let amp = b.into_iter().max().unwrap_or(0) as f32 / 255.;
                let cy = if lane == 0 { top_cy } else { bot_cy };
                let h = (amp * lane_h * 0.42).max(0.6);
                p.fill(Rect::from_center_size(vec2(x, cy), vec2(1.6, h)), 0., Color::hex(WAVE_ORANGE).fade(0.7));
                let low = b[0] as f32 / 255.;
                if low > 0.15 { p.fill(Rect::from_center_size(vec2(x, cy), vec2(1.6, (h * low).max(0.8))), 0., Color::hex(WAVE_BLUE).fade(0.55)); }
            }
        }
        let _ = p;
        let vx0 = map_x(blend.leave_ms as f64);
        let vx1 = map_x((blend.leave_ms + blend.length_ms) as f64);
        let view = rect(vx0, a.top() + 4., (vx1 - vx0).max(8.), a.height() - 8.);
        ui.painter().fill(view, 3., Color::white(0.12));
        ui.painter().stroke(view, 3., 1.2, Color::white(0.35));
    }

    /// The docked panel or expanded page body. Called inside a plain dark slab.
    pub(crate) fn spotify_mix_editor(&mut self, ui: &mut Ui) {
        let Some(mut e) = self.mixer.editor.take() else { return };
        let closing = e.closing.is_some();
        ui.enabled = !closing;
        let full = ui.available();
        if full.width() < 120. || full.height() < 80. {
            self.mixer.editor = Some(e);
            return;
        }
        let wide = full.width() >= 620.;
        let pad = 16.;
        let content = Rect { min: full.min + vec2(pad, 0.), max: full.max - vec2(pad, 0.) };
        let head_h = 58.;
        let head = sub(content, 0., if wide { 10. } else { 6. }, content.width(), head_h);
        let mut close = false;
        let mut x = head.right();
        let close_r = Rect::from_center_size(vec2(x - 17., head.center().y), Vec2::splat(34.));
        x -= 34.;
        if icon(ui, "mix-close", close_r, Icon::Close, tr("Close"), false) {
            close = true;
        }
        let expand_r = Rect::from_center_size(vec2(x - 17., head.center().y), Vec2::splat(34.));
        x -= 34.;
        let exp_label = if e.expanded { tr("Exit fullscreen") } else { tr("Expand to fullscreen") };
        if icon(ui, "mix-expand", expand_r, if e.expanded { Icon::ArrowsIn } else { Icon::ArrowsOut }, exp_label, false) {
            e.expanded = !e.expanded;
            ui.ctx.request_repaint();
        }
        let save_w = 64.;
        let save_r = Rect::from_center_size(vec2(x - save_w * 0.5, head.center().y), vec2(save_w, 32.));
        x -= save_w + 6.;
        let can_save = e.draft != e.saved;
        if green_button(ui, "mix-save", save_r, tr("Save"), can_save) {
            self.commit_mix_draft(&mut e);
        }
        if wide {
            let redo_r = Rect::from_center_size(vec2(x - 16., head.center().y), Vec2::splat(32.));
            x -= 32.;
            if mix_icon_button(ui, "mix-redo", redo_r, Icon::Redo, tr("Redo"), !e.redo.is_empty()) {
                Desk::redo_draft(&mut e);
            }
            let undo_r = Rect::from_center_size(vec2(x - 16., head.center().y), Vec2::splat(32.));
            x -= 34.;
            if mix_icon_button(ui, "mix-undo", undo_r, Icon::Undo, tr("Undo"), !e.undo.is_empty()) {
                Desk::undo_draft(&mut e);
            }
        }
        let show_beta = full.width() > 330.;
        let beta_w = if show_beta { ui.ctx.measure("Beta", 11., Weight::Bold).x + 12. } else { 0. };
        let title_w = (x - 8. - content.left() - if show_beta { beta_w + 8. } else { 0. }).max(24.);
        let title = clamp(ui, tr("Edit transition"), 16., Weight::Bold, title_w, 1);
        let title_y = (head.center().y - title.size.y * 0.5).round();
        ui.painter().text(vec2(content.left(), title_y), &title, WHITE);
        if show_beta {
            let bx = content.left() + title.size.x.min(title_w) + 8.;
            let br = Rect { min: vec2(bx, head.center().y - 9.), max: vec2(bx + beta_w, head.center().y + 9.) };
            label_chip(ui, br, "Beta", 11., Weight::Bold, Color::hex(GREEN), Color::hex(0x121212));
        }
        let body = Rect { min: vec2(content.left(), head.bottom() + if wide { 8. } else { 4. }), max: vec2(content.right(), full.bottom() - 6.) };
        let body_h = body.height().max(10.);
        if let Some(until) = e.preview_until {
            if ui.ctx.time >= until {
                if e.previewing && self.audio.context_uri == e.list && self.audio.is_playing() {
                    self.toggle();
                }
                e.previewing = false;
                e.preview_until = None;
            }
        }
        if e.previewing {
            ui.ctx.request_repaint_after(Duration::from_millis(80));
        }
        let songs = e.songs.clone();
        let blend = self.planned([&songs[0], &songs[1]], e.draft.as_ref());
        let visual = blend.or_else(|| self.planned([&songs[0], &songs[1]], None));
        let controls_enabled = blend.is_some();
        if e.preview_dirty {
            let no_transition = e.draft.as_ref().is_some_and(|t| t.preset == Some(Preset::NoTransition));
            if no_transition || e.closing.is_some() {
                e.preview_dirty = false;
                e.preview_at = None;
            } else if let Some(at) = e.preview_at {
                if ui.ctx.time >= at {
                    e.preview_dirty = false;
                    e.preview_at = None;
                    if let Some(b) = blend {
                        self.listen_pair(&e.list, &songs, &b);
                        e.previewing = true;
                        e.preview_until = Some(ui.ctx.time + 3. + b.length_ms as f64 / 1000. + 1.5);
                    }
                } else {
                    ui.ctx.request_repaint_after(Duration::from_millis(60));
                }
            } else {
                e.preview_at = Some(ui.ctx.time + 0.2);
                ui.ctx.request_repaint_after(Duration::from_millis(230));
            }
        }
        let mut nav: Option<[Track; 2]> = None;
        ui.in_rect(("mix-body", e.opened.to_bits() as u64), body, |ui| {
            ScrollArea::new().id("mix-scroll").height(body_h).bar_inset(2.).show(ui, |ui| {
                ui.spacing = 0.;
                let effects = self.extra.mix_effects;
                let hlabel = if wide { 34. } else { 30. };
                let hdiv = if wide { 22. } else { 18. };
                let hpreset = if wide { 40. } else { 36. };
                let (hctl, gctl) = if wide { (50., 8.) } else { (44., 6.) };
                let control_rows = if !wide { if effects { 6 } else { 4 } } else { 2 };
                let ctrl_h = if wide { 2. * hctl + gctl } else { control_rows as f32 * (hctl + gctl) };
                let promo_h = if effects { 0. } else if wide { 90. } else { 130. };
                let extra_h = hlabel * 2. + hdiv + hpreset + ctrl_h + promo_h + if wide { 28. + 100. } else { 26. };
                let card_h = (body_h - extra_h).clamp(if wide { 230. } else { 140. }, if wide { 500. } else { 360. });
                if wide {
                    let a = row(ui, 92.);
                    if let Some(b) = visual {
                        self.mix_minimap(ui, a, &songs, &b);
                    }
                    ui.space(8.);
                }
                let warn = !self.can_beatmatch(&songs);
                let a = row(ui, hlabel);
                self.mix_track_row(ui, a, &songs[0], warn);
                ui.space(if wide { 6. } else { 4. });
                let wave_rect = row(ui, card_h);
                if let Some(b) = visual {
                    self.mix_waveform(ui, wave_rect, &mut e, &songs, &b, controls_enabled);
                } else {
                    text(ui, wave_rect, tr("These songs are too short to mix"), 14., Weight::Medium, MUTED);
                }
                if wide {
                    let (prev, next) = self.mix_neighbors(&e);
                    let cy = wave_rect.center().y;
                    let left = Rect::from_center_size(vec2(wave_rect.left() + 14., cy), vec2(26., 44.));
                    if prev.is_some() && mix_chevron(ui, "mix-prev", left, true) {
                        nav = prev;
                    }
                    let right = Rect::from_center_size(vec2(wave_rect.right() - 14., cy), vec2(26., 44.));
                    if next.is_some() && mix_chevron(ui, "mix-next", right, false) {
                        nav = next;
                    }
                }
                ui.space(if wide { 6. } else { 4. });
                let a = row(ui, hlabel);
                self.mix_track_row(ui, a, &songs[1], warn);
                ui.space(if wide { 4. } else { 2. });
                let a = row(ui, hdiv);
                let l = ui.ctx.measure(tr("Presets"), 11., Weight::Medium).x;
                ui.painter().fill(sub(a, 0., a.center().y, (a.width() - l - 20.) * 0.5, 1.), 0., Color::white(0.07));
                let cx = a.center().x;
                let ll = ui.layout_text(tr("Presets"), &TextStyle::new(11.).weight(Weight::Medium));
                ui.painter().text(vec2(cx - ll.size.x * 0.5, a.center().y - ll.size.y * 0.5), &ll, faint_color());
                ui.painter().fill(sub(a, cx + l * 0.5 + 10., a.center().y, (a.width() - l - 20.) * 0.5, 1.), 0., Color::white(0.07));
                let a = row(ui, hpreset);
                self.mix_presets(ui, a, &mut e, wide, visual);
                ui.space(if wide { 10. } else { 6. });
                if let Some(b) = blend {
                    self.mix_controls(ui, &mut e, &songs, &b, wide, controls_enabled, effects, hctl, gctl);
                } else {
                    self.mix_controls_disabled(ui, &mut e, &songs, wide, effects, hctl, gctl);
                }
                if !effects {
                    ui.space(if wide { 8. } else { 6. });
                    if self.mix_promo(ui, wide) {
                        self.extra.mix_effects = true;
                        self.save();
                    }
                }
                ui.space(4.);
            });
        });
        if let Some(next) = nav {
            self.set_editor_pair(ui.ctx, &mut e, next);
        }
        let missing_tempo = self.tempo(&songs[0].uri).is_none() || self.tempo(&songs[1].uri).is_none();
        let missing_grid = [&songs[0], &songs[1]].iter().any(|s| !self.mixer.grids.get(&s.uri).is_some_and(|g| g.is_some()));
        if (missing_tempo || missing_grid) && self.mixer.retry.is_none() {
            ui.ctx.request_repaint_after(Duration::from_millis(120));
        }
        if close && e.closing.is_none() {
            e.closing = Some(ui.ctx.time);
            ui.ctx.request_repaint();
        }
        self.mixer.editor = Some(e);
    }

    fn mix_controls_disabled(&mut self, ui: &mut Ui, e: &mut Editor, songs: &[Track; 2], wide: bool, effects: bool, h: f32, gap: f32) {
        let d = Transition::default();
        let blend = Blend {
            leave_ms: 0,
            enter_ms: 0,
            length_ms: 1000,
            speed: 1.,
            volume: d.volume,
            eq: d.eq,
            filter: d.filter,
            ..Default::default()
        };
        self.mix_controls(ui, e, songs, &blend, wide, false, effects, h, gap);
    }

    fn mix_neighbors(&self, e: &Editor) -> (Option<[Track; 2]>, Option<[Track; 2]>) {
        let Some(page) = self.pages.values().find(|p| matches!(&***p, Page::List(l) if l.uri == e.list)) else {
            return (None, None);
        };
        let Page::List(l) = &**page else { return (None, None) };
        let tracks = self.playlist_tracks_ordered(l);
        let Some(pos) = tracks.windows(2).position(|w| w[0].uri == e.songs[0].uri && w[1].uri == e.songs[1].uri) else {
            return (None, None);
        };
        let prev = pos.checked_sub(1).map(|i| [tracks[i].clone(), tracks[i + 1].clone()]);
        let next = (pos + 2 < tracks.len()).then(|| [tracks[pos + 1].clone(), tracks[pos + 2].clone()]);
        (prev, next)
    }

    fn set_editor_pair(&mut self, ctx: &mut Context, e: &mut Editor, songs: [Track; 2]) {
        let stored = self.extra.mixes.get(&e.list).and_then(|m| m.pairs.get(&mixer::pair(&songs[0].uri, &songs[1].uri))).copied();
        e.songs = songs;
        e.saved = stored;
        e.draft = stored;
        e.undo.clear();
        e.redo.clear();
        e.previewing = false;
        e.preview_until = None;
        e.preview_at = None;
        e.preview_dirty = false;
        if let Some(blend) = self.planned([&e.songs[0], &e.songs[1]], e.draft.as_ref()) {
            self.listen_pair(&e.list, &e.songs, &blend);
            e.previewing = true;
            e.preview_until = Some(ctx.time + 3. + blend.length_ms as f64 / 1000. + 1.5);
        }
    }

    fn mix_presets(&mut self, ui: &mut Ui, a: Rect, e: &mut Editor, wide: bool, blend: Option<Blend>) {
        let shown = mixer::transition_name(e.draft.as_ref());
        let custom = matches!(e.draft, Some(t) if t.preset.is_none());
        // (raw key, label, preset to apply; `None` on Auto clears the pair and Custom is a no-op)
        enum Pick { Custom, Auto, Preset(Preset) }
        let mut choices: Vec<(&'static str, Pick)> = Vec::new();
        if custom {
            choices.push(("Custom", Pick::Custom));
        }
        choices.push(("Auto", Pick::Auto));
        choices.extend(Preset::ALL.into_iter().map(|p| (p.label(), Pick::Preset(p))));
        let gap = 8.;
        let labels: Vec<&str> = choices.iter().map(|(raw, _)| tr(raw)).collect();
        let mut widths: Vec<f32> = labels
            .iter()
            .enumerate()
            .map(|(i, label)| ui.ctx.measure(label, 14., Weight::Medium).x + 28. + if choices[i].0 == "Auto" { 17. } else { 0. })
            .collect();
        if wide {
            let total: f32 = widths.iter().sum::<f32>() + gap * (widths.len() - 1) as f32;
            if total < a.width() {
                let extra = (a.width() - total) / widths.len() as f32;
                widths.iter_mut().for_each(|w| *w += extra);
            }
        }
        let mut x = a.left();
        let clip = ui.clip;
        ui.clip = clip.intersect(Rect { min: a.min, max: vec2(a.right() + 1., a.max.y) });
        for (i, (raw, pick)) in choices.iter().enumerate() {
            let w = widths[i];
            let b = rect(x, a.top(), w, a.height());
            if b.left() > a.right() + 20. {
                break;
            }
            let key = ("mix-preset", i as u64);
            let (r, h) = hit(ui, key, b, labels[i]);
            let d = press(ui, &r);
            let active = shown == *raw;
            let bg = if active { Color::WHITE } else { Color::hex(CARD_BG).lerp(Color::hex(HOVER_BG), h) };
            let b = b.shrink(d * 1.5);
            ui.painter().fill(b, 8., bg);
            let fg = if active { Color::hex(0x121212) } else { text_color().lerp(Color::WHITE, h * 0.3) };
            let tw = ui.ctx.measure(labels[i], 14., Weight::Medium).x;
            let mut tx = b.center().x - tw * 0.5;
            if *raw == "Auto" {
                ui.painter().icon(vec2(tx - 10., b.center().y), 14., Icon::Sparkles, fg);
                tx += 7.;
            }
            let l = ui.layout_text(labels[i], &TextStyle::new(14.).weight(Weight::Medium));
            ui.painter().text(vec2(tx, b.center().y - l.size.y * 0.5), &l, fg);
            if r.clicked() {
                let next = match pick {
                    Pick::Custom => None,
                    Pick::Auto => Some(None),
                    Pick::Preset(p) => {
                        let mut t = p.transition();
                        let base = e.draft.unwrap_or_else(|| blend.map(|b| self.automatic(&b)).unwrap_or_default());
                        t.bars = base.bars;
                        t.shift = base.shift;
                        t.beatmatch = base.beatmatch;
                        Some(Some(t))
                    }
                };
                if let Some(next) = next {
                    Desk::change_draft(e, next);
                    if matches!(next, Some(t) if t.preset == Some(Preset::NoTransition)) {
                        if e.previewing && self.audio.context_uri == e.list && self.audio.is_playing() {
                            self.toggle();
                        }
                        e.previewing = false;
                        e.preview_until = None;
                    }
                }
            }
            x += w + gap;
        }
        ui.clip = clip;
    }

    fn mix_controls(&mut self, ui: &mut Ui, e: &mut Editor, songs: &[Track; 2], blend: &Blend, wide: bool, enabled: bool, effects: bool, h: f32, gap: f32) {
        let auto = self.automatic(blend);
        let mut t = e.draft.unwrap_or(auto);
        let possible = self.can_beatmatch(songs);
        let mut changed = false;
        let volume_labels: Vec<&str> = ["Smooth crossfade", "Overlap", "Fade in fade out", "Cut in fade out", "Fade in cut out", "Center cut", "Crossfade", "Fade in fast out", "Slow in fast out", "Switcheroo"].iter().map(|s| tr(s)).collect();
        let eq_labels: Vec<&str> = ["Center bass swap", "End bass swap", "Start bass swap", "3-band fade", "Quick bass cut", "Long bass cut", "Start fade out", "Bass fade out", "None"].iter().map(|s| tr(s)).collect();
        let filter_labels: Vec<&str> = ["Low pass filter out", "Low pass filter in", "Low pass filter in low pass filter out", "Low pass filter in high pass filter out", "High pass filter out", "High pass filter in", "High pass filter in high pass filter out", "High pass filter in low pass filter out", "High-pass filter half out", "Noise out end", "None"].iter().map(|s| tr(s)).collect();
        let fx_labels: Vec<&str> = FxStyle::MENU.iter().map(|f| tr(f.label())).collect();
        let loop_labels: Vec<&str> = LoopStyle::MENU.iter().map(|l| tr(l.label())).collect();
        let vol_sel = VolumeBlend::ALL.iter().position(|v| *v == t.volume).unwrap_or(0);
        let eq_sel = EqBlend::MENU.iter().position(|v| *v == t.eq).unwrap_or(8);
        let filter_sel = FilterBlend::MENU.iter().position(|v| *v == t.filter).unwrap_or(10);
        let fx_sel = FxStyle::MENU.iter().position(|f| *f == t.effect).unwrap_or(11);
        let loop_sel = LoopStyle::MENU.iter().position(|l| *l == t.looping).unwrap_or(6);
        if wide {
            let r = row(ui, h);
            let cw = (r.width() - 2. * gap) / 3.;
            if let Some(i) = mix_control(ui, ("mix-control", 0), rect(r.left(), r.top(), cw, h), tr("Volume"), Color::hex(0x39b8e8), &volume_labels, vol_sel, enabled) {
                t.volume = VolumeBlend::ALL[i];
                t.preset = None;
                changed = true;
            }
            if let Some(i) = mix_control(ui, ("mix-control", 1), rect(r.left() + cw + gap, r.top(), cw, h), tr("EQ"), Color::hex(0xf8c828), &eq_labels, eq_sel, enabled) {
                t.eq = EqBlend::MENU[i];
                t.preset = None;
                changed = true;
            }
            if let Some(i) = mix_control(ui, ("mix-control", 2), rect(r.left() + 2. * (cw + gap), r.top(), cw, h), tr("Filter"), Color::hex(0xef97ff), &filter_labels, filter_sel, enabled) {
                t.filter = FilterBlend::MENU[i];
                t.preset = None;
                changed = true;
            }
            ui.space(gap);
            let r = row(ui, h);
            if effects {
                if let Some(i) = mix_control(ui, ("mix-control", 3), rect(r.left(), r.top(), cw, h), tr("Effects"), Color::hex(0xdadada), &fx_labels, fx_sel, enabled) {
                    t.effect = FxStyle::MENU[i];
                    t.preset = None;
                    changed = true;
                }
                if let Some(i) = mix_control(ui, ("mix-control", 4), rect(r.left() + cw + gap, r.top(), cw, h), tr("Looping"), Color::hex(0xffa500), &loop_labels, loop_sel, enabled) {
                    t.looping = LoopStyle::MENU[i];
                    t.preset = None;
                    changed = true;
                }
                let on = possible && !matches!(t.beatmatch, Beatmatch::Off);
                if mix_toggle_row(ui, ("mix-toggle", 0), rect(r.left() + 2. * (cw + gap), r.top(), cw, h), tr("Beatmatching"), on, enabled && possible, !possible) {
                    t.beatmatch = if on { Beatmatch::Off } else { Beatmatch::On };
                    t.preset = None;
                    changed = true;
                }
            } else {
                let on = possible && !matches!(t.beatmatch, Beatmatch::Off);
                if mix_toggle_row(ui, ("mix-toggle", 0), rect(r.left(), r.top(), cw, h), tr("Beatmatching"), on, enabled && possible, !possible) {
                    t.beatmatch = if on { Beatmatch::Off } else { Beatmatch::On };
                    t.preset = None;
                    changed = true;
                }
            }
        } else {
            let r = row(ui, h);
            if let Some(i) = mix_control(ui, ("mix-control", 0), rect(r.left(), r.top(), r.width(), h), tr("Volume"), Color::hex(0x39b8e8), &volume_labels, vol_sel, enabled) {
                t.volume = VolumeBlend::ALL[i];
                t.preset = None;
                changed = true;
            }
            ui.space(gap);
            let r = row(ui, h);
            if let Some(i) = mix_control(ui, ("mix-control", 1), rect(r.left(), r.top(), r.width(), h), tr("EQ"), Color::hex(0xf8c828), &eq_labels, eq_sel, enabled) {
                t.eq = EqBlend::MENU[i];
                t.preset = None;
                changed = true;
            }
            ui.space(gap);
            let r = row(ui, h);
            if let Some(i) = mix_control(ui, ("mix-control", 2), rect(r.left(), r.top(), r.width(), h), tr("Filter"), Color::hex(0xef97ff), &filter_labels, filter_sel, enabled) {
                t.filter = FilterBlend::MENU[i];
                t.preset = None;
                changed = true;
            }
            if effects {
                ui.space(gap);
                let r = row(ui, h);
                if let Some(i) = mix_control(ui, ("mix-control", 3), rect(r.left(), r.top(), r.width(), h), tr("Effects"), Color::hex(0xdadada), &fx_labels, fx_sel, enabled) {
                    t.effect = FxStyle::MENU[i];
                    t.preset = None;
                    changed = true;
                }
                ui.space(gap);
                let r = row(ui, h);
                if let Some(i) = mix_control(ui, ("mix-control", 4), rect(r.left(), r.top(), r.width(), h), tr("Looping"), Color::hex(0xffa500), &loop_labels, loop_sel, enabled) {
                    t.looping = LoopStyle::MENU[i];
                    t.preset = None;
                    changed = true;
                }
            }
            ui.space(gap);
            let r = row(ui, h);
            let on = possible && !matches!(t.beatmatch, Beatmatch::Off);
            if mix_toggle_row(ui, ("mix-toggle", 0), rect(r.left(), r.top(), r.width(), h), tr("Beatmatching"), on, enabled && possible, !possible) {
                t.beatmatch = if on { Beatmatch::Off } else { Beatmatch::On };
                t.preset = None;
                changed = true;
            }
        }
        if changed {
            Desk::change_draft(e, Some(t));
        }
    }

    fn mix_promo(&mut self, ui: &mut Ui, wide: bool) -> bool {
        let title = tr("New effects are here");
        let body = tr("Try new effects to take your transitions further. Things might change as we refine the experience and add functionality.");
        let inner_w = if wide { 760. } else { (ui.available_width() - 32.).clamp(140., 280.) };
        let title_l = ui.layout_text(title, &TextStyle::new(if wide { 16. } else { 14. }).weight(Weight::Bold));
        let body_style = if wide { TextStyle::new(13.5).wrap(inner_w) } else { TextStyle::new(12.).wrap(inner_w).align(TextAlign::Center) };
        let body_l = ui.layout_text(body, &body_style);
        let card_h = if wide { (body_l.size.y + 44.).max(80.) } else { 12. + title_l.size.y + 6. + body_l.size.y + 8. + 30. + 12. };
        let a = row(ui, card_h);
        ui.painter().fill(a, 12., Color::hex(0x202020));
        if wide {
            let left = a.shrink2(vec2(16., 12.));
            ui.painter().text(vec2(left.left(), left.top()), &title_l, WHITE);
            ui.painter().text(vec2(left.left(), left.top() + title_l.size.y + 4.), &body_l, muted_color());
            let br = Rect::from_center_size(vec2(a.right() - 16. - 48. * 0.5, a.center().y), vec2(96., 44.));
            green_button(ui, "mix-try-out", br, tr("Try out"), true)
        } else {
            let cx = a.center().x;
            let ty = a.top() + 12.;
            ui.painter().text(vec2(cx - title_l.size.x * 0.5, ty), &title_l, WHITE);
            let by = ty + title_l.size.y + 6.;
            ui.painter().text(vec2(cx - body_l.size.x * 0.5, by), &body_l, muted_color());
            let br = Rect::from_center_size(vec2(cx, by + body_l.size.y + 8. + 15.), vec2(80., 30.));
            green_button(ui, "mix-try-out", br, tr("Try out"), true)
        }
    }

    fn mix_waveform(&mut self, ui: &mut Ui, a: Rect, e: &mut Editor, songs: &[Track; 2], blend: &Blend, enabled: bool) {
        let pad = if a.width() >= 620. { 120. } else { 48. };
        let card = Rect { min: a.min + vec2(pad, 0.), max: a.max - vec2(pad, 0.) };
        let grids = [self.grid(&songs[0].uri), self.grid(&songs[1].uri)];
        if grids.iter().any(|g| g.is_none()) && self.mixer.retry.is_none() {
            ui.ctx.request_repaint_after(Duration::from_millis(120));
        }
        ui.painter().fill(card, 16., Color::hex(0x252525));
        let frame = Rect { min: a.min, max: a.max };
        let inner_top = frame.top() + 8.;
        let inner_bottom = frame.bottom() - 8.;
        let mid = frame.center().y;
        let lane_top = Rect { min: vec2(frame.left(), inner_top), max: vec2(frame.right(), mid - 2.) };
        let lane_bot = Rect { min: vec2(frame.left(), mid + 2.), max: vec2(frame.right(), inner_bottom) };
        let length = blend.length_ms.max(1) as f32;
        let px = card.width() / length;
        let x0 = card.left();
        let x1 = card.right();
        let speed = blend.speed.max(0.01);
        let time_a = |x: f32| blend.leave_ms as f32 + (x - x0) / px;
        let time_b = |x: f32| {
            if x <= x1 {
                blend.enter_ms as f32 + (x - x0) / px * speed
            } else {
                blend.enter_ms as f32 + length * speed + (x - x1) / px * speed
            }
        };
        {
            let mut p = ui.painter();
            let step = 2.4;
            let n = ((frame.width() / step).ceil() as usize).max(1);
            for i in 0..n {
                let x = frame.left() + i as f32 * step;
                for lane in 0..2 {
                    let Some(grid) = grids[lane].as_ref().filter(|g| !g.wave.is_empty()) else { continue };
                    let song = &songs[lane];
                    let time = if lane == 0 {
                        if x > x1 { continue; }
                        time_a(x)
                    } else {
                        if x < x0 { continue; }
                        time_b(x)
                    };
                    let frac = time / song.duration_ms.max(1) as f32;
                    if !(0. ..1.).contains(&frac) { continue; }
                    let bands = grid.wave[((frac * grid.wave.len() as f32) as usize).min(grid.wave.len() - 1)];
                    let [b0, b1, b2] = bands.map(|b| b as f32 / 255.);
                    let outer = b0.max(b1).max(b2);
                    if outer <= 0.01 { continue; }
                    let lane_rect = if lane == 0 { lane_top } else { lane_bot };
                    let cy = lane_rect.center().y;
                    let hh = lane_rect.height() * 0.43;
                    let ho = (outer * hh).max(1.2);
                    let hb = (b0 * hh * 0.9).min(ho);
                    let hc = (b1.max(b2 * 0.5) * hh * 0.38).min(ho);
                    p.fill(Rect::from_center_size(vec2(x, cy), vec2(step, ho * 2.)), 0., Color::hex(WAVE_ORANGE));
                    if hb > 0.7 {
                        p.fill(Rect::from_center_size(vec2(x, cy), vec2(step, hb * 2.)), 0., Color::hex(WAVE_BLUE));
                    }
                    if hc > 0.5 {
                        p.fill(Rect::from_center_size(vec2(x, cy), vec2(step, hc * 2.)), 0., Color::hex(WAVE_CREAM));
                    }
                }
            }
        }
        let curve_y = |lane: &Rect, v: f32| lane.bottom() - 16. - v.clamp(0., 1.) * (lane.height() - 32.);
        let steps = 96usize;
        fn volume_curve(which: usize, u: f32) -> Option<f32> {
            let _ = (which, u);
            None
        }
        let _ = volume_curve;
        for (which, color) in [(0usize, CURVE_CYAN), (1, CURVE_CYAN)] {
            let lane = if which == 0 { lane_top } else { lane_bot };
            let mut last: Option<Vec2> = None;
            for i in 0..=steps {
                let u = i as f32 / steps as f32;
                let v = volume_gain(which, blend.volume, u);
                let pt = vec2(x0 + u * (x1 - x0), curve_y(&lane, v));
                if let Some(prev) = last { ui.painter().line(prev, pt, 2.2, Color::hex(color)); }
                last = Some(pt);
            }
        }
        for (which, color, kind) in [(0usize, CURVE_YELLOW, 0u8), (1, CURVE_YELLOW, 0), (0, CURVE_PURPLE, 1), (1, CURVE_PURPLE, 1)] {
            let lane = if which == 0 { lane_top } else { lane_bot };
            let mut last: Option<Vec2> = None;
            for i in 0..=steps {
                let u = i as f32 / steps as f32;
                let v = if kind == 0 { eq_gain(which, blend.eq, u) } else { filter_curve(which, blend.filter, u) };
                let Some(v) = v else { last = None; continue };
                let pt = vec2(x0 + u * (x1 - x0), curve_y(&lane, v));
                if let Some(prev) = last { ui.painter().line(prev, pt, 2.2, Color::hex(color)); }
                last = Some(pt);
            }
        }
        let preview_active = e.previewing && self.audio.context_uri == e.list;
        let previewing = preview_active && self.audio.is_playing();
        if preview_active {
            let pos = self.audio.position_ms as f32;
            let progress = if self.audio.now_playing.as_ref().is_some_and(|t| t.uri == songs[0].uri) {
                ((pos - blend.leave_ms as f32) / length).clamp(0., 1.)
            } else {
                let mid = blend.enter_ms as f32 + length * speed * 0.5;
                (0.5 + (pos - mid) / (length * speed)).clamp(0., 1.)
            };
            let lx = x0 + progress * (x1 - x0);
            ui.painter().line(vec2(lx, card.top() + 2.), vec2(lx, card.bottom() - 2.), 2.2, Color::hex(GREEN));
        }
        let btn = Rect::from_center_size(vec2(card.center().x, card.center().y), vec2(48., 32.));
        let (r, hov) = hit(ui, "mix-preview", btn, tr(if previewing { "Pause transition preview" } else { "Play transition preview" }));
        let d = press(ui, &r);
        let bg = Color::hex(0x454545).lerp(Color::hex(0x616161), hov).lerp(Color::hex(0x383838), d * 0.5);
        ui.painter().fill(btn.shrink(d), 12., bg);
        ui.painter().stroke(btn.shrink(d), 12., 1., Color::hex(0x525151));
        if previewing {
            ui.painter().icon(btn.center(), 15., Icon::Pause, Color::WHITE);
        } else {
            ui.painter().icon(btn.center(), 15., Icon::Play, Color::WHITE);
        }
        if r.clicked() {
            if previewing {
                self.toggle();
                e.previewing = false;
                e.preview_until = None;
            } else if enabled {
                self.listen_pair(&e.list, songs, blend);
                e.previewing = true;
                e.preview_until = Some(ui.ctx.time + 3. + blend.length_ms as f64 / 1000. + 1.5);
            }
        }
        if enabled {
            for which in 0..2 {
                let lane = if which == 0 { lane_top } else { lane_bot };
                let id = ui.make_id(("mix-lane", which as u8));
                let r = ui.interact(id, lane, Sense::Drag);
                ui.ctx.focusable(id);
                if r.pressed {
                    ui.ctx.set_focus(Some(id));
                }
                if let Some(n) = ui.access(id, Role::Slider, lane) {
                    n.label(&songs[which].title);
                }
                if r.hovered || r.held {
                    ui.ctx.cursor = Cursor::ResizeHorizontal;
                }
                let tempo = self.tempo(&songs[which].uri).cloned();
                let bpm = tempo.map_or(120., |t| t.bpm.max(1.));
                let speed_which = if which == 1 { speed } else { 1. };
                let beat_px = (card.width() / length) * (60_000. / bpm) / speed_which;
                let pulled = id.with("pulled");
                let mut far: f32 = if r.held { ui.ctx.get(pulled) } else { 0. };
                far += if r.held { r.delta.x } else { 0. };
                let mut beats = (far / beat_px.max(1.)).trunc() as i16;
                ui.ctx.set(pulled, far - beats as f32 * beat_px);
                if r.focused {
                    beats += ui.ctx.input.take_key(Key::Left) as i16 - ui.ctx.input.take_key(Key::Right) as i16;
                }
                if beats != 0 {
                    let mut moved = e.draft.unwrap_or_else(|| self.automatic(blend));
                    moved.shift[which] += beats;
                    moved.preset = None;
                    if self.planned([&songs[0], &songs[1]], Some(&moved)).is_some_and(|p| (p.leave_ms, p.enter_ms) != (blend.leave_ms, blend.enter_ms)) {
                        Desk::change_draft(e, Some(moved));
                    }
                }
            }
        }
    }
}

fn mix_chevron(ui: &mut Ui, key: impl Hash, a: Rect, left: bool) -> bool {
    let (r, h) = hit(ui, key, a, tr(if left { "Previous transition" } else { "Next transition" }));
    ui.painter().fill(a, 6., Color::white(0.06 + 0.08 * h));
    let c = muted_color().lerp(text_color(), h);
    ui.painter().icon(a.center(), 18., if left { Icon::ChevronLeft } else { Icon::ChevronRight }, c);
    r.clicked()
}
