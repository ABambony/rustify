//! Windows notification-area icon with Spotify-style playback actions.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Toggle,
    Next,
    Previous,
}

pub fn next() -> Option<Command> {
    imp::next()
}

pub fn status(tip: &str, playing: bool) {
    imp::status(tip, playing)
}

pub fn enabled() -> bool {
    imp::enabled()
}

pub fn exiting() -> bool {
    imp::exiting()
}

pub fn request_quit(hwnd: isize) {
    imp::request_quit(hwnd)
}

pub fn shutdown() {
    imp::shutdown()
}

#[cfg(windows)]
pub fn init(window: std::sync::Arc<rust_glass::winit::window::Window>) {
    imp::init(window);
}

#[cfg(not(windows))]
pub fn init(_window: std::sync::Arc<rust_glass::winit::window::Window>) {
    imp::init();
}

#[cfg(not(windows))]
mod imp {
    use super::Command;

    pub fn init() {}
    pub fn next() -> Option<Command> {
        None
    }
    pub fn status(_tip: &str, _playing: bool) {}
    pub fn enabled() -> bool {
        false
    }
    pub fn exiting() -> bool {
        true
    }
    pub fn request_quit(_hwnd: isize) {}
    pub fn shutdown() {}
}

#[cfg(windows)]
mod imp {
    use super::Command;
    use rust_glass::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use rust_glass::winit::window::Window;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
            UI::{
                Shell::{
                    DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, Shell_NotifyIconW,
                    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                    NOTIFYICONDATAW,
                },
                WindowsAndMessaging::{
                    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos,
                    LoadIconW, PostMessageW, RegisterWindowMessageW,
                    SendMessageW, SetForegroundWindow, TrackPopupMenu, HICON,
                    ICON_SMALL, IDI_APPLICATION, MF_SEPARATOR, MF_STRING,
                    TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_CLOSE, WM_GETICON,
                    WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NCDESTROY, WM_NULL, WM_RBUTTONUP,
                },
            },
        },
    };

    const TRAY_ID: u32 = 1;
    const CALLBACK: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;
    const QUIT: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 2;
    const SUBCLASS_ID: usize = 2;

    static HWND_RAW: AtomicIsize = AtomicIsize::new(0);
    static HICON_RAW: AtomicIsize = AtomicIsize::new(0);
    static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
    static ACTIVE: AtomicBool = AtomicBool::new(false);
    static EXITING: AtomicBool = AtomicBool::new(false);
    static PLAYING: AtomicBool = AtomicBool::new(false);
    static TIP: Mutex<String> = Mutex::new(String::new());
    static QUEUE: Mutex<VecDeque<Command>> = Mutex::new(VecDeque::new());
    thread_local! {
        static WINDOW: RefCell<Option<Arc<Window>>> = const { RefCell::new(None) };
    }

    fn hwnd(raw: isize) -> HWND {
        HWND(raw as *mut std::ffi::c_void)
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn icon_data() -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW::default();
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd(HWND_RAW.load(Ordering::Relaxed));
        data.uID = TRAY_ID;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = CALLBACK;
        data.hIcon = HICON(HICON_RAW.load(Ordering::Relaxed) as *mut _);
        let tip = TIP.lock().map(|s| s.clone()).unwrap_or_default();
        let tip = if tip.is_empty() { "Rustify".to_owned() } else { tip };
        let mut units: Vec<u16> = tip.encode_utf16().take(127).collect();
        units.resize(128, 0);
        data.szTip.copy_from_slice(&units);
        data
    }

    fn add_icon() -> bool {
        if HWND_RAW.load(Ordering::Relaxed) == 0 {
            return false;
        }
        let data = icon_data();
        unsafe { Shell_NotifyIconW(NIM_ADD, &data).as_bool() }
    }

    fn show_window(_raw: isize) {
        let window = WINDOW.with(|slot| slot.borrow().clone());
        if let Some(window) = window {
            window.set_visible(true);
            window.set_minimized(false);
            window.focus_window();
            window.request_redraw();
        }
    }

    fn menu_separator(menu: windows::Win32::UI::WindowsAndMessaging::HMENU) {
        let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) };
    }

    fn menu_item(
        menu: windows::Win32::UI::WindowsAndMessaging::HMENU,
        id: usize,
        label: &str,
    ) {
        let text = wide(label);
        let _ = unsafe { AppendMenuW(menu, MF_STRING, id, PCWSTR(text.as_ptr())) };
    }

    fn popup(raw: isize) {
        let w = hwnd(raw);
        let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
            return;
        };
        menu_item(menu, 1, "Show Rustify");
        menu_separator(menu);
        menu_item(
            menu,
            2,
            if PLAYING.load(Ordering::Relaxed) {
                "Pause"
            } else {
                "Play"
            },
        );
        menu_item(menu, 3, "Next track");
        menu_item(menu, 4, "Previous track");
        menu_separator(menu);
        menu_item(menu, 5, "Quit Rustify");
        let mut point = POINT::default();
        let _ = unsafe { GetCursorPos(&mut point) };
        unsafe {
            let _ = SetForegroundWindow(w);
        }
        let command = unsafe {
            TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_BOTTOMALIGN,
                point.x,
                point.y,
                None,
                w,
                None,
            )
        };
        let _ = unsafe { DestroyMenu(menu) };
        let _ = unsafe { PostMessageW(Some(w), WM_NULL, WPARAM(0), LPARAM(0)) };
        match command.0 as usize {
            1 => show_window(raw),
            2 => push(Command::Toggle),
            3 => push(Command::Next),
            4 => push(Command::Previous),
            5 => quit(raw),
            _ => {}
        }
    }

    fn push(command: Command) {
        if let Ok(mut queue) = QUEUE.lock() {
            if queue.len() < 8 {
                queue.push_back(command);
            }
        }
    }

    fn quit(raw: isize) {
        EXITING.store(true, Ordering::Relaxed);
        let _ = unsafe { PostMessageW(Some(hwnd(raw)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }

    unsafe extern "system" fn tray_proc(
        window: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
        id: usize,
        _: usize,
    ) -> LRESULT {
        if msg == CALLBACK && wp.0 as u32 == TRAY_ID {
            match lp.0 as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => show_window(window.0 as isize),
                WM_RBUTTONUP => popup(window.0 as isize),
                _ => {}
            }
            return LRESULT(0);
        }
        if msg == QUIT {
            EXITING.store(true, Ordering::Relaxed);
            let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
            return LRESULT(0);
        }
        let taskbar = TASKBAR_CREATED.load(Ordering::Relaxed);
        if taskbar != 0 && msg == taskbar {
            add_icon();
            return LRESULT(0);
        }
        if msg == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(window, Some(tray_proc), id);
        }
        DefSubclassProc(window, msg, wp, lp)
    }

    pub fn init(window: Arc<Window>) {
        if ACTIVE.load(Ordering::Relaxed) {
            return;
        }
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return;
        };
        let hwnd = HWND(raw.hwnd.get() as _);
        let mut icon = HICON(
            unsafe {
                SendMessageW(
                    hwnd,
                    WM_GETICON,
                    Some(WPARAM(ICON_SMALL as usize)),
                    Some(LPARAM(0)),
                )
            }
            .0 as *mut _,
        );
        if icon.0.is_null() {
            icon = unsafe { LoadIconW(None, IDI_APPLICATION).unwrap_or(HICON::default()) };
        }
        HWND_RAW.store(hwnd.0 as isize, Ordering::Relaxed);
        HICON_RAW.store(icon.0 as isize, Ordering::Relaxed);
        let created = wide("TaskbarCreated");
        let message = unsafe { RegisterWindowMessageW(PCWSTR(created.as_ptr())) };
        TASKBAR_CREATED.store(message, Ordering::Relaxed);
        if add_icon() {
            let _ = unsafe { SetWindowSubclass(hwnd, Some(tray_proc), SUBCLASS_ID, 0) };
            WINDOW.with(|slot| *slot.borrow_mut() = Some(window));
            ACTIVE.store(true, Ordering::Relaxed);
        }
    }

    pub fn next() -> Option<Command> {
        QUEUE.lock().ok()?.pop_front()
    }

    pub fn status(tip: &str, playing: bool) {
        PLAYING.store(playing, Ordering::Relaxed);
        let changed = TIP
            .lock()
            .map(|mut current| {
                if *current == tip {
                    false
                } else {
                    *current = tip.to_owned();
                    true
                }
            })
            .unwrap_or(false);
        if changed && ACTIVE.load(Ordering::Relaxed) {
            let data = icon_data();
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
            }
        }
    }

    pub fn enabled() -> bool {
        ACTIVE.load(Ordering::Relaxed)
    }

    pub fn exiting() -> bool {
        EXITING.load(Ordering::Relaxed)
    }

    pub fn request_quit(raw: isize) {
        if raw != 0 {
            let _ = unsafe { PostMessageW(Some(hwnd(raw)), QUIT, WPARAM(0), LPARAM(0)) };
        }
    }

    pub fn shutdown() {
        if ACTIVE.swap(false, Ordering::Relaxed) {
            let data = icon_data();
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &data);
                let _ = RemoveWindowSubclass(hwnd(HWND_RAW.load(Ordering::Relaxed)), Some(tray_proc), SUBCLASS_ID);
            }
        }
    }
}
