//! Device-local, opt-in global shortcuts. No key hooks or key capture.
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

mod view;
pub(super) use view::settings;
#[cfg(windows)]
mod win;

pub(super) const COUNT: usize = 6;
const MAX_CONFIG_BYTES: u64 = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    PlayPause,
    Next,
    Previous,
    VolumeUp,
    VolumeDown,
    RestoreMiniPlayer,
}

impl Action {
    pub(super) const ALL: [Self; COUNT] = [
        Self::PlayPause,
        Self::Next,
        Self::Previous,
        Self::VolumeUp,
        Self::VolumeDown,
        Self::RestoreMiniPlayer,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::PlayPause => "Play or pause",
            Self::Next => "Next",
            Self::Previous => "Previous",
            Self::VolumeUp => "Volume up",
            Self::VolumeDown => "Volume down",
            Self::RestoreMiniPlayer => "Open mini-player",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Modifiers {
    #[default]
    CtrlShift,
    CtrlAltShift,
}

impl Modifiers {
    const ALL: [Self; 2] = [Self::CtrlShift, Self::CtrlAltShift];
    const LABELS: [&'static str; 2] = ["Ctrl+Shift", "Ctrl+Alt+Shift"];

    fn label_index(self) -> usize {
        match self {
            Self::CtrlShift => 0,
            Self::CtrlAltShift => 1,
        }
    }

    #[cfg(any(windows, test))]
    fn bits(self) -> u32 {
        // MOD_CONTROL | MOD_SHIFT, optionally MOD_ALT. Avoid plain Ctrl+Alt
        // (AltGr in many layouts), the Win key, and single-modifier shortcuts.
        match self {
            Self::CtrlShift => 0x0002 | 0x0004,
            Self::CtrlAltShift => 0x0002 | 0x0004 | 0x0001,
        }
    }
}

// Store/validate actual VK codes, never an input stream. F12 and system keys
// are deliberately excluded even if a settings file is edited by hand.
const KEYS: [(u8, &str); 37] = [
    (0x70, "F1"),
    (0x71, "F2"),
    (0x72, "F3"),
    (0x73, "F4"),
    (0x74, "F5"),
    (0x75, "F6"),
    (0x76, "F7"),
    (0x77, "F8"),
    (0x78, "F9"),
    (0x79, "F10"),
    (0x7a, "F11"),
    (b'A', "A"),
    (b'B', "B"),
    (b'C', "C"),
    (b'D', "D"),
    (b'E', "E"),
    (b'F', "F"),
    (b'G', "G"),
    (b'H', "H"),
    (b'I', "I"),
    (b'J', "J"),
    (b'K', "K"),
    (b'L', "L"),
    (b'M', "M"),
    (b'N', "N"),
    (b'O', "O"),
    (b'P', "P"),
    (b'Q', "Q"),
    (b'R', "R"),
    (b'S', "S"),
    (b'T', "T"),
    (b'U', "U"),
    (b'V', "V"),
    (b'W', "W"),
    (b'X', "X"),
    (b'Y', "Y"),
    (b'Z', "Z"),
];

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
struct Binding {
    modifiers: Modifiers,
    vk: u8,
}

impl Binding {
    fn valid(self) -> bool {
        KEYS.iter().any(|(vk, _)| *vk == self.vk)
    }

    #[cfg(any(windows, test))]
    fn exact(self, mods: u32, vk: u32) -> bool {
        self.modifiers.bits() == (mods & !0x4000) && u32::from(self.vk) == vk
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
struct Config {
    bindings: [Option<Binding>; COUNT],
}

impl Config {
    #[cfg(any(windows, test))]
    fn duplicate(self, i: usize, b: Binding) -> bool {
        self.bindings
            .iter()
            .enumerate()
            .any(|(j, x)| i != j && *x == Some(b))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Status {
    #[default]
    Off,
    Registered,
    Waiting,
    Duplicate,
    Conflict,
    Unavailable,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Registered => "Shortcut registered",
            Self::Waiting => "Registering shortcut…",
            Self::Duplicate => "Shortcut assigned twice",
            Self::Conflict => "Shortcut already in use",
            Self::Unavailable => "Shortcut could not be registered",
        }
    }
}

#[cfg(any(windows, test))]
trait Registry {
    fn register(&mut self, id: i32, binding: Binding) -> Result<(), Status>;
    fn unregister(&mut self, id: i32);
}

#[cfg(any(windows, test))]
struct Registration<R: Registry> {
    backend: R,
    registered: [Option<Binding>; COUNT],
    status: [Status; COUNT],
}

#[cfg(any(windows, test))]
impl<R: Registry> Registration<R> {
    fn new(backend: R, config: Config) -> Self {
        let mut out = Self {
            backend,
            registered: [None; COUNT],
            status: [Status::Off; COUNT],
        };
        for (i, assigned) in config.bindings.into_iter().enumerate() {
            let Some(b) = assigned else { continue };
            out.status[i] = if !b.valid() {
                Status::Unavailable
            } else if config.duplicate(i, b) {
                Status::Duplicate
            } else {
                match out.backend.register((i + 1) as i32, b) {
                    Ok(()) => {
                        out.registered[i] = Some(b);
                        Status::Registered
                    }
                    Err(reason) => reason,
                }
            };
        }
        out
    }

    fn action(&self, id: usize, mods: u32, vk: u32) -> Option<Action> {
        let i = id.checked_sub(1)?;
        let binding = self.registered.get(i).copied().flatten()?;
        binding.exact(mods, vk).then_some(Action::ALL[i])
    }
}

#[cfg(any(windows, test))]
impl<R: Registry> Drop for Registration<R> {
    fn drop(&mut self) {
        for (i, b) in self.registered.iter().enumerate() {
            if b.is_some() {
                self.backend.unregister((i + 1) as i32);
            }
        }
    }
}

fn path() -> PathBuf {
    super::user_data::data_dir().join("global-hotkeys.json")
}

fn load_from(path: &Path) -> io::Result<Config> {
    let kind = match fs::symlink_metadata(path) {
        Ok(meta) => meta.file_type(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => return Err(e),
    };
    if !kind.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "shortcut config is not a file",
        ));
    }
    let file = fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "shortcut config is not a file",
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_CONFIG_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "shortcut config too large",
        ));
    }
    let parsed: Config = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    if !parsed.bindings.iter().flatten().all(|b| b.valid()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unsupported shortcut",
        ));
    }
    Ok(parsed)
}

