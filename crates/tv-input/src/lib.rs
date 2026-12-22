//! Remote and controller input, and the on-screen keyboard ([`osk`]), shared
//! by every screen.
//!
//! Devices report [`InputEvent`]s. [`InputMapper`] turns them into
//! [`Action`]s. Screens only ever see actions, so a remote and a controller
//! behave the same everywhere.
//!
//! | Action                           | Remote / keyboard            | Controller (Xbox names)      |
//! |----------------------------------|------------------------------|------------------------------|
//! | `Up` / `Down` / `Left` / `Right` | arrow keys                   | D-pad, left stick            |
//! | `Ok`                             | Enter, Space, left click     | A                            |
//! | `OkLong`                         | the same, held for 0.6 s     | the same, held for 0.6 s     |
//! | `Back`                           | Escape, Backspace, Browser Back, right click | B            |
//! | `Home`                           | Home, Browser Home, Alt+Home | View, Xbox button            |
//! | `Options`                        | F2, menu key                 | Menu                         |
//!
//! An air mouse remote sends its OK as a left click and often its Back as a
//! right click. Pointer movement means nothing.
//!
//! In text mode, while an on-screen keyboard is open, a real keyboard types:
//! characters arrive as `Char`, Space types a space and Backspace is `Erase`.
//!
//! Rules:
//!
//! - One press is one step.
//! - A held arrow repeats at a fixed rate. The rate is ours, so the repeat
//!   settings of Windows and of the remote do not matter.
//! - A late frame never causes several steps at once.
//!
//! The long press model and the key table come from CatTube (MIT, see
//! `LICENSE-CatTube.txt`).

pub mod osk;

/// How long OK must be held to count as a long press, in seconds.
pub const LONG_PRESS_SECS: f64 = 0.6;
/// How long an arrow must be held before it starts to repeat, in seconds.
pub const REPEAT_DELAY_SECS: f64 = 0.4;
/// Time between two repeated steps, in seconds.
pub const REPEAT_INTERVAL_SECS: f64 = 0.11;

/// A keyboard key that the app reacts to. Remotes report themselves as keyboards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawKey {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Space,
    Escape,
    Backspace,
    BrowserBack,
    Home,
    BrowserHome,
    /// The menu key of keyboards.
    Menu,
    F2,
}

/// A mouse button, as sent by an air mouse remote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
}

/// A controller button that the app reacts to, by its place on the pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadButton {
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
    /// A on Xbox, Cross on PlayStation.
    South,
    /// B on Xbox, Circle on PlayStation.
    East,
    /// Menu on Xbox, Options on PlayStation.
    Start,
    /// View on Xbox, Create on PlayStation.
    Select,
    /// The Xbox or PS button. Windows may keep this one for itself.
    Guide,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

impl Direction {
    fn action(self) -> Action {
        match self {
            Self::Up => Action::Up,
            Self::Down => Action::Down,
            Self::Left => Action::Left,
            Self::Right => Action::Right,
        }
    }
}

/// What a physical control means, before timing is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Dir(Direction),
    Ok,
    Back,
    Home,
    Options,
}

impl From<RawKey> for Button {
    fn from(key: RawKey) -> Self {
        match key {
            RawKey::Up => Self::Dir(Direction::Up),
            RawKey::Down => Self::Dir(Direction::Down),
            RawKey::Left => Self::Dir(Direction::Left),
            RawKey::Right => Self::Dir(Direction::Right),
            RawKey::Enter | RawKey::Space => Self::Ok,
            RawKey::Escape | RawKey::Backspace | RawKey::BrowserBack => Self::Back,
            RawKey::Home | RawKey::BrowserHome => Self::Home,
            RawKey::F2 | RawKey::Menu => Self::Options,
        }
    }
}

impl From<MouseButton> for Button {
    fn from(button: MouseButton) -> Self {
        match button {
            MouseButton::Left => Self::Ok,
            MouseButton::Right => Self::Back,
        }
    }
}

impl From<PadButton> for Button {
    fn from(button: PadButton) -> Self {
        match button {
            PadButton::DPadUp => Self::Dir(Direction::Up),
            PadButton::DPadDown => Self::Dir(Direction::Down),
            PadButton::DPadLeft => Self::Dir(Direction::Left),
            PadButton::DPadRight => Self::Dir(Direction::Right),
            PadButton::South => Self::Ok,
            PadButton::East => Self::Back,
            PadButton::Start => Self::Options,
            PadButton::Select | PadButton::Guide => Self::Home,
        }
    }
}

/// The physical control behind an event. A release only counts when it comes
/// from the control that was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Key(RawKey),
    Mouse(MouseButton),
    Pad(usize, PadButton),
    Stick(usize, Direction),
}

