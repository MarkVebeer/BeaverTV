//! TV client: one full-screen window, driven by a remote or a controller.
//!
//! `Window` turns input into actions. `Shell` decides where they go: the home
//! screen or the open section.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod browse;
mod cache;
mod farewell;
mod home;
mod idle;
mod jellyfin;
mod keys;
mod lists;
mod menu;
mod moonlight;
mod pad;
mod passthrough;
mod playback;
mod refresh;
mod remote;
mod restart;
mod section;
mod shell;
mod skip;
mod subtitles;
mod update;
mod upscaling;
mod youtube;

use eframe::egui;
use eframe::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
use idle::Idle;
use jellyfin::Jellyfin;
use moonlight::Moonlight;
use remote::Remote;
use shell::{App, Shell};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use tv_input::{InputEvent, InputMapper, RawKey, Source};
use tv_platform::{
    pointer,
    remote_keys::{self, RemoteKey},
    single::{self, Single},
};
use tv_ui::canvas::Canvas;
use tv_ui::{motion, theme};
use youtube::YouTube;

const TITLE: &str = "BeaverTV";
const ICON: &[u8] = include_bytes!("../../../assets/beavertv.png");

/// The home screen's tiles, from left to right. `window` is the app's own.
fn apps(ctx: &egui::Context, window: isize) -> Vec<App> {
    const RED: theme::Rgb = (239, 68, 68);
    const VIOLET: theme::Rgb = (124, 92, 255);
    vec![
        App {
            name: "YouTube",
            subtitle: "Videos without ads",
            icon: "youtube",
            tint: RED,
            section: Box::new(YouTube::new(ctx, RED)),
        },
        App {
            name: "Jellyfin",
            subtitle: "Films and series",
            icon: "jellyfin",
            tint: VIOLET,
            section: Box::new(Jellyfin::new(ctx, VIOLET)),
        },
        App {
            name: "Moonlight",
            subtitle: "Games from your PC",
            icon: "moonlight",
            tint: (14, 165, 233),
            section: Box::new(Moonlight::new(ctx, window)),
        },
    ]
}

struct Window {
    shell: Shell,
    mapper: InputMapper,
    /// Controllers and the buttons that the window library does not report.
    outside: Receiver<InputEvent>,
    idle: Idle,
    /// The dark hid the whole home screen in the last frame.
    hidden: bool,
}

impl Window {
    fn new(cc: &eframe::CreationContext<'_>, single: Arc<Single>) -> Self {
        theme::setup(&cc.egui_ctx);
        if let Some(gpu) = &cc.wgpu_render_state {
            let card = gpu.adapter.get_info();
            tv_platform::log!(
                "{} draws the app ({:?}, {:?})",
                card.name,
                card.backend,
                card.device_type
            );
            restart::watch(gpu, &cc.egui_ctx);
        } else {
            tv_platform::log!("OpenGL draws the app");
        }
        let (tx, outside) = channel();
        let mut own = 0;
        pad::listen(cc.egui_ctx.clone(), tx.clone());
        let phones = tx.clone();
        if let Ok(handle) = cc.window_handle()
            && let RawWindowHandle::Win32(window) = handle.as_raw()
        {
            own = window.hwnd.get();
            pointer::hide(own);
            tv_platform::windows::fill_screen(own);
            playback::set_window(own);
            let ctx = cc.egui_ctx.clone();
            single.watch(move || {
                tv_platform::windows::bring_to_front(own);
                ctx.request_repaint();
            });
            let ctx = cc.egui_ctx.clone();
            remote_keys::watch(own, move |key| {
                let source = Source::Key(match key {
                    RemoteKey::Home => RawKey::BrowserHome,
                    RemoteKey::Menu => RawKey::Menu,
                    _ => return playback::media_key(key),
                });
                let _ = tx.send(InputEvent::Press(source));
                let _ = tx.send(InputEvent::Release(source));
                ctx.request_repaint();
                true
            });
        }
        let remote = Remote::new(&cc.egui_ctx, own, phones);
        let mut shell = Shell::new(&cc.egui_ctx, apps(&cc.egui_ctx, own), remote);
        shell.start(&cc.egui_ctx);
        cache::keep_small();
        Self {
            shell,
            mapper: InputMapper::new(),
            outside,
            idle: Idle::default(),
            hidden: false,
        }
    }

    fn input(&mut self, ctx: &egui::Context, now: f64) {
        if self.idle.slept(now) {
            // What was held then is not held now.
            self.mapper.reset();
        }
        let mut events = keys::collect(ctx);
        events.extend(self.outside.try_iter());
        let active = ctx.input(|i| i.focused);
        if !active {
            // Another program is in front, for example a game in Moonlight.
            self.mapper.reset();
            self.idle.touch(now);
            return;
        }
        if !events.is_empty() {
            tv_platform::power::in_use();
        }
        let home = !self.shell.is_open();
        if (!home || !events.is_empty()) && self.idle.touch(now) && home {
            self.mapper.reset();
            return;
        }
        if home {
            self.idle.look(now, self.shell.menu().dim_after());
        }
        for action in self.mapper.map(&events, now, self.shell.text_mode()) {
            self.shell.handle(ctx, action);
        }
        if let Some(at) = self.mapper.next_deadline() {
            ctx.request_repaint_after(Duration::from_secs_f64((at - now).max(0.0)));
        }
    }

