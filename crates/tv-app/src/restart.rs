//! Starts the app again when it cannot draw any more.
//!
//! A new graphics driver, or a driver that did not survive sleep, takes the
//! graphics card away from every program. The window library cannot get it
//! back, so the picture would stand still for good. A new start can.

use eframe::egui;
use eframe::egui_wgpu::RenderState;
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tv_platform::{process, windows};

/// Set to `glow` for OpenGL or `wgpu`. Without it, wgpu runs first.
pub const RENDERER: &str = "BEAVERTV_RENDERER";
/// Followed by the number of the process that this one replaces.
const AFTER: &str = "--after";
/// The old process ends right after it has started the new one.
const OLD_ENDS: Duration = Duration::from_secs(10);
/// A card that is lost again this soon is no good for drawing.
const SOON: Duration = Duration::from_secs(60);

static LOST: AtomicBool = AtomicBool::new(false);
static STARTED: OnceLock<Instant> = OnceLock::new();

/// Wait for the process that this one replaces, if there is one. Call it
/// before the check that the app runs only once.
pub fn wait_for_old() {
    let _ = STARTED.set(Instant::now());
    if let Some(old) = replaced() {
        process::wait_for(old, OLD_ENDS);
    }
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
    if !LOST.swap(false, Ordering::Relaxed) {
        return;
    }
    let soon = STARTED.get().is_some_and(|s| s.elapsed() < SOON);
    let renderer = (soon && replaced().is_some()).then_some("glow");
    match again(renderer) {
        Ok(()) => std::process::exit(0),
        Err(e) => {
            tv_platform::log!("the app could not start again: {e}");
            windows::show_error(
                "BeaverTV",
                "The graphics driver stopped. Please start BeaverTV again.",
            );
            std::process::exit(1);
        }
    }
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
