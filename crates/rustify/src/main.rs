#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod appearance;
mod artist_modal;
mod chrome;
mod connect;
mod credits;
mod css;
mod dj;
mod equalizer;
mod hotkeys;
mod i18n;
mod instance;
mod media;
mod mini;
mod mixed_queue;
mod model;
mod stage;
mod verse;
use rust_glass::winit::window::{Fullscreen, Window};
#[cfg(any(not(windows), test))]
mod canvas_codec;
mod changes;
mod library;
mod local_mode;
mod menus;
mod native;
mod pages;
mod playback;
mod session;
#[cfg(windows)]
mod setup;
mod shell;
#[cfg(test)]
mod smoke;
mod tray;
mod ui_kit;
mod updater;
mod worker;

use i18n::{tf, tr};
use model::*;
use rust_glass::{input::Key, prelude::*};
use rustify_core::{
    actions, canvas,
    catalog::*,
    discord, local_files, login, lyrics,
    podcast::{self, ShowPage},
    user_data::{self, Preferences},
    ApiClient, AudioCache, AuthSession, Pathfinder, SpClient, SpotifyError,
};
use rustify_player::{Player, PlayerCommand, PlayerState, RepeatMode, EQ_BANDS, EQ_MAX_DB};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
use ui_kit::*;
use worker::{Event, Jobs};

enum Auth {
    Checking,
    Start(&'static str),
    Waiting {
        code: String,
        url: String,
        base: String,
        end: Instant,
    },
    Ready(AuthSession),
    Approved(login::StoredSession),
}
struct Rustify {
    window: Option<Arc<Window>>,
    mini: mini::MiniWindow,
    auth: Auth,
    rx: mpsc::Receiver<Auth>,
    task: Option<tokio::task::JoinHandle<()>>,
    desk: Option<Desk>,
    local: Option<local_mode::LocalDesk>,
    glow: Option<ImageId>,
    login_since: Option<f64>,
    css: css::CssWatcher,
    global_hotkeys: hotkeys::Controller,
}
fn signed_out() -> PathBuf {
    user_data::data_dir().join("signed-out")
}
impl Rustify {
    fn enter_local_mode(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.rx = mpsc::channel().1;
        self.auth = Auth::Start(tr("Sign in when you’re ready."));
        self.local = Some(local_mode::LocalDesk::open());
    }


    /// Explicit local mini-player open; safe for a configurable hotkey.
    pub fn open_mini_player(&mut self) -> bool {
        let Some(w) = self.window.as_deref() else { return false; };
        if self.mini.active() { return self.mini.enter(w); }
        if self.local.is_none() && !self.desk.as_ref().is_some_and(Desk::can_mini_player) { return false; }
        self.mini.enter(w)
    }
    fn sync_tray_visibility(&self) {
        if let Some(w) = &self.window {
            let shown = w.is_visible() != Some(false) && w.is_minimized() != Some(true);
            tray::set_visible(shown);
        }
    }
    fn pump_tray(&mut self) {
        let mut show = false;
        let mut hide = false;
        let mut quit = false;
        while let Some(command) = tray::next() {
            match command {
                tray::Command::Show => show = true,
                tray::Command::Hide => hide = true,
                tray::Command::Quit => quit = true,
                tray::Command::Toggle => {
                    if let Some(local) = self.local.as_mut() {
                        local.toggle()
                    } else if let Some(d) = self.desk.as_mut() {
                        d.toggle()
                    }
                }
                tray::Command::Next => {
                    if let Some(local) = self.local.as_mut() {
                        local.skip(1)
                    } else if let Some(d) = self.desk.as_mut() {
                        d.skip(1)
                    }
                }
                tray::Command::Previous => {
                    if let Some(local) = self.local.as_mut() {
                        local.skip(-1)
                    } else if let Some(d) = self.desk.as_mut() {
                        d.skip(-1)
                    }
                }
            }
        }
        if quit {
            self.shutdown();
            std::process::exit(0);
        }
        if show {
            if let Some(w) = &self.window {
                w.set_visible(true);
                w.set_minimized(false);
                w.focus_window();
                w.request_redraw();
            }
            tray::set_visible(true);
            if let Some(d) = self.desk.as_mut() {
                d.v.transition = Transition::Reveal;
                d.v.transition_at = -1.;
                d.v.entered = -1.;
                d.v.prev_route = None;
                d.v.prev_page = None;
                d.v.loading_done = None;
                d.v.loading_since = None;
            } else {
                self.login_since = None;
            }
        } else if hide {
            if let Some(w) = &self.window {
                w.set_visible(false);
            }
            tray::set_visible(false);
        }
    }
    fn pump_hotkeys(&mut self) {
        use hotkeys::Action;
        let mut volume_steps = 0i32;
        for action in self.global_hotkeys.poll(self.local.is_some() || self.desk.is_some()) {
            match action {
                Action::RestoreMiniPlayer => { let _ = self.open_mini_player(); }
                Action::VolumeUp => volume_steps += 1,
                Action::VolumeDown => volume_steps -= 1,
                action => {
                    if let Some(local) = self.local.as_mut() {
                        match action {
                            Action::PlayPause => local.toggle(),
                            Action::Next => local.skip(1),
                            Action::Previous => local.skip(-1),
                            _ => (),
                        }
                    } else if let Some(d) = self.desk.as_mut() {
                        match action {
                            Action::PlayPause => d.toggle(),
                            Action::Next => d.skip(1),
                            Action::Previous => d.skip(-1),
                            _ => (),
                        }
                    }
                }
            }
        }
        let delta = volume_steps as f32 * 0.05;
        if volume_steps != 0 {
            if let Some(local) = self.local.as_mut() {
                local.set_volume(local.volume() + delta);
            } else if let Some(d) = self.desk.as_mut() {
                d.set_volume_active((d.audio.volume + delta).clamp(0., 1.));
            }
        }
    }

