//! Device-local Liquid Glass appearance, shared by offline and signed-in views.
use crate::{action, heading, para, row, sub, text, tr, Context, Icon, Slider, Toggle, Ui, Weight, MUTED, WHITE};
use rust_glass::theme::GlassAppearance;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};

const MAX_BYTES: u64 = 8192;
const SAVE_DELAY: Duration = Duration::from_millis(275);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    enabled: bool,
    // None preserves the existing default or Custom CSS tint.
    transparency: Option<f32>,
    intensity: f32,
}

impl Default for Preferences {
    fn default() -> Self {
        Self { enabled: true, transparency: None, intensity: 50.0 }
    }
}

fn percent(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value.clamp(0.0, 100.0) } else { fallback }
}

impl Preferences {
    fn normalized(self) -> Self {
        Self {
            enabled: self.enabled,
            transparency: self.transparency.filter(|v| v.is_finite()).map(|v| percent(v, 78.0)),
            intensity: percent(self.intensity, 50.0),
        }
    }

    fn apply(self, ctx: &mut Context) {
        let p = self.normalized();
        let fallback_opacity = p.transparency.map(|transparency| {
            let tint = 1.0 - transparency / 100.0;
            // Preserve the original flat tint at the app's default (78%
            // displayed transparency). The optical renderer has its own
            // mixing, so this is not the alpha of the whole window.
            if tint <= 0.22 {
                0.55 + 0.25 * (tint / 0.22)
            } else {
                0.80 + 0.20 * ((tint - 0.22) / 0.78)
            }
        });
        if let Some(transparency) = p.transparency {
            ctx.theme.glass_tint = 1.0 - transparency / 100.0;
        }
        let intensity = if p.intensity <= 50.0 {
            p.intensity / 50.0
        } else {
            1.0 + (p.intensity - 50.0) / 100.0
        };
        ctx.theme.glass_appearance = GlassAppearance {
            enabled: p.enabled,
            intensity,
            fallback_opacity,
        };
        ctx.sync_glass_theme();
    }
}

fn path() -> PathBuf {
    crate::user_data::data_dir().join("glass-appearance.json")
}

fn read_at(path: &Path) -> io::Result<Preferences> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Preferences::default()),
        Err(e) => return Err(e),
    };
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid appearance file"));
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "appearance settings must be a file"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "appearance settings too large"));
    }
    let p: Preferences = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    Ok(p.normalized())
}

fn save_at(path: &Path, prefs: Preferences) -> io::Result<()> {
    let data = serde_json::to_vec_pretty(&prefs.normalized()).map_err(io::Error::other)?;
    let dir = path.parent().ok_or_else(|| io::Error::other("missing appearance settings directory"))?;
    fs::create_dir_all(dir)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let temp = dir.join(format!(".glass-appearance-{}-{stamp}.tmp", std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&temp)?;
    let result = file.write_all(&data).and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(&temp, path));
    if result.is_err() { let _ = fs::remove_file(temp); }
    result
}

#[derive(Clone, Copy)]
struct Store {
    prefs: Preferences,
    edited_at: Option<Instant>,
    read_failed: bool,
    save_failed: bool,
}

fn store() -> MutexGuard<'static, Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE.get_or_init(|| {
        let read = read_at(&path());
        let read_failed = read.is_err();
        Mutex::new(Store {
            prefs: read.unwrap_or_default(),
            edited_at: None,
            read_failed,
            save_failed: false,
        })
    }).lock().unwrap_or_else(|p| p.into_inner())
}

pub(super) fn flush() {
    let state = *store();
    let Some(edited) = state.edited_at else { return };
    let ok = save_at(&path(), state.prefs).is_ok();
    let mut current = store();
    if current.edited_at == Some(edited) {
        current.edited_at = None;
        current.save_failed = !ok;
        if ok { current.read_failed = false; }
    }
}

pub(super) fn apply(ctx: &mut Context) {
    let state = *store();
    state.prefs.apply(ctx);
    if let Some(edited) = state.edited_at {
        if edited.elapsed() >= SAVE_DELAY {
            flush();
        } else {
            ctx.request_repaint_after(SAVE_DELAY.saturating_sub(edited.elapsed()));
        }
    }
}