impl Source {
    pub fn button(self) -> Button {
        match self {
            Self::Key(key) => key.into(),
            Self::Mouse(button) => button.into(),
            Self::Pad(_, button) => button.into(),
            Self::Stick(_, direction) => Button::Dir(direction),
        }
    }

    fn pad(self) -> Option<usize> {
        match self {
            Self::Key(_) | Self::Mouse(_) => None,
            Self::Pad(id, _) | Self::Stick(id, _) => Some(id),
        }
    }
}

/// A change on a device. Automatic repeats from the system must not be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    Press(Source),
    Release(Source),
    /// A character typed on a real keyboard.
    Text(char),
    /// A controller was unplugged or fell asleep: its buttons are up now.
    PadGone(usize),
}

/// What a screen is asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    /// Fires on release, so that it can be told apart from a long press.
    Ok,
    /// Fires once while OK is still held.
    OkLong,
    Back,
    Home,
    /// Opens the menu of the selected thing, like `OkLong`.
    Options,
    /// A typed character. Outside text mode only visible ones arrive, and a
    /// screen with a search can start typing with them.
    Char(char),
    /// Delete the last character. Text mode only.
    Erase,
}

#[derive(Debug, Clone, Copy)]
struct HeldArrow {
    source: Source,
    direction: Direction,
    next_step: f64,
}

#[derive(Debug, Clone, Copy)]
struct HeldOk {
    source: Source,
    since: f64,
    long_fired: bool,
}

/// Turns device events into actions. All times are monotonic seconds.
#[derive(Debug, Default, Clone)]
pub struct InputMapper {
    arrow: Option<HeldArrow>,
    ok: Option<HeldOk>,
}

impl InputMapper {
    pub fn new() -> Self {
        Self::default()
    }

    /// Process the events since the last call, then the timers. `text_mode` is
    /// true while an on-screen keyboard is open.
    pub fn map(&mut self, events: &[InputEvent], now: f64, text_mode: bool) -> Vec<Action> {
        let mut out = Vec::new();
        for event in events {
            match *event {
                // The space itself arrives as text.
                InputEvent::Press(Source::Key(RawKey::Space)) if text_mode => {}
                InputEvent::Press(Source::Key(RawKey::Backspace)) if text_mode => {
                    out.push(Action::Erase);
                }
                InputEvent::Press(source) => self.press(source, now, &mut out),
                InputEvent::Text(c) => {
                    if !c.is_control() && (text_mode || !c.is_whitespace()) {
                        out.push(Action::Char(c));
                    }
                }
                InputEvent::Release(source) => self.release(source, &mut out),
                InputEvent::PadGone(id) => {
                    self.arrow = self.arrow.filter(|a| a.source.pad() != Some(id));
                    self.ok = self.ok.filter(|o| o.source.pad() != Some(id));
                }
            }
        }
        self.tick(now, &mut out);
        out
    }

    fn press(&mut self, source: Source, now: f64, out: &mut Vec<Action>) {
        match source.button() {
            // The newest arrow wins.
            Button::Dir(direction) => {
                self.arrow = Some(HeldArrow {
                    source,
                    direction,
                    next_step: now + REPEAT_DELAY_SECS,
                });
                out.push(direction.action());
            }
            Button::Ok => {
                self.arrow = None;
                if self.ok.is_none() {
                    self.ok = Some(HeldOk {
                        source,
                        since: now,
                        long_fired: false,
                    });
                }
            }
            // The screen changes, so nothing held before may act on the new one.
            Button::Back => {
                self.reset();
                out.push(Action::Back);
            }
            Button::Home => {
                self.reset();
                out.push(Action::Home);
            }
            Button::Options => {
                self.reset();
                out.push(Action::Options);
            }
        }
    }

    fn release(&mut self, source: Source, out: &mut Vec<Action>) {
        self.arrow = self.arrow.filter(|a| a.source != source);
        if let Some(ok) = self.ok
            && ok.source == source
        {
            self.ok = None;
            if !ok.long_fired {
                out.push(Action::Ok);
            }
        }
    }

    fn tick(&mut self, now: f64, out: &mut Vec<Action>) {
        if let Some(arrow) = &mut self.arrow
            && now >= arrow.next_step
        {
            out.push(arrow.direction.action());
            arrow.next_step += REPEAT_INTERVAL_SECS;
            // After a late frame, drop the missed steps instead of jumping.
            if arrow.next_step <= now {
                arrow.next_step = now + REPEAT_INTERVAL_SECS;
            }
        }
        if let Some(ok) = &mut self.ok
            && !ok.long_fired
            && now - ok.since >= LONG_PRESS_SECS
        {
            ok.long_fired = true;
            out.push(Action::OkLong);
        }
    }

