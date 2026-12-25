// Isolated synthetic test of the rust-glass Win32 host. Not a Rustify client.
use rust_glass::prelude::*;
use rust_glass::{
    context::HostCommand,
    winit::{
        dpi::PhysicalSize,
        raw_window_handle::{HasWindowHandle, RawWindowHandle},
        window::Window as NativeWindow,
    },
};
use std::{
    sync::{Arc, atomic::{AtomicBool, Ordering}},
    time::Duration,
};
struct Smoke {
    window: Option<Arc<NativeWindow>>,
    target: Option<(u32, u32)>,
    requested_at: f64,
    passed: Arc<AtomicBool>,
}
impl App for Smoke {
    fn host_window(&mut self, window: Arc<NativeWindow>) { self.window = Some(window); }
    fn window_dropped(&mut self) { self.window = None; }
    fn update(&mut self, ctx: &mut Context, info: &FrameInfo) {
        let Some(w) = self.window.as_ref() else { return };
        let area = ctx.screen.shrink(16.0);
        let button = Panel::new("fixture-panel", area).show(ctx, |ui| {
            ui.heading("Synthetic UI fixture");
            ui.button("Synthetic button").rect
        });
        let now = w.inner_size();
        if w.is_visible() == Some(true) && info.last.ui_ms > 0. && self.target.is_none() {
            let target = if now.width > 600 && now.height > 420 {
                (now.width - 64, now.height - 48)
            } else {
                (now.width + 64, now.height + 48)
            };
            println!("NATIVE_RESIZE_REQUEST {}x{} -> {}x{}", now.width, now.height, target.0, target.1);
            self.target = Some(target);
            self.requested_at = ctx.time;
            let _ = w.request_inner_size(PhysicalSize::new(target.0, target.1));
        }
        if let Some((tw, th)) = self.target {
            if ctx.time - self.requested_at > 0.15
                && now.width.abs_diff(tw) <= 3
                && now.height.abs_diff(th) <= 3
                && w.is_visible() == Some(true)
            {
                assert!(matches!(w.window_handle().map(|h|h.as_raw()), Ok(RawWindowHandle::Win32(_))),
                        "not a native Win32 HWND");
                assert!((ctx.screen.width()*ctx.pixels_per_point-now.width as f32).abs() < 2.);
                assert!((ctx.screen.height()*ctx.pixels_per_point-now.height as f32).abs() < 2.);
                assert!(button.min.x >= area.min.x - 1. && button.min.y >= area.min.y - 1.
                        && button.max.x <= area.max.x + 1. && button.max.y <= area.max.y + 1.);
                println!("NATIVE_RESIZE_PASS {}x{} ppp={} graphics={}",
                         now.width, now.height, ctx.pixels_per_point, ctx.graphics);
                self.passed.store(true, Ordering::SeqCst);
                ctx.host_commands.push(HostCommand::Close);
                return;
            }
        }
        if ctx.time > 20. {
            eprintln!("NO_CONFIRMED_NATIVE_RESIZE");
            ctx.host_commands.push(HostCommand::Close);
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(30));
    }
}
fn main() -> Result<(), String> {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(45));
        eprintln!("NATIVE_EVENT_LOOP_TIMEOUT");
        std::process::exit(124);
    });
    let passed = Arc::new(AtomicBool::new(false));
    run(
        Options {
            title: "Isolated rust-glass QA".into(),
            size: (640.,420.),
            min_size: (200.,150.),
            visible: true, ..Default::default()
        },
        Smoke { window: None, target: None, requested_at: 0., passed: passed.clone() },
    )?;
    if passed.load(Ordering::SeqCst) { Ok(()) } else { Err("No confirmed native window/resize".into()) }
}
