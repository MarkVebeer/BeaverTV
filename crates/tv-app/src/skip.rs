//! Skipping parts of a video: SponsorBlock's segments and Jellyfin's intros.
//!
//! [`Skipper`] follows the position and says when to jump, and when to offer
//! it. The offer is drawn by `assets/player-extras.lua`.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Jump over a part by itself.
    #[default]
    Auto,
    /// Show a button and wait for OK.
    Manual,
}

impl Mode {
    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Manual => "manual",
        }
    }

    pub fn from_key(key: &str) -> Self {
        if key == "manual" {
            Self::Manual
        } else {
            Self::Auto
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto skip",
            Self::Manual => "Manual skip",
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::Auto => Self::Manual,
            Self::Manual => Self::Auto,
        }
    }
}

/// Seconds from the start.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub start: f64,
    pub end: f64,
    /// "Sponsor", "Intro".
    pub name: String,
    /// Never skipped without asking.
    pub ask: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Jump {
        to: f64,
        name: String,
    },
    /// Show the button with this text.
    Offer(String),
    /// Take the button away.
    Withdraw,
}

/// A rest shorter than this is not worth a jump.
const REST: f64 = 0.5;
/// Parts this close together are skipped in one go.
const GAP: f64 = 0.5;

/// The parts of one video.
#[derive(Debug, Default)]
pub struct Skipper {
    mode: Mode,
    parts: Vec<Part>,
    /// Skipped already. When the viewer goes back into one of these, they
    /// want to see it, so it is only offered.
    done: Vec<usize>,
    offered: Option<usize>,
}

impl Skipper {
    pub fn new(mode: Mode, mut parts: Vec<Part>) -> Self {
        parts.retain(|p| p.start >= 0.0 && p.end > p.start + REST);
        parts.sort_by(|a, b| a.start.total_cmp(&b.start));
        Self {
            mode,
            parts,
            ..Self::default()
        }
    }

    /// One more part, found out about later.
    pub fn add(&mut self, part: Part) {
        self.parts.push(part);
    }

    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// The video was loaded again: its button is gone.
    pub fn reloaded(&mut self) {
        self.offered = None;
    }

    /// The video plays from its start again.
    pub fn restarted(&mut self) {
        self.done.clear();
    }

    /// Call while the video plays and does not jump.
    pub fn look(&mut self, pos: f64, duration: Option<f64>) -> Option<Step> {
        let here = |p: &Part| pos >= p.start && pos < p.end - REST;
        // The end of the video cannot be skipped by itself: what comes after
        // it has its own rules.
        let last = |p: &Part| duration.is_some_and(|d| p.end >= d - 1.0);
        let auto = |i: &usize| {
            let p = &self.parts[*i];
            self.mode == Mode::Auto && !p.ask && !last(p) && !self.done.contains(i)
        };
        let now: Vec<usize> = (0..self.parts.len())
            .filter(|i| here(&self.parts[*i]))
            .collect();
        if let Some(i) = now.iter().copied().find(auto) {
            return Some(self.jump(i, duration));
        }
        let offer = now
            .into_iter()
            .find(|i| self.mode == Mode::Manual || self.parts[*i].ask || self.done.contains(i));
        if offer == self.offered {
            return None;
        }
        self.offered = offer;
        Some(offer.map_or(Step::Withdraw, |i| {
            Step::Offer(format!("Skip {}", self.parts[i].name.to_lowercase()))
        }))
    }

    /// The viewer pressed the button.
    pub fn accept(&mut self, duration: Option<f64>) -> Option<Step> {
        self.offered.map(|i| self.jump(i, duration))
    }

    fn jump(&mut self, i: usize, duration: Option<f64>) -> Step {
        self.offered = None;
        self.done.push(i);
        let mut to = self.parts[i].end;
        for (j, p) in self.parts.iter().enumerate().skip(i + 1) {
            if p.start <= to + GAP && p.end > to && !p.ask {
                to = p.end;
                self.done.push(j);
            }
        }
        // A jump past the end would be no jump.
        if let Some(d) = duration {
            to = to.min(d - 0.3);
        }
        Step::Jump {
            to,
            name: self.parts[i].name.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(start: f64, end: f64, name: &str) -> Part {
        Part {
            start,
            end,
            name: name.into(),
            ask: false,
        }
    }

    fn jump(to: f64, name: &str) -> Option<Step> {
        Some(Step::Jump {
            to,
            name: name.into(),
        })
    }

    const LONG: Option<f64> = Some(600.0);

    #[test]
    fn auto_jumps_once_and_then_offers() {
        let mut s = Skipper::new(Mode::Auto, vec![part(10.0, 40.0, "Sponsor")]);
        assert_eq!(s.look(9.9, LONG), None);
        assert_eq!(s.look(10.1, LONG), jump(40.0, "Sponsor"));
        assert_eq!(s.look(40.0, LONG), None);
        // Back into it: the viewer wants to see it.
        assert_eq!(s.look(20.0, LONG), Some(Step::Offer("Skip sponsor".into())));
        assert_eq!(s.look(21.0, LONG), None);
        assert_eq!(s.look(41.0, LONG), Some(Step::Withdraw));
        s.restarted();
        assert_eq!(s.look(10.0, LONG), jump(40.0, "Sponsor"));
    }

    #[test]
    fn manual_waits_for_the_button() {
        let mut s = Skipper::new(Mode::Manual, vec![part(0.0, 90.0, "Intro")]);
        assert_eq!(s.accept(LONG), None);
        assert_eq!(s.look(0.0, LONG), Some(Step::Offer("Skip intro".into())));
        // The control bar forgot it with the reload.
        s.reloaded();
        assert_eq!(s.look(1.0, LONG), Some(Step::Offer("Skip intro".into())));
        assert_eq!(s.accept(LONG), jump(90.0, "Intro"));
        assert_eq!(s.accept(LONG), None);
        assert_eq!(s.look(90.0, LONG), None);
    }

    #[test]
    fn neighbours_are_one_jump() {
        let parts = vec![
            part(30.2, 50.0, "Intro"),
            part(10.0, 30.0, "Sponsor"),
            part(60.0, 70.0, "Intro"),
        ];
        let mut s = Skipper::new(Mode::Auto, parts);
        assert_eq!(s.look(11.0, LONG), jump(50.0, "Sponsor"));
        assert_eq!(s.look(61.0, LONG), jump(70.0, "Intro"));
    }

    #[test]
    fn the_end_is_left_alone_unless_asked() {
        let end = || vec![part(580.0, 600.0, "Outro"), part(5.0, 5.2, "Hook")];
        let mut auto = Skipper::new(Mode::Auto, end());
        assert_eq!(auto.parts().len(), 1);
        assert_eq!(auto.look(585.0, LONG), None);
        let mut manual = Skipper::new(Mode::Manual, end());
        assert!(manual.look(585.0, LONG).is_some());
        assert_eq!(manual.accept(LONG), jump(599.7, "Outro"));
        let mut credits = end();
        credits[0].ask = true;
        let mut s = Skipper::new(Mode::Auto, credits);
        assert_eq!(s.look(585.0, LONG), Some(Step::Offer("Skip outro".into())));
    }
}
