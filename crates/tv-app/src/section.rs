//! What the shell needs from YouTube, Jellyfin and Moonlight.

use eframe::egui;
use tv_input::Action;
use tv_ui::canvas::Canvas;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Stay,
    /// Back to the home screen. The section keeps its state, so opening it
    /// again shows the same tile.
    Leave,
}

pub trait Section {
    /// The section comes on screen.
    fn open(&mut self, _ctx: &egui::Context) {}

    /// React to one action. `Home` only arrives while [`Self::playing`];
    /// otherwise the shell handles it.
    fn handle(&mut self, ctx: &egui::Context, action: Action) -> Flow;

    /// Called every frame, on screen or not: take the results of background
    /// jobs and player events. A result that arrives must wake the window
    /// with `request_repaint`, as `tv_ui::jobs` does.
    fn update(&mut self, _ctx: &egui::Context) -> Flow {
        Flow::Stay
    }

    /// Draw the whole screen. `now` is in seconds.
    fn draw(&mut self, c: &Canvas, now: f64);

    /// An on-screen keyboard is open: a real keyboard types into it.
    fn text_mode(&self) -> bool {
        false
    }

    /// A video covers the app. The player window has the focus then, so the
    /// shell passes on controller buttons without it, `Home` included.
    fn playing(&self) -> bool {
        false
    }
}
