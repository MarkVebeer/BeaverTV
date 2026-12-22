//! egui key events as [`InputEvent`]s. From CatTube (MIT, see
//! `LICENSE-CatTube.txt`).

use eframe::egui::{self, Event, Key};
use tv_input::{InputEvent, RawKey, Source};

fn raw(key: Key) -> Option<RawKey> {
    Some(match key {
        Key::ArrowUp => RawKey::Up,
        Key::ArrowDown => RawKey::Down,
        Key::ArrowLeft => RawKey::Left,
        Key::ArrowRight => RawKey::Right,
        Key::Enter => RawKey::Enter,
        Key::Space => RawKey::Space,
        Key::Escape => RawKey::Escape,
        Key::Backspace => RawKey::Backspace,
        Key::BrowserBack => RawKey::BrowserBack,
        Key::Home => RawKey::Home,
        _ => return None,
    })
}

/// This frame's key events, in order.
pub fn collect(ctx: &egui::Context) -> Vec<InputEvent> {
    ctx.input(|i| i.events.iter().filter_map(event).collect())
}

fn event(event: &Event) -> Option<InputEvent> {
    let Event::Key {
        key,
        pressed,
        repeat,
        modifiers,
        ..
    } = event
    else {
        return None;
    };
    let source = Source::Key(raw(*key)?);
    if !pressed {
        // Always let go, whatever else is held.
        return Some(InputEvent::Release(source));
    }
    // The mapper has its own repeat. Ctrl, Alt and Win chords are not ours.
    let chord = modifiers.ctrl || modifiers.alt || modifiers.command;
    (!repeat && !chord).then_some(InputEvent::Press(source))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers;

    fn key(pressed: bool, repeat: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key: Key::ArrowLeft,
            physical_key: None,
            pressed,
            repeat,
            modifiers,
        }
    }

    #[test]
    fn system_repeat_and_chords_are_dropped_but_a_release_is_not() {
        let left = Source::Key(RawKey::Left);
        let none = Modifiers::NONE;
        assert_eq!(
            event(&key(true, false, none)),
            Some(InputEvent::Press(left))
        );
        assert_eq!(event(&key(true, true, none)), None);
        assert_eq!(event(&key(true, false, Modifiers::ALT)), None);
        assert_eq!(
            event(&key(false, false, Modifiers::ALT)),
            Some(InputEvent::Release(left))
        );
    }
}
