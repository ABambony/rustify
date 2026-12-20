#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod artist_modal;
mod chrome;
mod connect;
mod equalizer;
mod media;
mod model;
mod stage;
mod verse;
use rust_glass::winit::window::{Fullscreen, Window};
mod changes;
mod library;
mod menus;
mod native;
mod pages;
mod playback;
mod session;
mod shell;
#[cfg(test)]
mod smoke;
mod ui_kit;
mod updater;
mod worker;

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
    auth: Auth,
    rx: mpsc::Receiver<Auth>,
    task: Option<tokio::task::JoinHandle<()>>,
    desk: Option<Desk>,
    glow: Option<ImageId>,
}
fn signed_out() -> PathBuf {
    user_data::data_dir().join("signed-out")
}
impl Rustify {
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
                    Err(_) => Auth::Start("Connect your Spotify account to get started."),
                }
            } else {
                Self::pair(&tx).await
            };
            let _ = tx.send(event);
        }));
    }
    async fn pair(tx: &mpsc::Sender<Auth>) -> Auth {
        let Ok(d) = login::start_device_login(login::DEFAULT_SCOPES).await else {
            return Auth::Start("Couldn’t request a code. Try again.");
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
                    return Auth::Start("Request declined. You can try again.")
                }
                Ok(login::DevicePoll::Expired) => break,
                Ok(login::DevicePoll::Approved(mut session)) => {
                    session.username = login::fetch_current_username(&session.access_token).await;
                    return Auth::Approved(session);
                }
                Err(_) => return Auth::Start("Couldn’t verify this code. Check your connection."),
            }
        }
        Auth::Start("Your code expired. Request a new one.")
    }
    fn login_screen(&mut self, ctx: &mut Context) {
        let boxarea = Rect::from_center_size(ctx.screen.center(), vec2(444., 434.));
        Panel::new("sign", boxarea)
            .corner(44.)
            .padding(34.)
            .show(ctx, |ui| {
                let a = ui.available();
                let cx = a.center().x;
                let y = a.top();
                logo(ui, rect(cx - 30., y, 60., 60.));
                center(
                    ui,
                    rect(a.left(), y + 68., a.width(), 48.),
                    "Rustify",
                    36.,
                    Weight::Bold,
                    WHITE,
                );
                match &self.auth {
                    Auth::Waiting {
                        code,
                        url,
                        base,
                        end,
                    } => {
                        center(
                            ui,
                            rect(a.left(), y + 120., a.width(), 28.),
                            "Enter this code on your other device",
                            15.,
                            Weight::Medium,
                            MUTED,
                        );
                        center(
                            ui,
                            rect(a.left(), y + 152., a.width(), 54.),
                            code,
                            40.,
                            Weight::Bold,
                            ACCENT,
                        );
                        center(
                            ui,
                            rect(a.left(), y + 203., a.width(), 26.),
                            base,
                            14.,
                            Weight::Medium,
                            WHITE,
                        );
                        if pill(
                            ui,
                            "open",
                            rect(cx - 121., y + 246., 242., 44.),
                            "Open in browser",
                            Some(Icon::Share),
                            true,
                        ) && url.starts_with("https://")
                        {
                            ui.ctx
                                .host_commands
                                .push(rust_glass::context::HostCommand::OpenUrl(url.clone()))
                        }
                        let secs = end.saturating_duration_since(Instant::now()).as_secs();
                        center(
                            ui,
                            rect(a.left(), y + 294., a.width(), 28.),
                            &format!("Waiting for approval  ·  {}:{:02}", secs / 60, secs % 60),
                            14.,
                            Weight::Medium,
                            MUTED,
                        );
                        if pill(
                            ui,
                            "cancel",
                            rect(cx - 52., y + 330., 104., 36.),
                            "Cancel",
                            None,
                            false,
                        ) || ui.ctx.input.take_key(Key::Escape)
                        {
                            if let Some(task) = self.task.take() {
                                task.abort()
                            }
                            self.rx = mpsc::channel().1;
                            self.auth = Auth::Start("Sign in when you’re ready.");
                        }
                    }
                    Auth::Start(msg) => {
                        center(
                            ui,
                            rect(a.left(), y + 137., a.width(), 32.),
                            "Your music, on this device",
                            22.,
                            Weight::Semibold,
                            WHITE,
                        );
                        center(
                            ui,
                            rect(a.left(), y + 177., a.width(), 28.),
                            msg,
                            14.,
                            Weight::Regular,
                            MUTED,
                        );
                        if pill(
                            ui,
                            "signin",
                            rect(cx - 127., y + 238., 254., 48.),
                            "Sign in with Spotify",
                            Some(Icon::Music),
                            true,
                        ) {
                            self.connect(true)
                        }
                        if !signed_out().exists()
                            && pill(
                                ui,
                                "retry",
                                rect(cx - 98., y + 300., 196., 38.),
                                "Retry connection",
                                None,
                                false,
                            )
                        {
                            self.connect(false)
                        }
                    }
                    _ => {
                        ui.in_rect("busy", rect(cx - 14., y + 200., 28., 28.), |ui| {
                            ui.spinner();
                        });
                    }
                }
            });
        ctx.request_repaint_after(Duration::from_millis(100))
    }
}
impl App for Rustify {
    fn decorations(&self) -> bool {
        // Windows uses the custom traffic-light title strip; other desktops
        // get their native window decorations for moving/closing the window.
        !cfg!(windows)
    }
    fn minimized_interval(&self) -> Option<Duration> {
        Some(Duration::from_millis(400))
    }
    fn minimized_update(&mut self) {
        if let Some(d) = &mut self.desk {
            let a = d.player.snapshot();
            if let Some(media) = &mut d.media {
                d.v.media_error = media.sync(&a).is_err();
            }
            d.audio = a;
            d.sync_discord();
        }
    }
    fn frame_limit(&self) -> Option<Duration> {
        Some(Duration::from_micros(
            if self.desk.as_ref().is_some_and(|d| d.extra.eco) {
                33333
            } else {
                16666
            },
        ))
    }
    fn host_window(&mut self, w: Arc<Window>) {
        chrome::native_frame(&w, true);
        self.window = Some(w)
    }

