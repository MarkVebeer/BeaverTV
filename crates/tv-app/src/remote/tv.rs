//! What the phones know about the TV. A phone asks for it and gets the answer
//! when something is new.

use crate::playback::Playing;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tv_platform::volume::Volume;
use tv_player::json::json_string;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum Typing {
    #[default]
    No,
    /// The keyboard on the TV has this text.
    Text(String),
    /// It is for a password, and that does not come from a phone: the network
    /// could read it.
    Secret,
}

/// What the window tells after every picture that it draws.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Screen {
    /// The name of the open section, or "Home".
    pub place: String,
    /// A video or a game has the screen.
    pub busy: bool,
    pub typing: Typing,
}

#[derive(Default)]
struct State {
    /// Another number for every change.
    version: u64,
    screen: Screen,
    /// Another program is over the app.
    covered: bool,
    /// With the time when that was so.
    playing: Option<(Playing, Instant)>,
    volume: Option<Volume>,
}

pub struct Tv {
    state: Mutex<State>,
    changed: Condvar,
}

/// The video is not where it should be by now: somebody jumped.
const JUMP: f64 = 1.5;

fn place_now(playing: &Playing, since: Instant) -> f64 {
    let gone = if playing.paused {
        0.0
    } else {
        since.elapsed().as_secs_f64()
    };
    (playing.at + gone).min(playing.length.max(playing.at))
}

impl Tv {
    pub fn new() -> Self {
        // Not the numbers from before the app started again.
        let start = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
        Self {
            state: Mutex::new(State {
                version: start.as_millis() as u64,
                ..State::default()
            }),
            changed: Condvar::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Change something. Phones hear of it when `work` says so.
    fn change(&self, work: impl FnOnce(&mut State) -> bool) {
        let mut state = self.state();
        if work(&mut state) {
            state.version += 1;
            self.changed.notify_all();
        }
    }

    pub fn screen(&self) -> Screen {
        self.state().screen.clone()
    }

    pub fn set_screen(&self, screen: Screen) {
        self.change(|state| {
            let new = state.screen != screen;
            state.screen = screen;
            new
        });
    }

    pub fn set_in_front(&self, in_front: bool) {
        self.change(|state| std::mem::replace(&mut state.covered, !in_front) == in_front);
    }

    pub fn set_volume(&self, volume: Option<Volume>) {
        self.change(|state| std::mem::replace(&mut state.volume, volume) != volume);
    }

    pub fn set_playing(&self, playing: Option<Playing>) {
        self.change(|state| {
            let new = match (&state.playing, &playing) {
                (Some((old, since)), Some(now)) => {
                    let same = (&old.title, old.paused) == (&now.title, now.paused);
                    !same
                        || (old.length - now.length).abs() > 1.0
                        || (place_now(old, *since) - now.at).abs() > JUMP
                }
                (None, None) => false,
                _ => true,
            };
            state.playing = playing.map(|p| (p, Instant::now()));
            new
        });
    }

    /// Let everyone who waits look again.
    pub fn wake(&self) {
        self.change(|_| true);
    }

    /// Everything as JSON, as soon as it is not what the phone has `seen`, or
    /// after `patience`.
    pub fn wait(&self, seen: &str, patience: Duration) -> String {
        let state = self.state();
        let (state, _) = self
            .changed
            .wait_timeout_while(state, patience, |s| s.version.to_string() == seen)
            .unwrap_or_else(|e| e.into_inner());
        state.json()
    }
}

impl State {
    fn json(&self) -> String {
        let screen = &self.screen;
        let typing = match &screen.typing {
            Typing::No => "null".into(),
            Typing::Text(text) => json_string(text),
            Typing::Secret => "false".into(),
        };
        let playing = self.playing.as_ref().map_or("null".into(), |(p, since)| {
            format!(
                r#"{{"title":{},"at":{:.1},"length":{:.1},"paused":{}}}"#,
                json_string(&p.title),
                place_now(p, *since),
                p.length,
                p.paused
            )
        });
        let volume = self.volume.map_or("null".into(), |v| {
            format!(r#"{{"level":{},"muted":{}}}"#, v.percent, v.muted)
        });
        format!(
            r#"{{"v":"{}","place":{},"front":{},"busy":{},"typing":{typing},"playing":{playing},"volume":{volume}}}"#,
            self.version,
            json_string(&screen.place),
            !self.covered,
            screen.busy,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tv_player::json::{Json, parse_json};

    const NOT: Duration = Duration::ZERO;

    fn version(tv: &Tv) -> String {
        let all = parse_json(&tv.wait("", NOT)).unwrap();
        all.get("v").and_then(Json::as_str).unwrap().to_string()
    }

    #[test]
    fn a_phone_hears_what_is_new() {
        let tv = Arc::new(Tv::new());
        let seen = version(&tv);
        let (for_phone, wait) = (tv.clone(), seen.clone());
        let phone = std::thread::spawn(move || for_phone.wait(&wait, Duration::from_secs(20)));
        let screen = Screen {
            place: "YouTube".into(),
            busy: false,
            typing: Typing::Text("fő\"z".into()),
        };
        tv.set_screen(screen.clone());
        let heard = parse_json(&phone.join().unwrap()).unwrap();
        assert_eq!(heard.get("place").unwrap().as_str(), Some("YouTube"));
        assert_eq!(heard.get("typing").unwrap().as_str(), Some("fő\"z"));
        assert_eq!(heard.get("playing"), Some(&Json::Null));
        // The same again is nothing new.
        let seen = version(&tv);
        tv.set_screen(screen);
        tv.set_volume(None);
        tv.set_playing(None);
        tv.set_in_front(true);
        assert_eq!(version(&tv), seen);
        tv.set_in_front(false);
        assert_ne!(version(&tv), seen);
    }

    #[test]
    fn a_video_that_plays_on_is_nothing_new() {
        let tv = Tv::new();
        let video = |at, paused| {
            Some(Playing {
                title: "Big Buck Bunny".into(),
                at,
                length: 596.0,
                paused,
            })
        };
        tv.set_playing(video(10.0, false));
        let seen = version(&tv);
        tv.set_playing(video(10.4, false));
        assert_eq!(version(&tv), seen);
        for next in [video(300.0, false), video(300.0, true), None] {
            let seen = version(&tv);
            tv.set_playing(next);
            assert_ne!(version(&tv), seen);
        }
    }
}