fn save_to(path: &Path, config: Config) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(&config).map_err(io::Error::other)?;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("missing shortcut config parent"))?;
    if !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent)?;
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp = parent.join(format!(
        ".rustify-shortcuts-{}-{stamp}.tmp",
        std::process::id()
    ));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result = file.write_all(&bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[derive(Clone, Copy)]
struct State {
    config: Config,
    revision: u64,
    status: [Status; COUNT],
    load_failed: bool,
    save_failed: bool,
}

fn shared() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE
        .get_or_init(|| {
            let loaded = load_from(&path());
            let load_failed = loaded.is_err();
            Mutex::new(State {
                config: loaded.unwrap_or_default(),
                revision: 1,
                status: [Status::Off; COUNT],
                load_failed,
                save_failed: false,
            })
        })
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn persist(config: Config) {
    let saved = save_to(&path(), config).is_ok();
    let mut state = shared();
    state.save_failed = !saved;
    if saved {
        state.config = config;
        state.revision = state.revision.wrapping_add(1);
        state.load_failed = false;
        state.status = assigned_statuses(config, Status::Waiting);
    }
}

fn assigned_statuses(config: Config, status: Status) -> [Status; COUNT] {
    config
        .bindings
        .map(|b| if b.is_some() { status } else { Status::Off })
}

#[derive(Default)]
pub(super) struct Controller {
    #[cfg(windows)]
    worker: Option<win::Worker>,
    #[cfg(windows)]
    active: Option<u64>,
    #[cfg(windows)]
    wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
}

impl Controller {
    pub(super) fn set_waker(&mut self, wake: Option<rust_glass::context::Waker>) {
        #[cfg(windows)]
        {
            self.wake = wake.map(|wake| {
                std::sync::Arc::new(move || wake.wake()) as std::sync::Arc<dyn Fn() + Send + Sync>
            });
        }
        #[cfg(not(windows))]
        let _ = wake;
    }

    pub(super) fn stop(&mut self) {
        #[cfg(windows)]
        {
            self.active = None;
            // Drop joins the worker. The owner thread unregisters all
            // successful registrations before it exits.
            drop(self.worker.take());
        }
    }

    pub(super) fn poll(&mut self, active_player: bool) -> Vec<Action> {
        #[cfg(windows)]
        {
            let model = *shared();
            let desired = (active_player
                && !model.load_failed
                && model.config.bindings.iter().any(Option::is_some))
            .then_some(model.revision);
            if desired != self.active {
                self.stop();
                if let Some(revision) = desired {
                    self.active = Some(revision);
                    match win::Worker::start(model.config, self.wake.clone()) {
                        Ok(w) => {
                            self.worker = Some(w);
                        }
                        Err(_) => {
                            shared().status = assigned_statuses(model.config, Status::Unavailable)
                        }
                    }
                }
            }
            if let Some(worker) = &self.worker {
                if let Some(status) = worker.status() {
                    shared().status = status;
                }
                return worker.actions();
            }
        }
        #[cfg(not(windows))]
        let _ = active_player;
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn ctrl(vk: u8) -> Binding {
        Binding {
            modifiers: Modifiers::CtrlShift,
            vk,
        }
    }

    struct Fake {
        reserved: i32,
        events: Arc<Mutex<Vec<(bool, i32)>>>,
    }
    impl Registry for Fake {
        fn register(&mut self, id: i32, _: Binding) -> Result<(), Status> {
            self.events.lock().unwrap().push((true, id));
            if id == self.reserved {
                Err(Status::Conflict)
            } else {
                Ok(())
            }
        }
        fn unregister(&mut self, id: i32) {
            self.events.lock().unwrap().push((false, id));
        }
    }

    #[test]
    fn default_and_invalid_keys_never_register() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let fake = || Fake {
            reserved: 0,
            events: events.clone(),
        };
        let fresh = Registration::new(fake(), Config::default());
        assert_eq!(fresh.status, [Status::Off; COUNT]);
        drop(fresh);
        let mut config = Config::default();
        config.bindings[0] = Some(ctrl(0x7b)); // F12 is reserved.
        let unsupported = Registration::new(fake(), config);
        assert_eq!(unsupported.status[0], Status::Unavailable);
        assert!(events.lock().unwrap().is_empty());
    }

    #[test]
    fn duplicates_are_not_grabbed_and_conflicts_are_not_dispatched() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let config = Config {
            bindings: [
                Some(ctrl(b'A')),
                Some(ctrl(b'A')),
                Some(ctrl(b'B')),
                None,
                None,
                Some(ctrl(0x70)),
            ],
        };
        {
            let reg = Registration::new(
                Fake {
                    reserved: 3,
                    events: events.clone(),
                },
                config,
            );
            assert_eq!(
                reg.status,
                [
                    Status::Duplicate,
                    Status::Duplicate,
                    Status::Conflict,
                    Status::Off,
                    Status::Off,
                    Status::Registered,
                ]
            );
            assert_eq!(reg.action(6, 6, 0x70), Some(Action::RestoreMiniPlayer));
            assert_eq!(reg.action(6, 0x4006, 0x70), Some(Action::RestoreMiniPlayer));
            assert_eq!(reg.action(6, 7, 0x70), None);
            assert_eq!(reg.action(6, 6, 0x71), None);
            assert_eq!(reg.action(3, 6, u32::from(b'B')), None);
            assert_eq!(reg.action(0, 6, 0x70), None);
        }
        assert_eq!(*events.lock().unwrap(), [(true, 3), (true, 6), (false, 6)]);
    }

    #[test]
    fn config_round_trip_and_unsupported_file_fail_closed() {
        let root = std::env::temp_dir().join(format!(
            "rustify-hotkeys-tests-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&root).unwrap();
        let path = root.join("global-hotkeys.json");
        assert_eq!(load_from(&path).unwrap(), Config::default());
        let mut cfg = Config::default();
        cfg.bindings[1] = Some(ctrl(b'J'));
        save_to(&path, cfg).unwrap();
        assert_eq!(load_from(&path).unwrap(), cfg);
        fs::write(
            &path,
            br#"{"bindings":[{"modifiers":"ctrl_shift","vk":123},null,null,null,null,null]}"#,
        )
        .unwrap();
        assert_eq!(
            load_from(&path).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        fs::remove_dir_all(root).unwrap();
    }
}