    fn setup(&mut self, ctx: &mut Context) {
        ctx.theme.dark = true;
        ctx.theme.accent = ACCENT;
        ctx.theme.body_size = 15.;
        ctx.theme.glass_tint = 0.22;
        ctx.theme.thick.blur = 32.;
        ctx.theme.regular.blur = 24.;
        ctx.quality = Quality::Reduced;
        self.glow = Some(glow(ctx));
        if !signed_out().exists() {
            self.connect(false)
        }
    }
    fn update(&mut self, ctx: &mut Context, _info: &FrameInfo) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Auth::Ready(s) => {
                    self.desk = Some(Desk::new(s));
                    self.auth = Auth::Checking;
                }
                Auth::Approved(s) => {
                    if login::save_stored_session(&s).is_ok() {
                        let _ = std::fs::remove_file(signed_out());
                        self.connect(false);
                    } else {
                        self.auth = Auth::Start("Can’t save the session. Check disk permissions.")
                    }
                }
                e => self.auth = e,
            }
        }
        if let Some(d) = self.desk.as_mut() {
            d.tick(ctx);
            d.shell(ctx, self.glow.unwrap());
            d.windows(self.window.as_deref());
            if d.v.logout {
                if std::fs::write(signed_out(), b"").is_ok() && login::logout().is_ok() {
                    d.shutdown(ctx);
                    self.desk = None;
                    self.auth = Auth::Start("Sign in to listen on this device.");
                } else {
                    d.v.logout = false;
                    let _ = std::fs::remove_file(signed_out());
                    ctx.toast(Some(Icon::Warning), "Couldn’t sign out. Try again.")
                }
            }
        } else {
            background(ctx, self.glow.unwrap(), 0x8364ff);
            self.login_screen(ctx)
        }
        if let Some(w) = &self.window {
            chrome::controls(ctx, w)
        }
    }
    fn file_dropped(&mut self, _: &mut Context, p: &std::path::Path) {
        if let Some(d) = self.desk.as_mut() {
            if p.is_dir() {
                d.add_folder(p.to_string_lossy().into_owned());
                d.go(Route::Files)
            }
        }
    }
    fn close_requested(&mut self, _: &mut Context) -> bool {
        if let Some(d) = self.desk.as_mut() {
            d.save();
            d.connect.enable(false);
            d.player.stop();
            if let Some(r) = &d.presence {
                r.clear()
            }
        }
        true
    }
}
fn main() -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let _enter = rt.enter();
    let app = Rustify {
        window: None,
        auth: Auth::Start("Sign in to listen on this device."),
        rx: mpsc::channel().1,
        task: None,
        desk: None,
        glow: None,
    };
    run(
        Options {
            title: "Rustify".into(),
            icon: Some(chrome::app_icon()),
            size: (1340., 844.),
            min_size: (760., 540.),
            ..Default::default()
        },
        app,
    )
}

struct Desk {
    connect: connect::Receiver,
    media: Option<media::Media>,
    jobs: Jobs,
    rx: mpsc::Receiver<Event>,
    player: Player,
    audio: Arc<PlayerState>,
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
    v: View,
}
