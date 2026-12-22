//! TV client: one full-screen window, driven by a remote or a controller.

#![windows_subsystem = "windows"]

mod keys;
mod motion;
mod nav;
mod pad;
// Used by the YouTube and Jellyfin sections, which are on their way.
#[allow(dead_code)]
mod playback;
mod sample;
mod theme;
mod ui;

use eframe::egui;
use nav::Nav;
use std::sync::mpsc::Receiver;
use std::time::Duration;
use tv_input::{InputEvent, InputMapper};

const TITLE: &str = "TV kliens";
/// Set to `glow` for OpenGL or `wgpu`. Without it, wgpu runs first.
const RENDERER: &str = "TV_KLIENS_RENDERER";

struct App {
    nav: Nav,
    view: ui::View,
    mapper: InputMapper,
    pads: Receiver<InputEvent>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::setup(&cc.egui_ctx);
        let nav = Nav::new(sample::rows);
        Self {
            view: ui::View::new(&nav, 0.0),
            nav,
            mapper: InputMapper::new(),
            pads: pad::listen(cc.egui_ctx.clone()),
        }
    }

    fn input(&mut self, ctx: &egui::Context, now: f64) {
        let mut events = keys::collect(ctx);
        events.extend(self.pads.try_iter());
        if !ctx.input(|i| i.focused) {
            // Another program is in front, for example a game in Moonlight.
            self.mapper.reset();
            return;
        }
        for action in self.mapper.map(&events, now) {
            self.nav.handle(action);
        }
        if let Some(at) = self.mapper.next_deadline() {
            ctx.request_repaint_after(Duration::from_secs_f64((at - now).max(0.0)));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        self.input(&ctx, now);
        // No mouse anywhere.
        ctx.set_cursor_icon(egui::CursorIcon::None);
        if self.view.draw(ui, &self.nav, now) {
            ctx.request_repaint();
        }
    }
}

fn main() -> eframe::Result {
    let chosen = std::env::var(RENDERER).ok();
    let renderer = match chosen.as_deref() {
        Some("glow") => eframe::Renderer::Glow,
        _ => eframe::Renderer::Wgpu,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_decorations(false)
            .with_fullscreen(true),
        renderer,
        ..Default::default()
    };
    let result = eframe::run_native(TITLE, options, Box::new(|cc| Ok(Box::new(App::new(cc)))));
    if let Err(e) = &result
        && chosen.is_none()
    {
        // The event loop cannot start twice in one process.
        eprintln!("tv-kliens: wgpu failed ({e}), trying OpenGL");
        if let Ok(exe) = std::env::current_exe()
            && std::process::Command::new(exe)
                .env(RENDERER, "glow")
                .spawn()
                .is_ok()
        {
            return Ok(());
        }
    }
    result
}
