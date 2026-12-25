//! What the shell needs from YouTube, Jellyfin and Moonlight.

use eframe::egui;
use tv_input::{Action, osk::Osk};
use tv_ui::canvas::Canvas;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Stay,
    /// Back to the home screen. The section keeps its state, so opening it
    /// again shows the same tile.
    Leave,
    /// The section wants the screen, for a video that a phone picked. The
    /// shell answers with `open` or `refuse`. Only from `update`.
    Show,
}

pub trait Section {
    /// The section comes on screen.
    fn open(&mut self, _ctx: &egui::Context) {}

    /// Another section plays something: no screen for this one now.
    fn refuse(&mut self) {}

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

    /// That keyboard, for a phone that types into it.
    fn keyboard(&mut self) -> Option<&mut Osk> {
        None
    }

    /// Play a video of YouTube from `start` seconds on, instead of what plays
    /// here. The section asks for the screen with [`Flow::Show`]. False when
    /// this is not the section for it.
    fn play_video(&mut self, _id: &str, _start: f64) -> bool {
        false
    }

    /// A video or a game covers the app. The section gets every button then,
    /// `Home` included.
    fn playing(&self) -> bool {
        false
    }
}