    fn draw(&mut self, ui: &egui::Ui, now: f64) {
        let c = Canvas::new(ui, 0);
        let open = self.shell.is_open();
        // The colour of the page glides along with the selection.
        let (r, g, b) = self.shell.current().tint;
        let glide = |id, v: u8| c.anim(("tint", id), f32::from(v)).round() as u8;
        let tint = (glide("r", r), glide("g", g), glide("b", b));
        theme::set_accent(tint);
        // The drifting light belongs to the home screen. Sections draw their
        // own pictures behind their content.
        c.background_at(Some(tint), !open && !self.hidden, now);
        let phones = self.shell.on_remote();
        let settings = self.shell.on_settings();
        let focus = self.shell.focus() * usize::from(open);
        let place = (open, phones, settings, focus);
        let enter = c.entrance("place", place, motion::PAGE);
        let content = c.translated(0.0, 14.0 * (1.0 - enter)).opacity(enter);
        match self.shell.open_section() {
            Some(section) => section.draw(&content, now),
            None if self.hidden => {}
            None if phones => remote::view::draw(&content, self.shell.remote(), now),
            None if settings => self.shell.menu().draw_settings(&content),
            None => home::draw(&content, &self.shell),
        }
        // Over the whole page, also while it glides away.
        if !self.hidden {
            self.shell.menu().draw(&c);
        }
        self.hidden = self.idle.draw(&c);
    }
}

impl eframe::App for Window {
    /// Black beside the 16:9 picture on a wider screen.
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }

    /// This also runs while the window is minimized, `ui` does not.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.shell.hear_phones(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        self.shell.update(&ctx);
        if !self.shell.playing() {
            restart::if_needed();
        }
        self.input(&ctx, now);
        self.shell.tell_phones();
        // `pointer::hide` does the work. Without this, the window library
        // would still set an arrow when the pointer comes in.
        ctx.set_cursor_icon(egui::CursorIcon::None);
        self.draw(ui, now);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        restart::closing();
    }
}

/// Puts Vulkan's errors into the log. wgpu itself only says "unexpected".
struct GraphicsErrors;

impl log::Log for GraphicsErrors {
    fn enabled(&self, about: &log::Metadata<'_>) -> bool {
        about.level() == log::Level::Error && about.target().starts_with("wgpu_hal::vulkan")
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            tv_platform::log!("{}", record.args());
        }
    }

    fn flush(&self) {}
}

/// Vulkan alone at first: loading DirectX 12 and OpenGL beside it takes over a
/// second and twice the memory. `all`: whatever the PC has. `WGPU_BACKEND`
/// chooses for a test.
fn graphics(all: bool) -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::{egui_wgpu, wgpu::Backends};
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    if !all {
        setup.instance_descriptor.backends = Backends::from_env().unwrap_or(Backends::VULKAN);
    }
    egui_wgpu::WgpuConfiguration {
        wgpu_setup: setup.into(),
        ..Default::default()
    }
}

fn main() -> eframe::Result {
    tv_platform::dirs::adopt_old();
    tv_platform::log::start();
    if log::set_logger(&GraphicsErrors).is_ok() {
        log::set_max_level(log::LevelFilter::Error);
    }
    // mpv asks this program for a video's streams (`youtube::links`).
    if let Some(code) = youtube::links::answer() {
        std::process::exit(code);
    }
    restart::prepare();
    let Some(single) = single::claim(TITLE) else {
        tv_platform::log!("the app runs already");
        return Ok(());
    };
    tv_platform::log!("version {} starts", env!("CARGO_PKG_VERSION"));
    let chosen = std::env::var(restart::RENDERER).ok();
    let renderer = match chosen.as_deref() {
        Some("glow") => eframe::Renderer::Glow,
        _ => eframe::Renderer::Wgpu,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_icon(eframe::icon_data::from_png_bytes(ICON).unwrap_or_default())
            .with_decorations(false)
            .with_fullscreen(true),
        renderer,
        wgpu_options: graphics(chosen.is_some()),
        ..Default::default()
    };
    let result = eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(Window::new(cc, single)))),
    );
    let next = match chosen.as_deref() {
        None => Some("wgpu"),
        Some("wgpu") => Some("glow"),
        Some(_) => None,
    };
    if let Err(e) = &result
        && next.is_some()
    {
        // The event loop cannot start twice in one process.
        tv_platform::log!("the graphics did not start: {e}");
        match restart::again(next) {
            Ok(()) => return Ok(()),
            Err(e) => tv_platform::log!("the app could not start again: {e}"),
        }
    }
    if let Err(e) = &result {
        tv_platform::log!("the window did not open: {e}");
        tv_platform::windows::show_error(
            TITLE,
            "The window could not be opened. A newer graphics driver may help.",
        );
    }
    result
}
