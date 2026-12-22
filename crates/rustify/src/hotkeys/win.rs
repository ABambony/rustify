use super::{Action, Binding, Config, Registration, Registry, Status, COUNT};
use std::ffi::c_void;
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::Win32::UI::WindowsAndMessaging::{PeekMessageW, MSG, PM_REMOVE, WM_HOTKEY};

const MOD_NOREPEAT: u32 = 0x4000;
const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;

#[link(name = "user32")]
extern "system" {
    fn RegisterHotKey(hwnd: *mut c_void, id: i32, modifiers: u32, vk: u32) -> i32;
    fn UnregisterHotKey(hwnd: *mut c_void, id: i32) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetLastError() -> u32;
}

struct Native;
impl Registry for Native {
    fn register(&mut self, id: i32, binding: Binding) -> Result<(), Status> {
        // NULL binds to this worker thread's message queue, not to any shell
        // or other app window. Never accept opted-out or arbitrary keys here.
        if unsafe {
            RegisterHotKey(
                std::ptr::null_mut(),
                id,
                binding.modifiers.bits() | MOD_NOREPEAT,
                u32::from(binding.vk),
            )
        } != 0
        {
            Ok(())
        } else {
            Err(
                if unsafe { GetLastError() } == ERROR_HOTKEY_ALREADY_REGISTERED {
                    Status::Conflict
                } else {
                    Status::Unavailable
                },
            )
        }
    }

    fn unregister(&mut self, id: i32) {
        let _ = unsafe { UnregisterHotKey(std::ptr::null_mut(), id) };
    }
}

pub(super) struct Worker {
    stop: mpsc::Sender<()>,
    status: mpsc::Receiver<[Status; COUNT]>,
    events: mpsc::Receiver<Action>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub(super) fn start(
        config: Config,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> std::io::Result<Self> {
        let (stop, stop_rx) = mpsc::channel();
        let (statuses, status) = mpsc::channel();
        let (send, events) = mpsc::sync_channel(16);
        let thread = thread::Builder::new()
            .name("rustify-hotkeys".into())
            .spawn(move || {
                let mut msg = MSG::default();
                // Ensure that the worker has its own Win32 message queue.
                let _ = unsafe { PeekMessageW(&mut msg, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) };
                let reg = Registration::new(Native, config);
                let _ = statuses.send(reg.status);
                if let Some(wake) = &wake {
                    wake();
                }
                if !reg.status.contains(&Status::Registered) {
                    return;
                }
                // Poll only messages from RegisterHotKey. Bounded polling gives
                // stop priority and shuts down even when there is no key activity.
                loop {
                    if !matches!(
                        stop_rx.recv_timeout(Duration::from_millis(32)),
                        Err(mpsc::RecvTimeoutError::Timeout)
                    ) {
                        break;
                    }
                    let mut queued = false;
                    for _ in 0..32 {
                        if !unsafe { PeekMessageW(&mut msg, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) }
                            .as_bool()
                        {
                            break;
                        }
                        if msg.message != WM_HOTKEY {
                            continue;
                        }
                        let l = msg.lParam.0 as u32;
                        if let Some(action) = reg.action(msg.wParam.0, l & 0xffff, l >> 16) {
                            queued |= send.try_send(action).is_ok();
                        }
                    }
                    if queued {
                        if let Some(wake) = &wake {
                            wake();
                        }
                    }
                }
                // reg drops on the owning thread, even on early return.
            })?;
        Ok(Self {
            stop,
            status,
            events,
            thread: Some(thread),
        })
    }

    pub(super) fn status(&self) -> Option<[Status; COUNT]> {
        self.status.try_recv().ok()
    }

    pub(super) fn actions(&self) -> Vec<Action> {
        self.events.try_iter().take(16).collect()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
