//! The window's key and mouse button events as [`InputEvent`]s. Based on
//! CatTube.

use eframe::egui::{self, Event, Key, PointerButton};
use tv_input::{InputEvent, MouseButton, RawKey, Source};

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
        Key::F2 => RawKey::F2,
        _ => return None,
    })
}

/// This frame's events, in order.
pub fn collect(ctx: &egui::Context) -> Vec<InputEvent> {
    ctx.input(|i| i.events.iter().flat_map(translate).collect())
}

fn translate(event: &Event) -> Vec<InputEvent> {
    match event {
        Event::Text(text) => text.chars().map(InputEvent::Text).collect(),
        Event::Key {
            key,
            pressed,
            repeat,
            modifiers,
            ..
        } => {
            let Some(source) = raw(*key).map(Source::Key) else {
                return Vec::new();
            };
            // The mapper has its own repeat. Ctrl, Alt and Win chords are
            // not ours, except that some remotes send Home as Alt+Home. A
            // release always counts, whatever else is held.
            let alt = modifiers.alt && *key != Key::Home;
            let chord = modifiers.ctrl || alt || modifiers.command;
            match (*pressed, *repeat || chord) {
                (false, _) => vec![InputEvent::Release(source)],
                (true, false) => vec![InputEvent::Press(source)],
                (true, true) => Vec::new(),
            }
        }
        Event::PointerButton {
            button, pressed, ..
        } => {
            let source = Source::Mouse(match button {
                PointerButton::Primary => MouseButton::Left,
                PointerButton::Secondary => MouseButton::Right,
                _ => return Vec::new(),
            });
            vec![if *pressed {
                InputEvent::Press(source)
            } else {
                InputEvent::Release(source)
            }]
        }
        _ => Vec::new(),
    }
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
            translate(&key(true, false, none)),
            [InputEvent::Press(left)]
        );
        assert_eq!(translate(&key(true, true, none)), []);
        assert_eq!(translate(&key(true, false, Modifiers::ALT)), []);
        assert_eq!(
            translate(&key(false, false, Modifiers::ALT)),
            [InputEvent::Release(left)]
        );
    }

    #[test]
    fn alt_and_home_is_the_home_button() {
        let event = Event::Key {
            key: Key::Home,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::ALT,
        };
        let home = Source::Key(RawKey::Home);
        assert_eq!(translate(&event), [InputEvent::Press(home)]);
    }

    #[test]
    fn an_air_mouse_clicks_but_its_movement_means_nothing() {
        let pos = egui::pos2(900.0, 500.0);
        assert_eq!(translate(&Event::PointerMoved(pos)), []);
        let click = Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        let left = Source::Mouse(MouseButton::Left);
        assert_eq!(translate(&click), [InputEvent::Press(left)]);
    }

    #[test]
    fn typed_text_keeps_its_order() {
        assert_eq!(
            translate(&Event::Text("őa".into())),
            [InputEvent::Text('ő'), InputEvent::Text('a')]
        );
    }
}
