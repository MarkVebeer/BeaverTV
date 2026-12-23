//! A running Moonlight: start it, and end it with the Home button.
//!
//! Moonlight is its own program with its own window in front of ours, and it
//! sends the keys to the other PC. So Home comes from a keyboard hook. It
//! brings our window back at once, and the stream ends behind it.

use crate::playback::Exit;
use eframe::egui;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tv_platform::home_hook::HomeHook;
use tv_platform::windows;

/// The class of the window with the picture. Moonlight's menus have another.
const PICTURE: &str = "SDL_app";
const LOOK_EVERY: Duration = Duration::from_millis(50);
/// Ask again after this long: the picture's window can close to a menu.
const ASK_AGAIN: Duration = Duration::from_millis(500);
/// Then Moonlight hangs, and is stopped the hard way.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Shared {
    /// The user pressed Home.
    home: AtomicBool,
    /// End it, for whatever reason.
    stop: AtomicBool,
    /// The picture is on screen.
    showing: AtomicBool,
    /// It has been.
    shown: AtomicBool,
    exit: OnceLock<Exit>,
}

pub struct Stream {
    shared: Arc<Shared>,
}

impl Stream {
    /// Run Moonlight. `window` is the app's own (its `HWND`).
    pub fn start(ctx: &egui::Context, window: isize, command: Command) -> Self {
        let shared = Arc::new(Shared::default());
        let (ctx, for_worker) = (ctx.clone(), shared.clone());
        std::thread::spawn(move || {
            let exit = run(&for_worker, window, command, &ctx);
            let _ = for_worker.exit.set(exit);
            ctx.request_repaint();
        });
        Self { shared }
    }

    /// End it and go to the home screen.
    pub fn home(&self) {
        self.shared.home.store(true, Ordering::SeqCst);
        self.stop();
    }

    /// End it and stay where it was started.
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::SeqCst);
    }

    pub fn home_pressed(&self) -> bool {
        self.shared.home.load(Ordering::SeqCst)
    }

    pub fn showing(&self) -> bool {
        self.shared.showing.load(Ordering::SeqCst)
    }

    /// Moonlight gave up by itself before there was a picture.
    pub fn never_came(&self) -> bool {
        let is = |flag: &AtomicBool| flag.load(Ordering::SeqCst);
        !is(&self.shared.shown) && !is(&self.shared.stop)
    }

    /// How it ended, once Moonlight is gone.
    pub fn exit(&self) -> Option<&Exit> {
        self.shared.exit.get()
    }
}

fn run(shared: &Arc<Shared>, window: isize, mut command: Command, ctx: &egui::Context) -> Exit {
    // The hook wakes this thread, so Home does not wait for the next look.
    let hook = {
        let (shared, ctx) = (shared.clone(), ctx.clone());
        let worker = std::thread::current();
        HomeHook::new(move || {
            shared.home.store(true, Ordering::SeqCst);
            shared.stop.store(true, Ordering::SeqCst);
            worker.unpark();
            ctx.request_repaint();
        })
    };
    // Without Home the user could not get back.
    let _hook = match hook {
        Ok(hook) => hook,
        Err(e) => return Exit::Failed(format!("The Home button does not work ({e})")),
    };
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(e) => return Exit::Failed(format!("Moonlight did not start ({e})")),
    };
    windows::allow_front(child.id());
    let end = wait(shared, window, &mut child, ctx);
    windows::bring_to_front(window);
    match end {
        _ if shared.home.load(Ordering::SeqCst) => Exit::Home,
        Err(e) => Exit::Failed(format!("Lost track of Moonlight ({e})")),
        Ok(()) => Exit::Back,
    }
}

/// Until Moonlight is gone.
fn wait(
    shared: &Shared,
    window: isize,
    child: &mut Child,
    ctx: &egui::Context,
) -> std::io::Result<()> {
    let mut stopping: Option<Instant> = None;
    let mut asked: Option<Instant> = None;
    while child.try_wait()?.is_none() {
        let open = windows::of_process(child.id());
        if shared.stop.load(Ordering::SeqCst) {
            let since = *stopping.get_or_insert_with(|| {
                windows::bring_to_front(window);
                Instant::now()
            });
            if since.elapsed() > PATIENCE {
                child.kill()?;
                child.wait()?;
                break;
            }
            if asked.is_none_or(|at| at.elapsed() > ASK_AGAIN) {
                open.iter().for_each(windows::Window::close);
                // Before its first window there is nothing to ask.
                asked = (!open.is_empty()).then(Instant::now);
            }
        }
        let showing = open.iter().any(|w| w.class == PICTURE);
        if showing {
            shared.shown.store(true, Ordering::SeqCst);
        }
        if shared.showing.swap(showing, Ordering::SeqCst) != showing {
            ctx.request_repaint();
        }
        std::thread::park_timeout(LOOK_EVERY);
    }
    Ok(())
}