fn change(ctx: &mut Context, next: Preferences) {
    let mut state = store();
    state.prefs = next.normalized();
    state.edited_at = Some(Instant::now());
    state.save_failed = false;
    ctx.request_repaint();
    ctx.request_repaint_after(SAVE_DELAY);
}

fn slider(ui: &mut Ui, id: &'static str, label: &'static str, value: &mut f32, enabled: bool) -> bool {
    let label_line = row(ui, 26.0);
    text(ui, label_line, label, 14.0, Weight::Semibold, WHITE);
    let a = row(ui, 34.0);
    let control = (a.width() - 50.0).clamp(42.0, 420.0);
    let before = ui.ctx.access_nodes().len();
    let moved = ui.add_enabled(enabled, |ui| {
        ui.in_rect(id, sub(a, 0.0, 0.0, control, 32.0), |ui| {
            ui.add(Slider::new(value, 0.0..=100.0).width(control).step(1.0).scale(0.75))
                .changed()
        })
    });
    ui.ctx.access_label_since(before, label);
    text(ui, sub(a, control + 8.0, 0.0, 43.0, 32.0),
        &format!("{}%", value.round() as u32), 13.0, Weight::Regular, MUTED);
    moved
}

pub(crate) fn settings(ui: &mut Ui) {
    let current = *store();
    let mut next = current.prefs;
    heading(ui, tr("Liquid Glass"));
    let enabled = row(ui, 40.0);
    text(ui, sub(enabled, 0.0, 0.0, (enabled.width() - 66.0).max(10.0), 36.0),
        tr("Enable Liquid Glass"), 14.0, Weight::Semibold, WHITE);
    let before = ui.ctx.access_nodes().len();
    ui.in_rect("glass-enabled", sub(enabled, enabled.width() - 56.0, 0.0, 56.0, 36.0), |ui| {
        ui.add(Toggle::new(&mut next.enabled).scale(0.86));
    });
    ui.ctx.access_label_since(before, tr("Enable Liquid Glass"));

    let mut transparency = next.transparency
        .unwrap_or_else(|| ((1.0 - crate::css::configured_glass_tint()) * 100.0).round());
    if slider(ui, "glass-transparency", tr("Glass transparency"), &mut transparency, next.enabled) {
        next.transparency = Some(transparency);
    }
    let software = ui.ctx.software_renderer();
    let intensity_enabled = next.enabled && !software;
    let _ = slider(ui, "glass-intensity", tr("Glass intensity"), &mut next.intensity, intensity_enabled);
    para(ui, tr("Transparency adjusts the glass tint, not the whole window."));
    para(ui, if software {
        tr("This renderer uses a flat tint. Blur and distortion are unavailable.")
    } else {
        tr("Intensity adjusts blur and distortion on the GPU.")
    });
    if current.read_failed {
        para(ui, tr("Could not read Liquid Glass settings. Existing data was kept."));
    }
    if current.save_failed {
        para(ui, tr("Could not save Liquid Glass settings."));
    }
    let reset = action(ui, tr("Reset Liquid Glass"), Icon::Repeat, false);
    if reset { next = Preferences::default(); }
    if reset || next != current.prefs {
        change(ui.ctx, next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires a disposable networkless Headless GPU fixture"]
    fn local_settings_headless_reaches_and_toggles_glass() {
        use rust_glass::{App, accessibility::Role, headless::Headless, input::Event as E};
        assert_eq!(std::env::var("RUSTIFY_SYNTHETIC_LOCAL_QA").as_deref(), Ok("1"));
        let parent = std::env::var("RUSTIFY_QA_PARENT_NETNS").unwrap();
        assert_ne!(fs::read_link("/proc/self/ns/net").unwrap().to_str().unwrap(), parent);
        crate::i18n::set(crate::i18n::Language::English);
        let mut host = Headless::new(820, 640, 1.).unwrap();
        host.ctx.set_accessibility(true);
        let mut app = crate::Rustify {
            window: None,
            mini: crate::mini::MiniWindow::default(),
            auth: crate::Auth::Start("synthetic"),
            rx: std::sync::mpsc::channel().1,
            task: None,
            desk: None,
            local: Some(crate::local_mode::LocalDesk::open()),
            glow: None,
            login_since: None,
            css: crate::css::CssWatcher::new(crate::css::default_css_path()),
            global_hotkeys: crate::hotkeys::Controller::default(),
        };
        app.setup(&mut host.ctx);
        host.step(&mut app, 0.03, &[E::Focus(true)]);
        let click = |h: &mut Headless, app: &mut crate::Rustify, label: &str, role: Role| {
            let at = h.ctx.access_nodes().iter().find(|n| n.role == role && n.label == label)
                .unwrap_or_else(|| panic!("missing visible widget {label:?}")).rect.center();
            h.step(app, 0.04, &[E::PointerMoved(at)]);
            h.step(app, 0.04, &[E::PointerDown]);
            h.step(app, 0.04, &[E::PointerUp]);
            h.step(app, 0.04, &[]);
        };
        click(&mut host, &mut app, "Settings", Role::Button);
        let role = host.ctx.access_nodes().iter().find(|n| n.label == "Enable Liquid Glass"
            && matches!(n.role, Role::Switch | Role::CheckBox)).expect("glass toggle").role;
        assert!(host.ctx.theme.glass_appearance.enabled);
        let with = host.pixels();
        click(&mut host, &mut app, "Enable Liquid Glass", role);
        assert!(!host.ctx.theme.glass_appearance.enabled);
        let without = host.pixels();
        assert_ne!(with, without);
        flush();
        assert!(!read_at(&path()).unwrap().enabled);
        assert!(app.desk.is_none() && app.task.is_none());
        if let Some(dir) = std::env::var_os("RUSTIFY_GLASS_QA_SHOTS") {
            for (name, pixels) in [("glass-on.png", with), ("glass-off.png", without)] {
                image::RgbaImage::from_raw(820, 640, pixels).unwrap().save(PathBuf::from(&dir).join(name)).unwrap();
            }
        }
    }

    #[test]
    fn defaults_keep_current_tint_and_optical_strength() {
        let mut ctx = Context::new();
        ctx.theme.glass_tint = 0.41;
        ctx.theme.thick.blur = 31.0;
        Preferences::default().apply(&mut ctx);
        assert_eq!(ctx.theme.glass_tint, 0.41);
        assert_eq!(ctx.theme.thick.blur, 31.0);
        assert_eq!(ctx.theme.glass_appearance, GlassAppearance::default());
    }

    #[test]
    fn clamps_transparency_and_strength_and_cpu_opacity_really_changes() {
        let mut ctx = Context::new();
        let mut p = Preferences { enabled: false, transparency: Some(130.0), intensity: -4.0 };
        p.apply(&mut ctx);
        assert_eq!(ctx.theme.glass_tint, 0.0);
        assert_eq!(ctx.theme.glass_appearance.intensity, 0.0);
        assert_eq!(ctx.theme.glass_appearance.fallback_opacity, Some(0.55));
        assert!(!ctx.theme.glass_appearance.enabled);
        p.enabled = true;
        p.transparency = Some(-1.0);
        p.intensity = 140.0;
        p.apply(&mut ctx);
        assert_eq!(ctx.theme.glass_tint, 1.0);
        assert_eq!(ctx.theme.glass_appearance.intensity, 1.5);
        assert_eq!(ctx.theme.glass_appearance.fallback_opacity, Some(1.0));
    }

    #[test]
    fn saves_and_reopens_partial_and_full_preferences_without_account_data() {
        let dir = std::env::temp_dir().join(format!("rustify-glass-test-{}-{:?}",
            std::process::id(), std::thread::current().id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("glass-appearance.json");
        assert_eq!(read_at(&path).unwrap(), Preferences::default());
        fs::write(&path, br#"{"enabled":false}"#).unwrap();
        let prefs = read_at(&path).unwrap();
        assert!(!prefs.enabled);
        assert_eq!(prefs.intensity, 50.0);
        assert_eq!(prefs.transparency, None);
        let changed = Preferences { enabled: true, transparency: Some(64.0), intensity: 83.0 };
        save_at(&path, changed).unwrap();
        assert_eq!(read_at(&path).unwrap(), changed);
        fs::remove_dir_all(dir).unwrap();
    }
}
