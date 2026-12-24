//! The home screen goes dark when nobody has pressed anything for a while.
//! Only a faint clock stays, and it moves every minute, so nothing burns into
//! the screen and the PC has less to draw.

use chrono::Timelike;
use eframe::egui::Align2;
use std::time::Duration;
use tv_ui::canvas::Canvas;
use tv_ui::theme::{self, Weight};

/// The home screen is drawn at least once a minute. A longer gap means that
/// the PC slept, as the window's clock goes on meanwhile.
const SLEPT: f64 = 90.0;

/// Since when nothing has happened, in seconds of the window's clock.
#[derive(Debug, Default)]
pub struct Idle {
    since: f64,
    dark: bool,
    /// The last frame.
    seen: f64,
}

impl Idle {
    /// Call it in every frame. True when the PC has slept since the last one:
    /// whoever woke it up wants to see something, so the light is on.
    pub fn slept(&mut self, now: f64) -> bool {
        let slept = now - std::mem::replace(&mut self.seen, now) > SLEPT;
        if slept {
            self.touch(now);
        }
        slept
    }

    /// Something was pressed, or something else than the home screen shows.
    /// True when that only turns the light on: the press means nothing more.
    pub fn touch(&mut self, now: f64) -> bool {
        self.since = now;
        std::mem::take(&mut self.dark)
    }

    /// The home screen shows. It goes dark after so many seconds, or never.
    pub fn look(&mut self, now: f64, after: Option<f64>) {
        self.dark = after.is_some_and(|after| now - self.since >= after);
    }

    /// Draw the dark over the home screen. True when it hides everything
    /// under it.
    pub fn draw(&self, c: &Canvas) -> bool {
        // Slowly into the dark, and quickly out of it.
        let (target, pace) = if self.dark { (1.0, 1.6) } else { (0.0, 0.25) };
        let (k, _) = c.spring("idle", target, pace, 1.0);
        let k = k.clamp(0.0, 1.0);
        if k < 0.005 {
            return false;
        }
        let alpha = |full: f32| (full * k).round() as u8;
        // A little over the edges, for screens where they fall between pixels.
        let all = c.r(-2.0, -2.0, 1284.0, 724.0);
        c.fill(all, 0.0, theme::rgba(theme::BLACK, alpha(255.0)));
        let time = chrono::Local::now();
        let (x, y) = place(time.hour() * 60 + time.minute());
        c.text(
            x,
            y,
            Align2::CENTER_CENTER,
            &time.format("%H:%M").to_string(),
            40.0,
            theme::rgba(theme::INK, alpha(80.0)),
            Weight::Medium,
        );
        let next = 60 - time.second().min(59);
        c.ctx
            .request_repaint_after(Duration::from_secs(next.into()));
        k > 0.995
    }
}

/// Where the clock is in this minute of the day. It jumps far enough to
/// leave its last place.
fn place(minute: u32) -> (f32, f32) {
    let step = |by: u32, room: u32| (minute * by % room) as f32;
    (140.0 + step(397, 1000), 110.0 + step(211, 500))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_dark_after_a_while_and_the_first_press_only_wakes_it() {
        let mut idle = Idle::default();
        let after = Some(300.0);
        assert!(!idle.touch(10.0));
        idle.look(309.0, after);
        assert!(!idle.dark);
        idle.look(310.0, after);
        assert!(idle.dark);
        assert!(idle.touch(400.0));
        assert!(!idle.touch(401.0), "the second press counts");
        idle.look(700.0, after);
        assert!(!idle.dark);
        idle.look(9000.0, None);
        assert!(!idle.dark, "turned off");
    }

    #[test]
    fn the_light_is_on_after_sleep() {
        let mut idle = Idle::default();
        assert!(!idle.slept(1.0));
        idle.look(400.0, Some(300.0));
        assert!(idle.dark);
        assert!(!idle.slept(61.0), "the dark draws once a minute");
        assert!(idle.slept(30_000.0));
        idle.look(30_000.0, Some(300.0));
        assert!(!idle.dark && !idle.touch(30_001.0));
    }

    #[test]
    fn the_clock_moves_away_every_minute_and_stays_on_the_screen() {
        for minute in 0..24 * 60 {
            let ((x, y), (a, b)) = (place(minute), place(minute + 1));
            assert!((80.0..1200.0).contains(&x) && (60.0..660.0).contains(&y));
            assert!((x - a).abs() > 120.0 || (y - b).abs() > 50.0, "{minute}");
        }
    }
}