    fn shutdown(&mut self) {
        appearance::flush();
        self.global_hotkeys.stop();
        if let Some(local) = self.local.as_mut() {
            local.save();
        }
        if let Some(d) = self.desk.as_mut() {
            d.save();
            d.connect.close();
            d.player.stop();
            if let Some(r) = &d.presence {
                r.clear()
            }
        }
        tray::shutdown();
    }
    fn connect(&mut self, device: bool) {
        if let Some(t) = self.task.take() {
            t.abort()
        }
        let (tx, rx) = mpsc::channel();
        self.rx = rx;
        self.auth = Auth::Checking;
        self.task = Some(tokio::spawn(async move {
            let event = if !device {
                match AuthSession::from_default().await {
                    Ok(s) => Auth::Ready(s),
                    Err(_) => Auth::Start(tr("Connect your Spotify account to get started.")),
                }
            } else {
                Self::pair(&tx).await
            };
            let _ = tx.send(event);
        }));
    }
    async fn pair(tx: &mpsc::Sender<Auth>) -> Auth {
        let Ok(d) = login::start_device_login(login::DEFAULT_SCOPES).await else {
            return Auth::Start(tr("Couldn’t request a code. Try again."));
        };
        let end = Instant::now() + Duration::from_secs(d.expires_in.min(3600));
        let _ = tx.send(Auth::Waiting {
            code: d.user_code,
            url: if d.verification_uri_complete.is_empty() {
                d.verification_uri.clone()
            } else {
                d.verification_uri_complete
            },
            base: d.verification_uri,
            end,
        });
        loop {
            tokio::time::sleep(Duration::from_secs(d.interval.clamp(1, 60))).await;
            if Instant::now() >= end {
                break;
            }
            match login::poll_device_token(&d.device_code).await {
                Ok(login::DevicePoll::Pending) => (),
                Ok(login::DevicePoll::Denied) => {
                    return Auth::Start(tr("Request declined. You can try again."))
                }
                Ok(login::DevicePoll::Expired) => break,
                Ok(login::DevicePoll::Approved(mut session)) => {
                    session.username = login::fetch_current_username(&session.access_token).await;
                    return Auth::Approved(session);
                }
                Err(_) => {
                    return Auth::Start(tr("Couldn’t verify this code. Check your connection."))
                }
            }
        }
        Auth::Start(tr("Your code expired. Request a new one."))
    }
    fn login_screen(&mut self, ctx: &mut Context) {
        use updater::{update_primary, update_secondary};
        let t = if ctx.theme.reduce_motion {
            1.
        } else {
            stage::phase(ctx.time, *self.login_since.get_or_insert(ctx.time), 0.36)
        };
        if t < 1. {
            ctx.request_repaint();
        }
        welcome_panel("sign", ctx.screen, t, 0.).show(ctx, |ui| {
            let a = ui.available();
            let w = a.width();
            let primary = sub(a, 142., 306., w - 142., 58.);
            let secondary = sub(a, 0., 306., 130., 58.);
            match &self.auth {
                Auth::Waiting {
                    code,
                    url,
                    base,
                    end,
                } => {
                    welcome_header(
                        ui,
                        tr("Connect Spotify"),
                        tr("Enter this code on the Spotify pairing page."),
                        t,
                        false,
                    );
                    let code_box = sub(a, 80., 147., w - 160., 68.);
                    surface(ui, code_box, 21., 0.25);
                    center(ui, code_box.shrink(8.), code, 36., Weight::Bold, ACCENT);
                    center(
                        ui,
                        sub(a, 0., 222., w, 26.),
                        base,
                        14.,
                        Weight::Medium,
                        WHITE,
                    );
                    if update_primary(ui, primary, tr("Open in browser"), false, 0., false)
                        && url.starts_with("https://")
                    {
                        ui.ctx
                            .host_commands
                            .push(rust_glass::context::HostCommand::OpenUrl(url.clone()))
                    }
                    let secs = end.saturating_duration_since(Instant::now()).as_secs();
                    center(
                        ui,
                        sub(a, 0., 249., w, 28.),
                        &tf(
                            "Waiting for approval  ·  {time}",
                            &[("time", &format!("{}:{:02}", secs / 60, secs % 60))],
                        ),
                        14.,
                        Weight::Medium,
                        MUTED,
                    );
                    ui.ctx.request_repaint_after(Duration::from_millis(250));
                    if update_secondary(ui, secondary, tr("Cancel"))
                        || ui.ctx.input.take_key(Key::Escape)
                    {
                        if let Some(task) = self.task.take() {
                            task.abort()
                        }
                        self.rx = mpsc::channel().1;
                        self.auth = Auth::Start(tr("Sign in when you’re ready."));
                    }
                }
                Auth::Start(msg) => {
                    welcome_header(ui, tr("Welcome to Rustify"), msg, t, false);
                    let retry = !signed_out().exists();
                    center(
                        ui,
                        sub(a, 0., 178., w, 32.),
                        tr("Sign in through your browser"),
                        18.,
                        Weight::Semibold,
                        WHITE,
                    );
                    center(
                        ui,
                        sub(a, 0., 213., w, 28.),
                        tr("Use a one-time code to link this device to Spotify."),
                        14.,
                        Weight::Regular,
                        MUTED,
                    );
                    let local = sub(a, 0., 251., w, 47.);
                    if update_secondary(ui, local, tr("Use local player")) {
                        self.enter_local_mode();
                        return;
                    }
                    let slot = if retry {
                        primary
                    } else {
                        sub(a, 0., 306., w, 58.)
                    };
                    if update_primary(ui, slot, tr("Sign in with Spotify"), false, 0., false) {
                        self.connect(true)
                    } else if retry && update_secondary(ui, secondary, tr("Retry")) {
                        self.connect(false)
                    }
                }
                _ => {
                    welcome_header(ui, tr("Rustify"), tr("Connecting to Spotify…"), t, true);
                    ui.in_rect("busy", sub(a, w * 0.5 - 14., 210., 28., 28.), |ui| {
                        ui.spinner();
                    });
                    let local = sub(a, 0., 274., w, 49.);
                    if update_secondary(ui, local, tr("Use local player")) {
                        self.enter_local_mode();
                    }
                    ui.ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
        });
    }
}
impl App for Rustify {
    fn decorations(&self) -> bool {
        // Windows uses the custom traffic-light title strip; other desktops
        // get their native window decorations for moving/closing the window.
        !cfg!(windows)
    }
    fn minimized_interval(&self) -> Option<Duration> {
        let delay = if self.local.as_ref().is_some_and(local_mode::LocalDesk::loop_active) {
            22
        } else if self.desk.as_ref().is_some_and(Desk::remote_ab_active) {
            125
        } else {
            400
        };
        Some(Duration::from_millis(delay))
    }
    fn minimized_update(&mut self) {
        appearance::flush();
        self.sync_tray_visibility();
        self.pump_tray();
        self.pump_hotkeys();
        if let Some(local) = self.local.as_mut() {
            local.tick();
        }
        if let Some(d) = &mut self.desk {
            let a = d.player.snapshot();
            d.poll_remote_ab_minimized(&a);
            if let Some(media) = &mut d.media {
                d.v.media_error = media.sync(&a).is_err();
            }
            if d.v.connect_remote.is_empty() {
                d.audio = a;
            }
            d.sleep_poll(None);
            d.sync_discord();
            d.sync_tray();
        }
    }
    fn frame_limit(&self) -> Option<Duration> {
        self.desk.as_ref().and_then(|d| {
            if d.extra.eco {
                Some(Duration::from_micros(33333))
            } else {
                d.extra.fps_limit.interval()
            }
        })
    }
    fn host_window(&mut self, w: Arc<Window>) {
        chrome::native_frame(&w, true);
        tray::init(w.clone());
        tray::set_visible(true);
        self.css.set_window(w.clone());
        self.window = Some(w)
    }

    fn setup(&mut self, ctx: &mut Context) {
        self.global_hotkeys.set_waker(ctx.waker());
        ctx.theme.dark = true;
        ctx.theme.accent = ACCENT;
        ctx.theme.focus_ring = false;
        ctx.theme.body_size = 15.;
        ctx.theme.glass_tint = 0.22;
        ctx.theme.thick.blur = 32.;
        ctx.theme.regular.blur = 24.;
        ctx.quality = Quality::Reduced;
        self.css.poll();
        css::apply_to_context(ctx, ACCENT);
        self.glow = Some(glow(ctx));
        if self.local.is_none() && !signed_out().exists() {
            self.connect(false)
        }
    }
    fn update(&mut self, ctx: &mut Context, _info: &FrameInfo) {
        ctx.request_repaint_after(Duration::from_millis(400));
        self.sync_tray_visibility();
        self.pump_tray();
        self.pump_hotkeys();
        if let Some(local) = self.local.as_mut() {
            css::apply_to_context(ctx, ACCENT);
            if let Some(w) = self.window.as_deref() { self.mini.observe(w) }
            let action = if self.mini.active() {
                local.render_mini(ctx, self.glow.unwrap(), self.mini.lyrics_open())
            } else {
                background(ctx, self.glow.unwrap(), 0x8056fa);
                local.render(ctx)
            };
            match action {
                local_mode::LocalUi::SignIn => {
                    local.leave();
                    self.local = None;
                    self.global_hotkeys.stop();
                    self.auth = Auth::Start(tr("Sign in when you’re ready."));
                    self.login_since = None;
                }
                local_mode::LocalUi::Mini => {
                    if self.open_mini_player() { ctx.set_focus(None) }
                }
                local_mode::LocalUi::MiniLyrics => {
                    if let Some(w)=self.window.as_deref(){self.mini.toggle_lyrics(w)}
                    ctx.request_repaint();
                }
                local_mode::LocalUi::Restore => {
                    if let Some(w) = self.window.as_deref() { self.mini.exit(w) }
                    ctx.set_focus(None);
                    ctx.request_repaint();
                }
                local_mode::LocalUi::Continue => {}
            }
            if !self.mini.active() {
                if let Some(w) = &self.window { chrome::controls(ctx, w) }
            }
            return;
        }
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Auth::Ready(s) => {
                    self.desk = Some(Desk::new(s));
                    self.login_since = None;
                    self.auth = Auth::Checking;
                }
                Auth::Approved(s) => {
                    if login::save_stored_session(&s).is_ok() {
                        let _ = std::fs::remove_file(signed_out());
                        self.connect(false);
                    } else {
                        self.auth =
                            Auth::Start(tr("Can’t save the session. Check disk permissions."))
                    }
                }
                e => self.auth = e,
            }
        }
        self.css
            .set_enabled(self.desk.as_ref().is_some_and(|d| d.extra.custom_css));
        self.css.poll();
        css::apply_to_context(ctx, ACCENT);
        if let Some(w) = self.window.as_deref() {
            self.mini.observe(w);
        }
        if let Some(d) = self.desk.as_mut() {
            d.tick(ctx);
            if self.mini.active() && !d.can_mini_player() {
                if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
                d.v.mini_artwork.clear(ctx);
                d.v.mini_lyrics.clear();
            }
            if self.mini.active() {
                if let Some(action) = d.mini_ui(ctx, self.glow.unwrap(), self.mini.lyrics_open()) {
                    if action == mini::MiniAction::Restore {
                        if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
                        d.v.mini_artwork.clear(ctx);
                        d.v.mini_lyrics.clear();
                        ctx.set_focus(None);
                        ctx.request_repaint();
                    } else if action==mini::MiniAction::Lyrics {
                        if let Some(w)=self.window.as_deref(){self.mini.toggle_lyrics(w);}
                        ctx.request_repaint();
                    } else { d.mini_action(action,ctx.time); }
                }
            } else {
                d.shell(ctx, self.glow.unwrap());
                if std::mem::take(&mut d.v.mini_requested) && d.can_mini_player() {
                    if let Some(w) = self.window.as_deref() {
                        if self.mini.enter(w) {
                            d.v.search_history_open = false;
                            d.v.editing = false;
                            d.v.volume_popup_anchor = None;
                            ctx.set_focus(None);
                            ctx.request_repaint();
                        }
                    }
                }
            }
            d.windows(self.window.as_deref());
            if d.v.logout {
                if std::fs::write(signed_out(), b"").is_ok() && login::logout().is_ok() {
                    if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
                    d.v.mini_artwork.clear(ctx);
                    d.v.mini_lyrics.clear();
                    d.shutdown(ctx);
                    self.desk = None;
                    self.global_hotkeys.stop();
                    self.auth = Auth::Start(tr("Sign in to listen on this device."));
                } else {
                    d.v.logout = false;
                    let _ = std::fs::remove_file(signed_out());
                    ctx.toast(Some(Icon::Warning), tr("Couldn’t sign out. Try again."))
                }
            }
        } else {
            if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
            background(ctx, self.glow.unwrap(), 0x8056fa);
            self.login_screen(ctx)
        }
        if !self.mini.active() {
            if let Some(w) = &self.window { chrome::controls(ctx, w) }
        }
    }
    fn file_dropped(&mut self, _: &mut Context, p: &std::path::Path) {
        if let Some(local) = self.local.as_mut() {
            local.import(p.to_path_buf());
            return;
        }
        if let Some(d) = self.desk.as_mut() {
            if p.is_dir() {
                d.add_folder(p.to_string_lossy().into_owned());
                d.go(Route::Files)
            }
        }
    }
    fn close_requested(&mut self, ctx: &mut Context) -> bool {
        if self.mini.active() && !tray::exiting() {
            if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
            if let Some(d) = self.desk.as_mut() {
                d.v.mini_artwork.clear(ctx);
                d.v.mini_lyrics.clear();
            }
            if let Some(local) = self.local.as_mut() { local.clear_mini(ctx); }
            ctx.set_focus(None);
            ctx.request_repaint();
            return false;
        }
        let minimize = self
            .desk
            .as_ref()
            .is_none_or(|d| d.extra.close_behavior == CloseBehavior::MinimizeToTray);
        if tray::enabled() && !tray::exiting() && minimize {
            ctx.hide_window();
            tray::set_visible(false);
            return false;
        }
        self.shutdown();
        true
    }
}
fn run_app() -> Result<(), String> {
    #[cfg(windows)]
    if let Some(result) = setup::startup() {
        return result;
    }
    let handoff = std::env::args_os()
        .skip(1)
        .any(|arg| arg.to_str() == Some("--replace-instance"));
    let instance = match instance::acquire(handoff) {
        instance::Start::First(guard) => guard,
        instance::Start::Existing => return Ok(()),
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let _enter = rt.enter();
    let explicit_local = std::env::args_os().any(|arg| arg == "--local");
    let explicit_online = std::env::args_os().any(|arg| arg == "--online");
    let use_local = explicit_local || (!explicit_online && local_mode::prefer_local());
    let app = Rustify {
        window: None,
        mini: mini::MiniWindow::default(),
        auth: Auth::Start(tr("Sign in to listen on this device.")),
        rx: mpsc::channel().1,
        task: None,
        desk: None,
        local: use_local.then(local_mode::LocalDesk::open),
        glow: None,
        login_since: None,
        css: css::CssWatcher::new(css::default_css_path()),
        global_hotkeys: hotkeys::Controller::default(),
    };
    let result = run(
        Options {
            title: tr("Rustify").into(),
            icon: Some(chrome::app_icon()),
            size: (1340., 844.),
            min_size: (760., 540.),
            ..Default::default()
        },
        app,
    );
    drop(instance);
    result
}

fn report_startup_error(error: &str) {
    let dir = user_data::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("startup-error.log"), format!("{error}\n"));
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let body: Vec<u16> = format!("Rustify couldn’t start:\n\n{error}")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let title: Vec<u16> = tr("Rustify").encode_utf16().chain(Some(0)).collect();
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(body.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    #[cfg(not(windows))]
    eprintln!("Rustify couldn’t start: {error}");
}

fn main() {
    let _ = i18n::init_for_launch();
    if let Err(error) = run_app() {
        report_startup_error(&error);
    }
}

struct Desk {
    #[cfg(windows)]
    setup_child: Option<std::process::Child>,
    dj: dj::PanelState,
    dj_access: Option<bool>,
    connect: connect::Receiver,
    media: Option<media::Media>,
    jobs: Jobs,
    rx: mpsc::Receiver<Event>,
    player: Player,
    audio: Arc<PlayerState>,
    local: Arc<PlayerState>,
    prefs: Preferences,
    extra: Extras,
    presence: Option<discord::DiscordPresence>,
    route: Route,
    pages: Pages,
    loading: HashMap<Route, u64>,
    errors: HashMap<Route, &'static str>,
    serial: u64,
    likes: HashSet<String>,
    pending: Option<changes::Undo>,
    art: Art,
    movie: playback::Movie,
    updater: updater::Updater,
    news: Option<updater::News>,
    v: View,
}
