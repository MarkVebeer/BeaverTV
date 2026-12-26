//! The quick menu: tiles for what is changed often, and the power of the PC.
//! It slides in from the right, over the home screen.

use super::{Menu, Place, Row, Task, VERSION, draw_question};
use eframe::egui::Align2;
use tv_input::Action;
use tv_ui::canvas::Canvas;
use tv_ui::theme::{self, Weight};
use tv_ui::widgets;

const WIDTH: f32 = 440.0;
const GAP: f32 = 12.0;
const TILE_H: f32 = 122.0;

/// Two columns of tiles, then the row about power. Exit is last: an accidental
/// OK must not end the app.
pub(super) const SPOTS: [Row; 9] = [
    Row::Upscaling,
    Row::MatchRate,
    Row::Passthrough,
    Row::Dim,
    Row::Remote,
    Row::Settings,
    Row::Sleep,
    Row::ShutDown,
    Row::Exit,
];
/// The first spot of the row about power.
const POWER: usize = 6;

/// The spot that `action` leads to. It stops at the edges.
fn step(at: usize, action: Action) -> usize {
    match (action, at) {
        (Action::Left, 1 | 3 | 5 | 7 | 8) => at - 1,
        (Action::Right, 0 | 2 | 4 | 6 | 7) => at + 1,
        // Between two tiles and three buttons: the one that is nearest.
        (Action::Up, 8) => 5,
        (Action::Up, POWER..) => 4,
        (Action::Up, 2..) => at - 2,
        (Action::Down, 0..4) => at + 2,
        (Action::Down, 4) => POWER,
        (Action::Down, 5) => 8,
        _ => at,
    }
}

impl Menu {
    pub(super) fn press_quick(&mut self, action: Action) -> Option<Task> {
        match action {
            Action::Back | Action::Home | Action::Options => self.close(),
            Action::Ok => return self.choose(SPOTS[self.spot]),
            _ => self.spot = step(self.spot, action),
        }
        None
    }

    /// Over the whole page, also while it slides away.
    pub fn draw(&self, c: &Canvas) {
        let open = self.place == Place::Quick;
        let (k, _) = c.spring("menu", if open { 1.0 } else { 0.0 }, 0.36, 1.0);
        let k = k.clamp(0.0, 1.0);
        if k < 0.01 {
            return;
        }
        c.opacity(k).scrim();
        let x = 1280.0 - 24.0 - WIDTH;
        let panel = c.translated((WIDTH + 48.0) * (1.0 - k), 0.0);
        panel.sheet(panel.r(x, 24.0, WIDTH, 672.0), 30.0);
        self.draw_panel(&panel, x + 24.0);
        if let Some(sure) = self.asking {
            draw_question(c, sure);
        }
    }

    fn draw_panel(&self, c: &Canvas, x: f32) {
        let width = WIDTH - 48.0;
        widgets::title(c, x + 4.0, 40.0, "Menu", 27.0);
        c.text(
            x + width - 4.0,
            58.0,
            Align2::RIGHT_CENTER,
            &format!("BeaverTV {VERSION}"),
            14.0,
            theme::text3(),
            Weight::Medium,
        );
        widgets::section(c, x + 4.0, 512.0, "Power");
        for (i, row) in SPOTS.into_iter().enumerate() {
            let focused = self.place == Place::Quick && self.asking.is_none() && i == self.spot;
            let t = c.anim(("menu-spot", i), if focused { 1.0 } else { 0.0 });
            if i < POWER {
                let w = (width - GAP) / 2.0;
                let left = x + (i % 2) as f32 * (w + GAP);
                let top = 94.0 + (i / 2) as f32 * (TILE_H + GAP);
                self.draw_tile(c, left, top, w, row, t);
            } else {
                let w = (width - 2.0 * GAP) / 3.0;
                let left = x + (i - POWER) as f32 * (w + GAP);
                self.draw_power(c, left, w, row, t);
            }
        }
        let (text, color) = match &self.error {
            Some(error) => (error.as_str(), theme::rgb(theme::DANGER)),
            None => ("Back closes the menu", theme::text3()),
        };
        c.text(
            x + 4.0,
            660.0,
            Align2::LEFT_CENTER,
            &c.fit(text, width - 8.0, 14.0, Weight::Medium),
            14.0,
            color,
            Weight::Medium,
        );
    }

    fn draw_tile(&self, c: &Canvas, x: f32, y: f32, w: f32, row: Row, t: f32) {
        let face = self.face(row);
        let rect = c.r(x, y, w, TILE_H);
        widgets::quick_tile(c, rect, face.icon, face.title, &face.value, face.on, t);
        if row == Row::Settings && self.has_update() {
            widgets::notice_dot(c, x + w - 24.0, y + 24.0);
        }
    }

    fn draw_power(&self, c: &Canvas, x: f32, w: f32, row: Row, t: f32) {
        let face = self.face(row);
        let rect = c.r(x, 528.0, w, 100.0);
        widgets::quick_pane(c, rect, false, t);
        widgets::icon_badge(c, x + w / 2.0, 567.0, 19.0, face.icon, false, t);
        c.text(
            x + w / 2.0,
            606.0,
            Align2::CENTER_CENTER,
            face.title,
            15.0,
            widgets::mix(theme::text2(), theme::text(), t),
            Weight::Medium,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    #[test]
    fn the_selection_goes_to_the_nearest_spot_and_stops_at_the_edges() {
        let walk = |from, actions: &[Action]| actions.iter().fold(from, |at, a| step(at, *a));
        assert_eq!(walk(0, &[Up]), 0);
        assert_eq!(walk(0, &[Left]), 0);
        assert_eq!(walk(0, &[Right, Right]), 1);
        // The next line does not begin where this one ends.
        assert_eq!(walk(1, &[Right]), 1);
        assert_eq!(walk(2, &[Left]), 2);
        assert_eq!(walk(5, &[Right]), 5);
        assert_eq!(walk(6, &[Left]), 6);
        assert_eq!(walk(0, &[Down, Down, Down, Down]), 6);
        assert_eq!(walk(1, &[Down, Down, Down, Down]), 8);
        assert_eq!(walk(8, &[Right]), 8);
        assert_eq!([6, 7, 8].map(|at| step(at, Up)), [4, 4, 5]);
        assert_eq!(walk(5, &[Up, Up, Up]), 1);
    }

    #[test]
    fn every_spot_can_be_reached() {
        let mut seen = vec![0];
        let mut next = 0;
        while let Some(at) = seen.get(next).copied() {
            next += 1;
            for action in [Up, Down, Left, Right] {
                let to = step(at, action);
                if !seen.contains(&to) {
                    seen.push(to);
                }
            }
        }
        assert_eq!(seen.len(), SPOTS.len());
    }
}
