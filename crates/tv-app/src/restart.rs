//! Starts the app again when it cannot draw any more.
//!
//! A new graphics driver, or a driver that did not survive sleep, takes the
//! graphics card away from every program. The window library cannot get it
//! back: it panics, or the picture stands still for good. A new start can.
//! The same goes for any other panic of the window's thread. Nobody at a TV
//! wants to look for the icon on the desktop.

use eframe::egui;
use eframe::egui_wgpu::RenderState;
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tv_platform::{process, windows};

/// Set to `glow` for OpenGL, or to `wgpu` for whatever wgpu finds. Without it,
/// wgpu runs first, with Vulkan only.
pub const RENDERER: &str = "BEAVERTV_RENDERER";
/// Followed by the number of the process that this one replaces.
const AFTER: &str = "--after";
/// The old process ends right after it has started the new one.
const OLD_ENDS: Duration = Duration::from_secs(10);
/// When it stops again this soon, something else has to change.
const SOON: Duration = Duration::from_secs(60);

static LOST: AtomicBool = AtomicBool::new(false);
static CLOSING: AtomicBool = AtomicBool::new(false);
static STARTED: OnceLock<Instant> = OnceLock::new();

/// Wait for the process that this one replaces, if there is one, and start
/// again after a panic. Call it on the window's thread, before the check that
/// the app runs only once.
pub fn prepare() {
    let _ = STARTED.set(Instant::now());
    if let Some(old) = replaced() {
        process::wait_for(old, OLD_ENDS);
    }
    let own = std::thread::current().id();
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        usual(panic);
        if std::thread::current().id() == own && !CLOSING.load(Ordering::Relaxed) {
            now();
        }
    }));
}

/// The user closes the app. A graphics driver that fails while the window goes
/// away must not bring it back, also because an installer may wait for it.
pub fn closing() {
    CLOSING.store(true, Ordering::Relaxed);
}

fn replaced() -> Option<u32> {
    let mut args = std::env::args().skip_while(|a| a != AFTER);
    args.nth(1)?.parse().ok()
}

/// Notice when the graphics card goes away.
pub fn watch(gpu: &RenderState, ctx: &egui::Context) {
    let ctx = ctx.clone();
    gpu.device.set_device_lost_callback(move |reason, why| {
        tv_platform::log!("the graphics card is gone ({reason:?}): {why}");
        LOST.store(true, Ordering::Relaxed);
        ctx.request_repaint();
    });
}

/// Start the app again if it cannot draw. Does not return then. Not while a
/// video or a game plays: those draw by themselves.
pub fn if_needed() {
    if LOST.load(Ordering::Relaxed) {
        now();
    }
}

fn now() -> ! {
    let soon = STARTED.get().is_some_and(|s| s.elapsed() < SOON);
    let glow = std::env::var(RENDERER).is_ok_and(|r| r == "glow");
    let started = match (soon && replaced().is_some(), glow) {
        (false, _) => again(None),
        (true, false) => again(Some("glow")),
        (true, true) => Err(std::io::Error::other("it keeps stopping")),
    };
    if let Err(e) = started {
        tv_platform::log!("the app does not start again: {e}");
        windows::show_error(
            "BeaverTV",
            "BeaverTV stopped working. A newer graphics driver may help.",
        );
        std::process::exit(1);
    }
    std::process::exit(0)
}

/// Start a new process in the place of this one, which has to end now.
pub fn again(renderer: Option<&str>) -> std::io::Result<()> {
    let mut command = Command::new(std::env::current_exe()?);
    command.args([AFTER, &std::process::id().to_string()]);
    if let Some(renderer) = renderer {
        command.env(RENDERER, renderer);
    }
    let new = command.spawn()?;
    windows::allow_front(new.id());
    tv_platform::log!("the app starts again ({})", renderer.unwrap_or("as before"));
    Ok(())
}
