//! Matches how often the screen draws to the video that plays, so that a film
//! moves evenly. Only when the user wants it (the menu's "Match frame rate").
//!
//! The rate stays from video to video, and goes back when the player closes.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tv_platform::display::{self, Screen};
use tv_player::{Client, Player};

/// A TV needs about this long to show a picture again.
const SETTLE: Duration = Duration::from_millis(1500);

static WANTED: AtomicBool = AtomicBool::new(false);
static CHANGED: Mutex<Option<Changed>> = Mutex::new(None);

/// The screen has another rate than usual.
struct Changed {
    screen: Screen,
    usual: u32,
    rate: u32,
}

/// Turn it on or off, for the next video.
pub fn want(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
}

/// A video has just opened in `player`, over the app's window. Takes a moment
/// when the screen has to change.
pub fn fit(player: &mut Player, window: isize) {
    if !WANTED.load(Ordering::Relaxed) {
        return;
    }
    let Ok(client) = player.client().cloned() else {
        return;
    };
    let fps = client.get_property("container-fps");
    let Some(fps) = fps.ok().and_then(|v| v.as_f64()) else {
        return;
    };
    let mut changed = CHANGED.lock().unwrap_or_else(|e| e.into_inner());
    let (screen, usual, now) = match &*changed {
        Some(c) => (c.screen.clone(), c.usual, c.rate),
        None => {
            let Some(screen) = Screen::of(window) else {
                return;
            };
            let Some(rate) = screen.rate() else { return };
            (screen, rate, rate)
        }
    };
    let rate = display::pick(fps, usual, &screen.rates()).unwrap_or(usual);
    if rate != now {
        let paused = player.state().paused;
        hold(&client, true);
        let _ = player.set_paused(true);
        let done = if rate == usual {
            screen.restore()
        } else {
            screen.set_rate(rate)
        };
        if done {
            std::thread::sleep(SETTLE);
        }
        // mpv plays too fast or too slow when it believes in a rate that the
        // screen does not have, so look at what it really does.
        if done && screen.rate() == Some(rate) {
            tv_platform::log!(
                "{fps:.3} pictures a second: the screen goes from {now} to {rate} Hz"
            );
            *changed = (rate != usual).then_some(Changed {
                screen,
                usual,
                rate,
            });
        } else if done {
            tv_platform::log!("the screen did not go to {rate} Hz, so it goes back");
            screen.restore();
            std::thread::sleep(SETTLE);
            *changed = None;
        }
        let _ = player.set_paused(paused);
        hold(&client, false);
    }
    // mpv's window is inside of ours, and Windows only tells ours about the
    // change. Zero: mpv looks for itself.
    let told = changed.as_ref().map_or(0.0, |c| display::exact(c.rate));
    let _ = client.set_property("display-fps-override", told);
}

/// The video has closed: the screen is as before, and `player` is ready for
/// the next one.
pub fn restore(player: &Player) {
    let mut changed = CHANGED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = changed.take() {
        tv_platform::log!("the screen goes back to {} Hz", c.usual);
        c.screen.restore();
        if let Ok(client) = player.client() {
            let _ = client.set_property("display-fps-override", 0.0);
        }
    }
}

/// Tell the control bar that the pause is not the viewer's.
fn hold(client: &Client, on: bool) {
    let on = if on { "yes" } else { "no" };
    let _ = client.send(&["script-message".into(), "tv-hold".into(), on.into()]);
}