    /// When [`InputMapper::map`] must be called again even without events.
    pub fn next_deadline(&self) -> Option<f64> {
        let arrow = self.arrow.map(|a| a.next_step);
        let ok = self
            .ok
            .filter(|o| !o.long_fired)
            .map(|o| o.since + LONG_PRESS_SECS);
        match (arrow, ok) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Forget everything held. Call it when the window loses focus, because
    /// the release then goes to another program.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Turns an analog stick into one held direction.
#[derive(Debug, Default, Clone, Copy)]
pub struct Stick {
    held: Option<Direction>,
}

impl Stick {
    /// The stick must pass this to start a direction.
    const ENGAGE: f32 = 0.6;
    /// It must fall under this to end one. The gap stops a shaky thumb from
    /// making several steps.
    const RELEASE: f32 = 0.4;

    /// Feed the stick position (-1 to 1, up and right are positive). Returns
    /// the direction that ended and the one that started.
    pub fn update(&mut self, x: f32, y: f32) -> (Option<Direction>, Option<Direction>) {
        let along = |d: Direction| match d {
            Direction::Up => y,
            Direction::Down => -y,
            Direction::Left => -x,
            Direction::Right => x,
        };
        if self.held.is_some_and(|d| along(d) >= Self::RELEASE) {
            return (None, None);
        }
        let strongest = if x.abs() >= y.abs() {
            if x >= 0.0 {
                Direction::Right
            } else {
                Direction::Left
            }
        } else if y >= 0.0 {
            Direction::Up
        } else {
            Direction::Down
        };
        let started = Some(strongest).filter(|d| along(*d) >= Self::ENGAGE);
        (std::mem::replace(&mut self.held, started), started)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use InputEvent::{PadGone, Press, Release};

    const RIGHT: Source = Source::Key(RawKey::Right);
    const DOWN: Source = Source::Key(RawKey::Down);
    const ENTER: Source = Source::Key(RawKey::Enter);
    const PAD_RIGHT: Source = Source::Pad(0, PadButton::DPadRight);
    const PAD_A: Source = Source::Pad(0, PadButton::South);

    /// Run frames from `from` to `to` without events. Returns the step times.
    fn hold(m: &mut InputMapper, from: f64, to: f64, fps: f64) -> Vec<f64> {
        let mut steps = Vec::new();
        for frame in 1..=((to - from) * fps) as u32 {
            let t = from + f64::from(frame) / fps;
            steps.extend(m.map(&[], t, false).iter().map(|_| t));
        }
        steps
    }

    #[test]
    fn one_press_is_one_step_on_every_device() {
        for source in [RIGHT, PAD_RIGHT, Source::Stick(0, Direction::Right)] {
            let mut m = InputMapper::new();
            assert_eq!(m.map(&[Press(source)], 0.0, false), [Action::Right]);
            assert_eq!(m.map(&[], 0.2, false), []);
            assert_eq!(m.map(&[Release(source)], 0.3, false), []);
            assert_eq!(m.map(&[], 5.0, false), []);
            assert_eq!(m.next_deadline(), None);
        }
    }

    #[test]
    fn fast_presses_in_one_frame_are_all_counted() {
        let mut m = InputMapper::new();
        let tap = [Press(RIGHT), Release(RIGHT)];
        let events = [tap, tap, tap].concat();
        assert_eq!(m.map(&events, 0.0, false), [Action::Right; 3]);
    }

    #[test]
    fn a_held_arrow_repeats_evenly_at_any_frame_rate() {
        for fps in [30.0, 60.0, 144.0] {
            let mut m = InputMapper::new();
            m.map(&[Press(DOWN)], 0.0, false);
            let steps = hold(&mut m, 0.0, 2.45, fps);
            assert_eq!(steps.len(), 19, "{fps} fps");
            assert!(steps[0] >= REPEAT_DELAY_SECS);
            for pair in steps.windows(2) {
                let error = (pair[1] - pair[0] - REPEAT_INTERVAL_SECS).abs();
                assert!(error <= 1.0 / fps + 1e-6, "{fps} fps: {pair:?}");
            }
        }
    }

    #[test]
    fn a_late_frame_makes_one_step_not_a_jump() {
        let mut m = InputMapper::new();
        m.map(&[Press(DOWN)], 0.0, false);
        assert_eq!(m.map(&[], 3.0, false), [Action::Down]);
        assert_eq!(m.map(&[], 3.01, false), []);
        // The release is handled before the timer: no step after letting go.
        assert_eq!(m.map(&[Release(DOWN)], 6.0, false), []);
    }

    #[test]
    fn the_newest_arrow_wins() {
        let mut m = InputMapper::new();
        m.map(&[Press(RIGHT)], 0.0, false);
        assert_eq!(m.map(&[Press(DOWN)], 0.1, false), [Action::Down]);
        assert_eq!(m.map(&[Release(RIGHT)], 0.2, false), []);
        assert_eq!(m.map(&[], 0.5, false), [Action::Down]);
    }

    #[test]
    fn ok_fires_once_on_release() {
        for source in [
            ENTER,
            Source::Key(RawKey::Space),
            Source::Mouse(MouseButton::Left),
            PAD_A,
        ] {
            let mut m = InputMapper::new();
            assert_eq!(m.map(&[Press(source)], 0.0, false), []);
            assert_eq!(m.next_deadline(), Some(LONG_PRESS_SECS));
            assert_eq!(m.map(&[Release(source)], 0.1, false), [Action::Ok]);
            assert_eq!(m.map(&[Release(source)], 0.2, false), []);
        }
    }

    #[test]
    fn held_ok_fires_one_long_press_and_no_ok() {
        let mut m = InputMapper::new();
        m.map(&[Press(ENTER)], 0.0, false);
        assert_eq!(m.map(&[], 0.3, false), []);
        assert_eq!(m.map(&[], 0.7, false), [Action::OkLong]);
        assert_eq!(m.map(&[], 1.5, false), []);
        assert_eq!(m.map(&[Release(ENTER)], 1.6, false), []);
    }

    #[test]
    fn back_and_home_fire_once_and_stop_a_held_arrow() {
        for (key, action) in [
            (RawKey::Escape, Action::Back),
            (RawKey::Backspace, Action::Back),
            (RawKey::BrowserBack, Action::Back),
            (RawKey::Home, Action::Home),
            (RawKey::BrowserHome, Action::Home),
        ] {
            let mut m = InputMapper::new();
            m.map(&[Press(RIGHT)], 0.0, false);
            assert_eq!(m.map(&[Press(Source::Key(key))], 0.1, false), [action]);
            assert_eq!(m.map(&[], 9.0, false), []);
        }
        assert_eq!(Button::from(MouseButton::Right), Button::Back);
        assert_eq!(Button::from(PadButton::East), Button::Back);
        assert_eq!(Button::from(PadButton::Select), Button::Home);
        assert_eq!(Button::from(PadButton::Guide), Button::Home);
    }

    #[test]
    fn losing_focus_or_the_controller_stops_everything() {
        let mut m = InputMapper::new();
        m.map(&[Press(RIGHT), Press(ENTER)], 0.0, false);
        m.reset();
        assert_eq!(m.map(&[Release(ENTER)], 5.0, false), []);

        m.map(&[Press(PAD_RIGHT)], 6.0, false);
        assert_eq!(m.map(&[PadGone(1)], 6.5, false), [Action::Right]);
        assert_eq!(m.map(&[PadGone(0)], 9.0, false), []);
        // A controller that leaves does not stop the remote.
        m.map(&[Press(RIGHT)], 10.0, false);
        assert_eq!(m.map(&[PadGone(0)], 10.5, false), [Action::Right]);
    }

    #[test]
    fn a_real_keyboard_types_in_text_mode() {
        let mut m = InputMapper::new();
        let events = [
            InputEvent::Text('a'),
            Press(Source::Key(RawKey::Space)),
            InputEvent::Text(' '),
            Release(Source::Key(RawKey::Space)),
            Press(Source::Key(RawKey::Backspace)),
        ];
        assert_eq!(
            m.map(&events, 0.0, true),
            [Action::Char('a'), Action::Char(' '), Action::Erase]
        );
        // Outside text mode Space is OK and Backspace is Back.
        assert_eq!(
            m.map(&events, 1.0, false),
            [Action::Char('a'), Action::Ok, Action::Back]
        );
    }

    #[test]
    fn a_shaky_stick_makes_one_step() {
        let mut s = Stick::default();
        assert_eq!(s.update(0.5, 0.0), (None, None));
        assert_eq!(s.update(0.7, 0.1), (None, Some(Direction::Right)));
        assert_eq!(s.update(0.5, 0.45), (None, None));
        assert_eq!(s.update(0.62, 0.7), (None, None));
        assert_eq!(s.update(0.1, 0.0), (Some(Direction::Right), None));
    }

    #[test]
    fn a_rolling_stick_changes_direction() {
        let mut s = Stick::default();
        s.update(1.0, 0.0);
        assert_eq!(
            s.update(0.2, 0.9),
            (Some(Direction::Right), Some(Direction::Up))
        );
        assert_eq!(
            s.update(0.0, -1.0),
            (Some(Direction::Up), Some(Direction::Down))
        );
        assert_eq!(
            s.update(-1.0, 0.0),
            (Some(Direction::Down), Some(Direction::Left))
        );
    }
}
