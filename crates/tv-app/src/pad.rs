//! Controllers. They are read on their own thread, because the window sleeps
//! until something wakes it.

use eframe::egui;
use gilrs::{Axis, Button, EventType, Gilrs};
use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::time::Duration;
use tv_input::{InputEvent, PadButton, Source, Stick};

fn raw(button: Button) -> Option<PadButton> {
    Some(match button {
        Button::DPadUp => PadButton::DPadUp,
        Button::DPadDown => PadButton::DPadDown,
        Button::DPadLeft => PadButton::DPadLeft,
        Button::DPadRight => PadButton::DPadRight,
        Button::South => PadButton::South,
        Button::East => PadButton::East,
        Button::Start => PadButton::Start,
        Button::Select => PadButton::Select,
        Button::Mode => PadButton::Guide,
        _ => return None,
    })
}

/// Left stick positions, by controller.
#[derive(Default)]
struct Sticks(HashMap<usize, (Stick, f32, f32)>);

impl Sticks {
    fn translate(&mut self, id: usize, event: EventType) -> Vec<InputEvent> {
        match event {
            EventType::ButtonPressed(b, _) => raw(b)
                .map(|b| InputEvent::Press(Source::Pad(id, b)))
                .into_iter()
                .collect(),
            EventType::ButtonReleased(b, _) => raw(b)
                .map(|b| InputEvent::Release(Source::Pad(id, b)))
                .into_iter()
                .collect(),
            EventType::AxisChanged(axis @ (Axis::LeftStickX | Axis::LeftStickY), value, _) => {
                let (stick, x, y) = self.0.entry(id).or_default();
                if axis == Axis::LeftStickX {
                    *x = value;
                } else {
                    *y = value;
                }
                let (ended, started) = stick.update(*x, *y);
                let ended = ended.map(|d| InputEvent::Release(Source::Stick(id, d)));
                let started = started.map(|d| InputEvent::Press(Source::Stick(id, d)));
                ended.into_iter().chain(started).collect()
            }
            EventType::Disconnected => {
                self.0.remove(&id);
                vec![InputEvent::PadGone(id)]
            }
            _ => Vec::new(),
        }
    }
}

/// Start reading controllers. Without controller support in the system no
/// event comes, and the remote still works.
pub fn listen(ctx: egui::Context, tx: Sender<InputEvent>) {
    std::thread::spawn(move || {
        let mut gilrs = match Gilrs::new() {
            Ok(gilrs) => gilrs,
            Err(e) => {
                tv_platform::log!("controllers are not available: {e}");
                return;
            }
        };
        let mut sticks = Sticks::default();
        loop {
            let Some(event) = gilrs.next_event_blocking(None) else {
                // Without an event the wait has failed. It can work again.
                std::thread::sleep(Duration::from_millis(100));
                continue;
            };
            for out in sticks.translate(event.id.into(), event.event) {
                if tx.send(out).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        }
    });
}
