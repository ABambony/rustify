//! Mini-player: one existing player and one native window, with a reversible
//! always-on-top compact presentation. No network or authentication changes.
use super::*;
use rust_glass::winit::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    window::WindowLevel,
};

const MINI_W: f64 = 380.;
const MINI_H: f64 = 184.;
const MINI_MIN_W: f64 = 320.;
const MINI_MIN_H: f64 = 170.;
const NORMAL_MIN_W: f64 = 760.;
const NORMAL_MIN_H: f64 = 540.;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Placement {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

/// Clamp the complete client rectangle to a monitor. i64 avoids overflow
/// with negative monitor positions and large virtual desktop coordinates.
fn fit_placement(mut p: Placement, monitor: Placement, margin: u32) -> Placement {
    let mx = margin.min(monitor.width.saturating_sub(1) / 2);
    let my = margin.min(monitor.height.saturating_sub(1) / 2);
    p.width = p.width.min(monitor.width.saturating_sub(mx * 2)).max(1);
    p.height = p.height.min(monitor.height.saturating_sub(my * 2)).max(1);
    let left = i64::from(monitor.x) + i64::from(mx);
    let top = i64::from(monitor.y) + i64::from(my);
    let right = i64::from(monitor.x) + i64::from(monitor.width) - i64::from(mx) - i64::from(p.width);
    let bottom = i64::from(monitor.y) + i64::from(monitor.height) - i64::from(my) - i64::from(p.height);
    p.x = i64::from(p.x).clamp(left.min(right), right.max(left))
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    p.y = i64::from(p.y).clamp(top.min(bottom), bottom.max(top))
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    p
}

fn monitor_placement(m: &rust_glass::winit::monitor::MonitorHandle) -> Placement {
    let pos = m.position();
    let size = m.size();
    Placement { x: pos.x, y: pos.y, width: size.width, height: size.height }
}
fn capture(w: &Window) -> Placement {
    let size = w.inner_size();
    // Wayland does not expose outer position. Never force a position there.
    let pos = w.outer_position().ok().or_else(|| w.current_monitor().map(|m| m.position()))
        .unwrap_or_default();
    Placement { x: pos.x, y: pos.y, width: size.width, height: size.height }
}
fn fit_window_placement(w: &Window, mut p: Placement, monitor: Placement, margin: u32) -> Placement {
    let inner=w.inner_size();
    let outer=w.outer_size();
    let frame_w=outer.width.saturating_sub(inner.width);
    let frame_h=outer.height.saturating_sub(inner.height);
    p.width=p.width.saturating_add(frame_w);
    p.height=p.height.saturating_add(frame_h);
    p=fit_placement(p,monitor,margin);
    p.width=p.width.saturating_sub(frame_w).max(1);
    p.height=p.height.saturating_sub(frame_h).max(1);
    p
}
fn request(w: &Window, p: Placement) {
    let _ = w.request_inner_size(PhysicalSize::new(p.width, p.height));
    if w.outer_position().is_ok() {
        w.set_outer_position(PhysicalPosition::new(p.x, p.y));
    }
}

struct Saved {
    normal: Placement,
    maximize: bool,
    monitor: Option<Placement>,
}

/// Native geometry is kept only in memory; mini mode never alters preferences.
#[derive(Default)]
pub struct MiniWindow {
    saved: Option<Saved>,
    last_normal: Option<Placement>,
    last_normal_monitor: Option<Placement>,
}
impl MiniWindow {
    pub fn active(&self) -> bool { self.saved.is_some() }

    pub fn observe(&mut self, w: &Window) {
        if !self.active() && !w.is_maximized() && w.fullscreen().is_none() {
            let p = capture(w);
            let scale = w.scale_factor().max(0.25);
            // Avoid saving a transient compact geometry while exit is in flight.
            if f64::from(p.width) / scale >= NORMAL_MIN_W - 2.
                && f64::from(p.height) / scale >= NORMAL_MIN_H - 2. {
                self.last_normal = Some(p);
                self.last_normal_monitor = w.current_monitor().map(|m| monitor_placement(&m));
            }
        }
    }

    /// Explicit open/raise action. Never call focus_window or force focus.
    pub fn enter(&mut self, w: &Window) -> bool {
        if self.active() {
            w.set_visible(true);
            w.set_minimized(false);
            return true;
        }
        if w.fullscreen().is_some() { return false; }
        self.observe(w);
        let scale = w.scale_factor().max(0.25);
        let current = if w.is_minimized() == Some(true) {
            self.last_normal.unwrap_or_else(|| capture(w))
        } else { capture(w) };
        let monitor = w.current_monitor().or_else(|| w.primary_monitor())
            .map(|m| monitor_placement(&m));
        let maximize = w.is_maximized();
        let normal = if maximize {
            self.last_normal.unwrap_or(Placement {
                width: (1340. * scale).round() as u32,
                height: (844. * scale).round() as u32, ..current
            })
        } else {
            self.last_normal.unwrap_or(current)
        };
        let normal_monitor = if maximize { self.last_normal_monitor.or(monitor) } else { monitor };
        self.saved = Some(Saved { normal, maximize, monitor: normal_monitor });
        w.set_visible(true);
        w.set_minimized(false);
        w.set_maximized(false);
        let mut p = Placement {
            width: (MINI_W * scale).round() as u32,
            height: (MINI_H * scale).round() as u32, ..current
        };
        if let Some(m) = monitor {
            p = fit_window_placement(w, p, m, (16. * scale).round() as u32);
        }
        w.set_min_inner_size(Some(LogicalSize::new(
            MINI_MIN_W.min(f64::from(p.width) / scale),
            MINI_MIN_H.min(f64::from(p.height) / scale),
        )));
        w.set_window_level(WindowLevel::AlwaysOnTop);
        request(w, p);
        true
    }

    /// Restore original geometry (or clamp it to a remaining monitor if the
    /// original display vanished), old maximized state, and normal window level.
    pub fn exit(&mut self, w: &Window) {
        let Some(saved) = self.saved.take() else { return; };
        w.set_window_level(WindowLevel::Normal);
        let old_monitor = saved.monitor.and_then(|old| w.available_monitors()
            .map(|m| monitor_placement(&m))
            .find(|m| m.x == old.x && m.y == old.y));
        let monitor = old_monitor.or_else(|| w.current_monitor().map(|m| monitor_placement(&m)));
        let mut p = saved.normal;
        if let Some(m) = monitor { p = fit_window_placement(w, p, m, 0); }
        let scale = w.scale_factor().max(0.25);
        // Normal minima on supported screens. If a monitor is physically too
        // small avoid forcing larger than the fitted restore bounds.
        w.set_min_inner_size(Some(LogicalSize::new(
            NORMAL_MIN_W.min(f64::from(p.width) / scale),
            NORMAL_MIN_H.min(f64::from(p.height) / scale),
        )));
        request(w, p);
        w.set_maximized(saved.maximize);
        self.last_normal = Some(p);
        self.last_normal_monitor = monitor;
    }
}

#[derive(Clone)]
pub struct Snapshot {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub loading: bool,
    pub has_track: bool,
    pub can_previous: bool,
    pub can_next: bool,
    pub volume: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MiniAction { Restore, Toggle, Previous, Next, Mute, Volume(f32) }

#[derive(Clone, Copy)]
struct Layout {
    titlebar: Rect, restore: Rect, artwork: Rect, title: Rect, artist: Rect,
    status: Rect, prev: Rect, play: Rect, next: Rect, mute: Rect, slider: Rect,
}
fn layout(a: Rect) -> Layout {
    let w = a.width();
    let h = a.height();
    let control_y = (h - 48.).max(100.);
    let art_size = (control_y - 44.).clamp(42., 72.);
    let meta_x = 24. + art_size;
    Layout {
        titlebar: sub(a, 12., 7., (w - 62.).max(0.), 27.),
        restore: sub(a, (w - 42.).max(8.), 7., 32., 28.),
        artwork: sub(a, 12., 38., art_size, art_size),
        title: sub(a, meta_x, 38., (w - meta_x - 12.).max(0.), 25.),
        artist: sub(a, meta_x, 63., (w - meta_x - 12.).max(0.), 21.),
        status: sub(a, meta_x, 84., (w - meta_x - 12.).max(0.), 19.),
        prev: sub(a, 10., control_y, 34., 36.),
        play: sub(a, 46., control_y, 40., 36.),
        next: sub(a, 88., control_y, 34., 36.),
        mute: sub(a, 130., control_y, 34., 36.),
        slider: sub(a, 166., control_y + 1., (w - 178.).max(1.), 34.),
    }
}

type ArtPixels = (u32, u32, Vec<u8>);

/// A bounded CPU worker, one at a time even if tracks change rapidly. The
/// image texture is created only on the UI thread and released on track change.
#[derive(Default)]
pub struct MiniArtwork {
    uri: Option<String>,
    path: Option<PathBuf>,
    ready: bool,
    image: Option<ImageId>,
    worker: Option<(PathBuf, mpsc::Receiver<Option<ArtPixels>>)>,
}
fn decode_local_cover(path: &std::path::Path) -> Option<ArtPixels> {
    let bytes = local_files::embedded_cover(path)?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?.thumbnail(256,256).into_rgba8();
    let (w,h) = image.dimensions();
    let mut square=image::RgbaImage::from_pixel(256,256,image::Rgba([26,27,50,255]));
    image::imageops::overlay(&mut square,&image,i64::from((256-w)/2),i64::from((256-h)/2));
    Some((256,256,square.into_raw()))
}
impl MiniArtwork {
    pub fn clear(&mut self, ctx: &mut Context) {
        if let Some(id) = self.image.take() { ctx.remove_image(id); }
        self.path = None;
        self.uri = None;
        self.ready = false;
        // Keep one outstanding worker until it finishes; its stale result
        // will be discarded. Do not launch parallel decodes on rapid switching.
    }
    pub fn draw_uri(&mut self, ui: &mut Ui, a: Rect, uri: Option<&str>) {
        if self.uri.as_deref()!=uri {
            self.uri=uri.map(str::to_owned);
            let path=uri.filter(|u| local_files::is_local_uri(u)).and_then(local_files::path_for_uri);
            self.update_path(ui.ctx,path);
        }
        self.paint(ui,a);
    }
    pub fn draw_path(&mut self, ui: &mut Ui, a: Rect, path: Option<PathBuf>) {
        self.update_path(ui.ctx,path);
        self.paint(ui,a);
    }
    fn update_path(&mut self, ctx: &mut Context, path: Option<PathBuf>) {
        if self.path!=path {
            if let Some(id)=self.image.take() { ctx.remove_image(id); }
            self.path=path;
            self.ready=false;
        }
    }
    fn paint(&mut self, ui: &mut Ui, a: Rect) {
        let result = self.worker.as_ref().and_then(|(_,rx)| match rx.try_recv() {
            Ok(pixels)=>Some(pixels),
            Err(mpsc::TryRecvError::Disconnected)=>Some(None),
            Err(mpsc::TryRecvError::Empty)=>None,
        });
        if let Some(pixels)=result {
            let (path,_) = self.worker.take().unwrap();
            if self.path.as_ref()==Some(&path) {
                self.ready=true;
                if let Some((w,h,rgba))=pixels { self.image=Some(ui.ctx.add_image(w,h,rgba)); }
            }
        }
        if self.worker.is_none() && !self.ready {
            if let Some(path)=self.path.clone() {
                let (tx,rx)=mpsc::channel();
                let work_path=path.clone();
                std::thread::spawn(move || { let _=tx.send(decode_local_cover(&work_path)); });
                self.worker=Some((path,rx));
            }
        }
        if self.worker.is_some() { ui.ctx.request_repaint_after(Duration::from_millis(80)); }
        if let Some(image)=self.image {
            ui.painter().image(a,15.,image,rect(0.,0.,1.,1.),WHITE);
        } else { default_art(ui,a); }
    }
}

pub fn default_art(ui: &mut Ui, a: Rect) {
    let mut p = ui.painter();
    p.gradient(a, 15., Color::hex(0x3a3760), Color::hex(0x1a1b32), vec2(1., 0.5));
    p.icon(a.center(), (a.width() * 0.42).max(16.), Icon::Music, WHITE);
}

/// Shared local/authenticated adapter UI. The caller owns playback; this
/// function reports only explicit actions and never starts a provider.
pub fn draw(
    ctx: &mut Context, glow: ImageId, snapshot: &Snapshot,
    artwork: impl FnOnce(&mut Ui, Rect),
) -> Option<MiniAction> {
    if ctx.input.take_key(Key::Escape) { return Some(MiniAction::Restore); }
    let a = ctx.screen;
    let l = layout(a);
    background(ctx, glow, 0x48598f);
    let mut action = None;
    Panel::new("mini-player", a).padding(0.).corner(0.).show(ctx, |ui| {
        text(ui, l.titlebar, tr("Mini player"), 13., Weight::Semibold, MUTED);
        if icon(ui, "mini-restore", l.restore, Icon::ArrowsOut, tr("Restore window"), false) {
            action = Some(MiniAction::Restore);
        }
        artwork(ui, l.artwork);
        text(ui, l.title, &snapshot.title, 17., Weight::Bold, WHITE);
        text(ui, l.artist, &snapshot.artist, 13., Weight::Regular, MUTED);
        let status = if snapshot.loading { tr("Loading track…") }
            else if !snapshot.has_track { tr("Nothing playing") }
            else if snapshot.playing { tr("Playing") } else { tr("Paused") };
        text(ui, l.status, status, 12., Weight::Medium, ACCENT);
        use rust_glass::accessibility::Role;
        for (key, r, label) in [
            ("mini-title-label",l.title,snapshot.title.as_str()),
            ("mini-artist-label",l.artist,snapshot.artist.as_str()),
            ("mini-status-label",l.status,status),
        ] {
            let id=ui.make_id(key);
            if let Some(node)=ui.access(id,Role::Label,r) { node.label(label); }
        }
        for (r, icon_value, label, enabled, command) in [
            (l.prev, Icon::Backward, tr("Previous"), snapshot.can_previous, MiniAction::Previous),
            (l.play, if snapshot.playing { Icon::Pause } else { Icon::Play },
                if snapshot.playing { tr("Pause") } else { tr("Play") },
                snapshot.has_track, MiniAction::Toggle),
            (l.next, Icon::Forward, tr("Next"), snapshot.can_next, MiniAction::Next),
        ] {
            if ui.add_enabled(enabled, |ui| icon(ui, label, r, icon_value, label, false)) {
                action = Some(command);
            }
        }
        let muted = snapshot.volume <= 0.;
        if icon(ui, "mini-mute", l.mute, if muted { Icon::VolumeX } else { Icon::Volume },
                if muted { tr("Unmute  ·  M") } else { tr("Mute  ·  M") }, muted) {
            action = Some(MiniAction::Mute);
        }
        let mut volume = snapshot.volume.clamp(0., 1.);
        ui.in_rect("mini-volume", l.slider, |ui| {
            let from = ui.ctx.access_nodes().len();
            let changed = ui.add(Slider::new(&mut volume, 0.0..=1.0)
                .scale(0.59).width(l.slider.width())
                .tint(WHITE).track_color(Color::white(0.18))).changed();
            ui.ctx.access_label_since(from, tr("Volume"));
            if changed { action = Some(MiniAction::Volume(volume)); }
        });
        let wheel = ui.scroll_wheel(ui.make_id("mini-speaker-wheel"), l.mute, false, true);
        if wheel.y != 0. {
            action = Some(MiniAction::Volume((volume + wheel.y / 56. * 0.05).clamp(0., 1.)));
        }
    });
    // Widgets consume their own keys first, so Space on a focused button
    // cannot also toggle playback.
    if action.is_none() {
        if ctx.input.take_key(Key::Space) && snapshot.has_track {
            action = Some(MiniAction::Toggle);
        } else {
            let count=ctx.input.keys.len();
            ctx.input.keys.retain(|(key,m)| !(*key==Key::Char('m') && !m.command && !m.ctrl && !m.alt && !m.shift));
            if ctx.input.keys.len()!=count { action=Some(MiniAction::Mute); }
        }
    }
    action
}

impl Desk {
    pub fn can_mini_player(&self) -> bool {
        if self.v.fullscreen || self.remote_target().is_some() { return false; }
        if let Some(t) = &self.audio.now_playing {
            self.audio.context_uri == LOCAL && local_files::is_playable_local(&t.uri)
        } else {
            self.route == Route::Files
        }
    }

    pub fn mini_ui(&mut self, ctx: &mut Context, glow: ImageId) -> Option<MiniAction> {
        let song = self.audio.now_playing.clone();
        let has_track = song.as_ref().is_some_and(|t| local_files::is_playable_local(&t.uri));
        let snap = Snapshot {
            title: song.as_ref().map(|t| t.title.clone()).unwrap_or_else(|| tr("Nothing playing").into()),
            artist: song.as_ref().map(|t| t.artist_names.clone()).unwrap_or_default(),
            playing: self.audio.is_playing(), loading: self.audio.audio_loading,
            has_track, can_previous: has_track,
            can_next: has_track && self.audio.upcoming.first()
                .is_some_and(|item| local_files::is_playable_local(&item.track.uri)),
            volume: self.audio.volume,
        };
        draw(ctx, glow, &snap, |ui, a| {
            self.v.mini_artwork.draw_uri(ui,a,song.as_ref().map(|t|t.uri.as_str()));
        })
    }

    pub fn mini_action(&mut self, action: MiniAction) {
        if !self.can_mini_player() { return; }
        let has_track = self.audio.now_playing.as_ref().is_some_and(|t| local_files::is_playable_local(&t.uri));
        match action {
            MiniAction::Restore => {},
            MiniAction::Toggle if has_track => self.player.toggle_pause(),
            MiniAction::Previous if has_track => self.player.previous(),
            MiniAction::Next if has_track && self.audio.upcoming.first()
                .is_some_and(|item| local_files::is_playable_local(&item.track.uri)) => self.player.next(),
            MiniAction::Mute => self.mute(),
            MiniAction::Volume(v) => self.player.set_volume(v.clamp(0., 1.)),
            _ => {},
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mini_layout_keeps_transport_volume_and_restore_in_bounds() {
        for (w,h) in [(320.,170.),(380.,184.),(510.,240.),(760.,540.)] {
            let screen=rect(0.,0.,w,h);
            let l=layout(screen);
            let controls=[l.restore,l.prev,l.play,l.next,l.mute,l.slider];
            for r in controls {
                assert!(r.is_positive() && r.left()>=0. && r.top()>=0.
                    && r.right()<=w && r.bottom()<=h);
            }
            for i in 0..controls.len() { for j in i+1..controls.len() {
                assert!(!controls[i].intersects(&controls[j]));
            }}
            assert!(l.slider.width()>=100.);
            assert!(!l.artwork.intersects(&l.title));
            assert!(!l.status.intersects(&l.play));
        }
    }
    #[test]
    fn oversized_and_negative_monitor_placement_clamps_without_overflow() {
        let monitor=Placement{x:-1920,y:-120,width:1920,height:1080};
        let p=fit_placement(Placement{x:1000,y:-400,width:2000,height:1500},monitor,16);
        assert_eq!(p,Placement{x:-1904,y:-104,width:1888,height:1048});
        let unchanged=Placement{x:-1000,y:100,width:760,height:540};
        assert_eq!(fit_placement(unchanged,monitor,0),unchanged);
        let other=Placement{x:0,y:0,width:1280,height:720};
        assert_eq!(fit_placement(unchanged,other,0).x,0);
    }
    #[test]
    fn mini_decodes_embedded_png_and_letterboxes_without_network() {
        use image::ImageFormat;
        let mut png=std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(8,4,image::Rgba([200,30,10,255])))
            .write_to(&mut png,ImageFormat::Png).unwrap();
        let bytes=png.into_inner();
        let payload=[b"\0image/png\0\x03\0".as_slice(),&bytes].concat();
        let mut tag=b"APIC".to_vec();
        tag.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        tag.extend_from_slice(&[0,0]);
        tag.extend_from_slice(&payload);
        let n=tag.len() as u32;
        let size=[(n>>21) as u8&127,(n>>14) as u8&127,(n>>7) as u8&127,n as u8&127];
        let mut wav=b"RIFF".to_vec();
        wav.extend(32036u32.to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(8000u32.to_le_bytes());
        wav.extend(16000u32.to_le_bytes());
        wav.extend(2u16.to_le_bytes()); wav.extend(16u16.to_le_bytes());
        wav.extend(b"data"); wav.extend(32000u32.to_le_bytes()); wav.extend(vec![0u8;32000]);
        let fixture=[b"ID3\x03\0\0".as_slice(),&size,&tag,&wav].concat();
        let path=std::env::temp_dir().join(format!("rustify-mini-png-{}-{}.wav",std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::write(&path,&fixture).unwrap();
        let result=decode_local_cover(&path);
        let _=std::fs::remove_file(&path);
        let (w,h,pixels)=result.expect("embedded cover");
        assert_eq!((w,h),(256,256));
        assert_eq!(&pixels[..4],&[26,27,50,255]);
        let p=(128*256+128)*4;
        assert_eq!(&pixels[p..p+4],&[200,30,10,255]);
    }

    /// Zero credentials and zero Desk construction. Actual Rust Glass GPU
    /// renderer, pointer input and accessibility nodes.
    #[test]
    #[ignore = "requires Headless GPU in a disposable offline environment"]
    fn mini_headless_pointer_controls() {
        use rust_glass::{headless::Headless, input::Event as E, accessibility::Role};
        struct Demo { snapshot: Snapshot, glow: ImageId, actions: Vec<MiniAction> }
        impl App for Demo {
            fn update(&mut self,ctx:&mut Context,_:&FrameInfo) {
                if let Some(a)=draw(ctx,self.glow,&self.snapshot,default_art) {
                    self.actions.push(a);
                    match a {
                        MiniAction::Toggle=>self.snapshot.playing=!self.snapshot.playing,
                        MiniAction::Volume(v)=>self.snapshot.volume=v,
                        MiniAction::Mute=>self.snapshot.volume=0.,
                        _=>{},
                    }
                }
            }
        }
        i18n::set(i18n::Language::English);
        for (w,h,dpi) in [(320,170,1.),(760,368,2.)] {
            let mut host=Headless::new(w,h,dpi).unwrap();
            host.ctx.set_accessibility(true);
            let glow=super::glow(&mut host.ctx);
            let mut app=Demo { glow, actions:Vec::new(),snapshot:Snapshot{
                title:"Synthetic local song with long Unicode title ŽÅ".into(), artist:"Local fixture".into(),
                playing:true,loading:false,has_track:true,can_previous:true,can_next:true,volume:0.6,
            }};
            host.step(&mut app,0.05,&[E::Focus(true)]);
            for _ in 0..4 { host.step(&mut app,0.05,&[]) }
            let click=|h:&mut Headless,a:&mut Demo,label:&str| {
                let node=h.ctx.access_nodes().iter().find(|n| n.label==label && n.role==Role::Button)
                    .unwrap_or_else(||panic!("missing {label}"));
                assert!(!node.disabled);
                let p=node.rect.center();
                h.step(a,0.05,&[E::PointerMoved(p)]);
                h.step(a,0.05,&[E::PointerDown]);
                h.step(a,0.05,&[E::PointerUp]);
                h.step(a,0.05,&[]);
            };
            click(&mut host,&mut app,"Pause"); assert!(!app.snapshot.playing);
            click(&mut host,&mut app,"Play"); assert!(app.snapshot.playing);
            click(&mut host,&mut app,"Previous"); assert_eq!(app.actions.last(),Some(&MiniAction::Previous));
            click(&mut host,&mut app,"Next"); assert_eq!(app.actions.last(),Some(&MiniAction::Next));
            let slider=host.ctx.access_nodes().iter().find(|n| n.label=="Volume"&&n.role==Role::Slider).unwrap().rect;
            let p1=vec2(slider.left()+slider.width()*0.6,slider.center().y);
            let p2=vec2(slider.left()+slider.width()*0.25,slider.center().y);
            host.step(&mut app,0.05,&[E::PointerMoved(p1)]);
            host.step(&mut app,0.05,&[E::PointerDown]);
            host.step(&mut app,0.05,&[E::PointerMoved(p2)]);
            host.step(&mut app,0.05,&[E::PointerUp]);
            assert!(app.snapshot.volume<0.4,"volume {}",app.snapshot.volume);
            click(&mut host,&mut app,"Mute  ·  M"); assert_eq!(app.snapshot.volume,0.);
            if let Some(dir)=std::env::var_os("RUSTIFY_MINI_SHOTS") {
                image::RgbaImage::from_raw(w,h,host.pixels()).unwrap()
                    .save(PathBuf::from(dir).join(format!("mini-{w}x{h}@{dpi}.png"))).unwrap();
            }
            click(&mut host,&mut app,"Restore window"); assert_eq!(app.actions.last(),Some(&MiniAction::Restore));
            host.step(&mut app,0.05,&[E::Key(Key::Escape)]);
            assert_eq!(app.actions.last(),Some(&MiniAction::Restore));
        }
    }

    /// Native X11/WM smoke (not the renderer test). Run only on a disposable
    /// Xvfb + EWMH window manager display, never on the user's desktop.
    #[cfg(target_os="linux")]
    #[test]
    #[ignore = "requires isolated X11 display and EWMH window manager"]
    fn mini_native_x11_restore_and_level() {
        use rust_glass::winit::{
            application::ApplicationHandler, event::WindowEvent,
            event_loop::{ActiveEventLoop, ControlFlow, EventLoop}, window::WindowId,
            platform::x11::EventLoopBuilderExtX11,
            raw_window_handle::{HasWindowHandle, RawWindowHandle},
        };
        assert_eq!(std::env::var("RUSTIFY_MINI_NATIVE_ISOLATED").as_deref(),Ok("1"));
        let above = |w:&Window| -> bool {
            let raw=w.window_handle().unwrap().as_raw();
            let id=match raw {
                RawWindowHandle::Xlib(h)=>h.window as u64,
                RawWindowHandle::Xcb(h)=>h.window.get() as u64,
                _=>panic!("not native X11")
            };
            let out=std::process::Command::new("xprop")
                .args(["-id",&format!("0x{id:x}"),"_NET_WM_STATE"])
                .output().unwrap();
            assert!(out.status.success(),"xprop failed");
            let props=String::from_utf8_lossy(&out.stdout);
            eprintln!("Native X11 properties: {props}");
            props.contains("_NET_WM_STATE_ABOVE")
        };
        struct Native<F> { window:Option<Window>, mini:MiniWindow, state:u8,
            since:Instant, original:Option<Placement>, above:F }
        impl<F:Fn(&Window)->bool> ApplicationHandler for Native<F> {
            fn resumed(&mut self,el:&ActiveEventLoop) {
                let attrs=Window::default_attributes().with_title("Rustify mini native QA")
                    .with_inner_size(LogicalSize::new(900.,600.))
                    .with_min_inner_size(LogicalSize::new(760.,540.))
                    .with_visible(true);
                let w=el.create_window(attrs).unwrap();
                w.set_outer_position(PhysicalPosition::new(120,90));
                self.window=Some(w);
                self.since=Instant::now();
            }
            fn window_event(&mut self,_:&ActiveEventLoop,_:WindowId,_:WindowEvent) {}
            fn about_to_wait(&mut self,el:&ActiveEventLoop) {
                let Some(w)=self.window.as_ref() else {return;};
                el.set_control_flow(ControlFlow::WaitUntil(Instant::now()+Duration::from_millis(80)));
                if self.since.elapsed()<Duration::from_millis(900) {return;}
                match self.state {
                    0=>{
                        let old=capture(w);
                        eprintln!("Native original: {old:?}");
                        self.original=Some(old);
                        self.mini.observe(w);
                        assert!(self.mini.enter(w));
                        self.state=1;self.since=Instant::now();
                    }
                    1=>{
                        let p=capture(w);
                        let scale=w.scale_factor();
                        eprintln!("Native mini: {p:?}; dpi {scale}");
                        assert!(self.mini.active());
                        assert!((f64::from(p.width)/scale-MINI_W).abs()<=4.);
                        assert!((f64::from(p.height)/scale-MINI_H).abs()<=4.);
                        assert!((self.above)(w),"window manager did not report always-on-top");
                        assert!(!w.is_maximized());
                        self.mini.exit(w);
                        self.state=2;self.since=Instant::now();
                    }
                    _=>{
                        let p=capture(w);
                        let old=self.original.unwrap();
                        eprintln!("Native restored: {p:?}");
                        assert!(!self.mini.active());
                        assert!(!(self.above)(w),"always-on-top still set after exit");
                        assert_eq!((p.width,p.height),(old.width,old.height));
                        assert!((p.x-old.x).abs()<=8 && (p.y-old.y).abs()<=8,"position {p:?} != {old:?}");
                        el.exit();
                    }
                }
            }
        }
        let mut builder=EventLoop::builder();
        builder.with_x11().with_any_thread(true);
        let el=builder.build().unwrap();
        let mut app=Native{window:None,mini:MiniWindow::default(),state:0,
            since:Instant::now(),original:None,above};
        el.run_app(&mut app).unwrap();
        assert_eq!(app.state,2);
    }

}
