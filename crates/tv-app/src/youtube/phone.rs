//! The phone as a remote: a phone linked with "Link with TV code" picks what
//! plays here, and play, pause, seek, volume and next stay in step both ways.
//!
//! A thread keeps this TV online as a YouTube screen ([`start`]). It asks the
//! section to open and close videos ([`Ask`]), hears back how that went
//! ([`Phone`]), and reads the rest from mpv. The protocol is in
//! `cattube_core::lounge`, the thread comes from CatTube (MIT).

use super::extras::Mpv;
use super::http;
use cattube_core::lounge::{self, Bind, Chunks, Command, Out, Playing, Queue, Screen, Token};
use cattube_core::util;
use cattube_core::youtube as yt;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tv_player::Client;

/// A code works for about five minutes. A new one comes before that.
pub const CODE_LIFE: Duration = Duration::from_secs(280);
/// This TV's name on the phone.
const NAME: &str = "BeaverTV";
/// The wait before trying again, doubled up to the limit.
const RETRY: Duration = Duration::from_secs(5);
const RETRY_LIMIT: Duration = Duration::from_secs(120);
/// A connection that held this long was a good one: the waits start over.
const STEADY: Duration = Duration::from_secs(60);
/// YouTube never ends a good listen this soon.
const TOO_SOON: Duration = Duration::from_secs(5);
/// The thread looks around every second. A longer gap is the PC's sleep.
const SLEPT: Duration = Duration::from_secs(30);
/// How long a video may take to open before the phone hears that it hangs.
const OPENING: Duration = Duration::from_secs(60);

/// What the phone wants from the section.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// `play` numbers the request, for the answer.
    Play {
        play: u64,
        id: String,
        start: f64,
    },
    Stop,
    /// Something to show.
    Say(String),
}

/// The mpv that plays a video of this section now.
pub type NowPlaying = Box<dyn Fn() -> Option<Arc<Client>> + Send>;

enum Event {
    /// Messages of listen round `.0`.
    Messages(u64, Vec<lounge::Msg>),
    /// That round is over (HTTP status, 0: no answer).
    Closed(u64, u16),
    Started(u64),
    /// The video ended by itself (`true`) or was left.
    Ended(u64, bool),
    /// The internet works, so do not wait any longer.
    TryNow,
}

/// The section's end of the thread.
pub struct Phone(Sender<Event>);

impl Phone {
    /// The video of this request opens now.
    pub fn started(&self, play: u64) {
        let _ = self.0.send(Event::Started(play));
    }

    pub fn ended(&self, play: u64, finished: bool) {
        let _ = self.0.send(Event::Ended(play, finished));
    }

    /// A request to YouTube has just worked.
    pub fn try_now(&self) {
        let _ = self.0.send(Event::TryNow);
    }
}

/// Whether a code was ever asked for here. Before that nothing goes online.
pub fn is_set_up(config: &Path) -> bool {
    screen_path(config).is_file()
}

pub fn start(config: PathBuf, mpv: NowPlaying, ask: impl Fn(Ask) + Send + 'static) -> Phone {
    let (tx, rx) = channel();
    let events = tx.clone();
    std::thread::spawn(move || {
        let mut retry = Retry::default();
        let screen = loop {
            match screen(&config) {
                Ok(screen) => break screen,
                Err(_) => retry.later(),
            }
            if let Err(RecvTimeoutError::Disconnected) = rx.recv_timeout(retry.left()) {
                return;
            }
        };
        let seed = u32::from_str_radix(&random(2), 16).unwrap_or(0);
        Remote {
            screen,
            token: None,
            bind: Bind::new("", seed),
            round: 0,
            listening: Instant::now(),
            events,
            ask: Box::new(ask),
            mpv,
            queue: Queue::default(),
            video: None,
            plays: 0,
            cpn: String::new(),
            reported: None,
            reported_at: Instant::now(),
            volume: (100, false),
        }
        .run(&rx);
    });
    Phone(tx)
}

/// The code to type on the phone.
pub fn code(config: &Path) -> Result<String, String> {
    let screen = screen(config)?;
    let token = token(&screen)?;
    let (status, body) = http::form(
        &lounge::pairing_code_url(),
        &lounge::pairing_code_body(&screen, &token.token),
    );
    lounge::parse_pairing_code(&body)
        .filter(|_| status == 200)
        .map(|c| lounge::format_code(&c))
        .ok_or_else(|| no_answer(status))
}

fn screen_path(config: &Path) -> PathBuf {
    config.join("remote.conf")
}

/// The kept screen, or a new one from YouTube.
fn screen(config: &Path) -> Result<Screen, String> {
    // The code and the thread ask at the same time the first time.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let path = screen_path(config);
    let tmp = path.with_extension("tmp");
    let kept = tv_platform::secret::load(&path, &tmp)
        .map_err(|e| format!("Could not read the link ({e})"))?
        .and_then(|t| Screen::parse(&t));
    if let Some(s) = kept.filter(|s| !s.secret.is_empty()) {
        return Ok(s);
    }
    let (status, body) = http::text(&lounge::generate_screen_id_url());
    let (id, secret) = lounge::parse_screen_id(&body)
        .filter(|_| status == 200)
        .ok_or_else(|| no_answer(status))?;
    let d = util::random_hex(16).map_err(|e| e.to_string())?;
    let screen = Screen {
        id,
        secret,
        device_id: [&d[..8], &d[8..12], &d[12..16], &d[16..20], &d[20..32]].join("-"),
        name: NAME.into(),
    };
    std::fs::create_dir_all(config)
        .and_then(|()| tv_platform::secret::write(&path, &tmp, &screen.to_conf()))
        .map_err(|e| format!("Could not save the link ({e})"))?;
    Ok(screen)
}

fn token(screen: &Screen) -> Result<Token, String> {
    let (status, body) = http::form(&lounge::token_url(), &lounge::token_body(screen));
    lounge::parse_token(&body, now_ms())
        .filter(|_| status == 200)
        .ok_or_else(|| no_answer(status))
}

fn no_answer(status: u16) -> String {
    match status {
        0 => http::NO_INTERNET.into(),
        _ => http::STRANGE.into(),
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn random(n: usize) -> String {
    util::random_hex(n).unwrap_or_else(|_| format!("{:x}", now_ms()))
}

/// When to connect again.
struct Retry {
    /// `None` while there is a connection.
    at: Option<Instant>,
    wait: Duration,
}

impl Default for Retry {
    fn default() -> Self {
        Self {
            at: Some(Instant::now()),
            wait: RETRY,
        }
    }
}

impl Retry {
    fn left(&self) -> Duration {
        let now = Instant::now();
        self.at
            .map_or(RETRY, |at| at.saturating_duration_since(now))
    }

    fn due(&self) -> bool {
        self.at.is_some_and(|at| Instant::now() >= at)
    }

    fn later(&mut self) {
        self.at = Some(Instant::now() + self.wait);
        self.wait = (self.wait * 2).min(RETRY_LIMIT);
    }

    /// A listen has ended after this long. True when it is time for the next
    /// one, false when the connection has to be made anew.
    fn listen_ended(&mut self, status: u16, held: Duration) -> bool {
        if held >= STEADY {
            self.wait = RETRY;
        }
        if status == 200 && held >= TOO_SOON {
            return true;
        }
        self.later();
        false
    }
}

/// The video that the phone asked for.
struct Video {
    play: u64,
    id: String,
    /// When the section opened it.
    started: Option<Instant>,
    /// The phone's volume was given to it.
    volume_set: bool,
}

struct Remote {
    screen: Screen,
    token: Option<Token>,
    bind: Bind,
    /// Which listening thread counts. Older ones end by themselves.
    round: u64,
    /// When that thread started.
    listening: Instant,
    events: Sender<Event>,
    ask: Box<dyn Fn(Ask) + Send>,
    mpv: NowPlaying,
    queue: Queue,
    video: Option<Video>,
    plays: u64,
    cpn: String,
    /// What the phone was last told, to tell it changes only.
    reported: Option<Playing>,
    reported_at: Instant,
    volume: (u32, bool),
}

impl Remote {
    fn run(mut self, events: &Receiver<Event>) {
        let mut retry = Retry::default();
        loop {
            if retry.due() {
                if self.connect() {
                    retry.at = None;
                } else {
                    retry.later();
                }
            }
            let since = Instant::now();
            match events.recv_timeout(Duration::from_secs(1)) {
                Ok(Event::Messages(round, messages)) if round == self.round => {
                    self.handle(&messages);
                }
                Ok(Event::Closed(round, status)) if round == self.round => {
                    if lounge::token_ended(status) {
                        self.token = None;
                    }
                    if retry.listen_ended(status, self.listening.elapsed()) {
                        self.listen();
                    }
                }
                Ok(Event::Started(play)) => {
                    if let Some(v) = self.video.as_mut().filter(|v| v.play == play) {
                        v.started = Some(Instant::now());
                    }
                }
                Ok(Event::Ended(play, finished)) => self.ended(play, finished),
                Ok(Event::TryNow) if retry.at.is_some() => retry = Retry::default(),
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if since.elapsed() >= SLEPT {
                // The connection from before the sleep is dead, and can take
                // minutes to notice it.
                self.round += 1;
                retry = Retry::default();
            }
            self.report();
        }
    }

    /// Open a session, with a new token first when needed.
    fn connect(&mut self) -> bool {
        if self
            .token
            .as_ref()
            .is_none_or(|t| now_ms() >= t.refresh_at_ms)
        {
            self.token = token(&self.screen).ok();
        }
        let Some(token) = &self.token else {
            return false;
        };
        self.bind.token = token.token.clone();
        let url = self.bind.init_url(&self.screen, &random(6));
        let (status, body) = http::form(&url, lounge::INIT_BODY);
        if status != 200 {
            if lounge::token_ended(status) {
                self.token = None;
            }
            return false;
        }
        let messages = lounge::parse_reply(&body);
        self.bind.update(&messages);
        if !self.bind.ready() {
            return false;
        }
        self.handle(&messages);
        self.listen();
        true
    }

    /// Wait for the phone on a thread: the answer comes line by line, for
    /// minutes.
    fn listen(&mut self) {
        let Some(url) = self.bind.listen_url(&self.screen, &random(6)) else {
            return;
        };
        self.round += 1;
        self.listening = Instant::now();
        let (round, events) = (self.round, self.events.clone());
        std::thread::spawn(move || {
            let (status, lines) = http::lines(&url);
            let mut chunks = Chunks::default();
            for line in lines.into_iter().flat_map(BufRead::lines) {
                let Ok(line) = line else { break };
                let messages = chunks.push_line(&line);
                if !messages.is_empty() && events.send(Event::Messages(round, messages)).is_err() {
                    return;
                }
            }
            let _ = events.send(Event::Closed(round, status));
        });
    }

    fn send(&mut self, out: &[Out]) {
        if let Some((url, body)) = self.bind.send(&self.screen, &random(6), out) {
            // A report that gets lost is made up for by the next one.
            let _ = http::form(&url, &body);
        }
    }

    fn handle(&mut self, messages: &[lounge::Msg]) {
        self.bind.update(messages);
        for command in messages.iter().filter_map(lounge::command) {
            self.command(command);
        }
    }

    /// mpv, while it plays the phone's video.
    fn mpv(&self) -> Option<Mpv> {
        self.video.as_ref()?.started?;
        (self.mpv)().map(Mpv)
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::SetPlaylist { queue, start } => {
                self.queue = queue;
                self.play(start);
            }
            Command::UpdatePlaylist { queue } => {
                let current = self.video.as_ref().map(|v| v.id.clone());
                self.queue = queue;
                if let Some(i) = current.and_then(|v| self.queue.ids.iter().position(|x| *x == v)) {
                    self.queue.index = i;
                }
                self.send(&[
                    lounge::previous_next(&self.queue),
                    lounge::now_playing(self.reported.as_ref(), &self.queue),
                ]);
            }
            Command::Play | Command::Pause => {
                if let Some(mpv) = self.mpv() {
                    let pause = command == Command::Pause;
                    mpv.set("pause", if pause { "yes" } else { "no" });
                }
            }
            Command::Seek(to) => {
                if let Some(mpv) = self.mpv() {
                    mpv.command(&["no-osd", "seek", &to.to_string(), "absolute"]);
                }
            }
            Command::Stop => {
                self.video = None;
                self.reported = None;
                (self.ask)(Ask::Stop);
                self.send(&[lounge::now_playing(None, &self.queue)]);
            }
            Command::SetVolume { volume, muted } => {
                self.volume = (volume, muted);
                self.set_volume();
                self.send(&[lounge::volume_changed(volume, muted)]);
            }
            Command::Next if self.queue.has_next() => {
                self.queue.index += 1;
                self.play(0.0);
            }
            Command::Previous if self.queue.has_previous() => {
                self.queue.index -= 1;
                self.play(0.0);
            }
            Command::Next | Command::Previous => {}
            Command::NowPlaying => {
                self.send(&[lounge::now_playing(self.reported.as_ref(), &self.queue)]);
            }
            Command::Volume => self.send(&[lounge::volume_changed(self.volume.0, self.volume.1)]),
            Command::Connected(name) => {
                self.send(&[
                    lounge::previous_next(&self.queue),
                    lounge::autoplay_off(),
                    lounge::now_playing(self.reported.as_ref(), &self.queue),
                    lounge::volume_changed(self.volume.0, self.volume.1),
                ]);
                (self.ask)(Ask::Say(format!("{name} is connected")));
            }
            Command::Disconnected(_) => {}
        }
    }

    fn set_volume(&self) {
        if let Some(mpv) = self.mpv() {
            mpv.set("volume", &self.volume.0.to_string());
            mpv.set("mute", if self.volume.1 { "yes" } else { "no" });
        }
    }

    /// Play the queue's current video.
    fn play(&mut self, start: f64) {
        let Some(id) = self.queue.current().map(str::to_string) else {
            return self.command(Command::Stop);
        };
        self.plays += 1;
        self.video = Some(Video {
            play: self.plays,
            id: id.clone(),
            started: None,
            volume_set: false,
        });
        (self.ask)(Ask::Play {
            play: self.plays,
            id: id.clone(),
            start,
        });
        self.cpn = lounge::cpn(random(16).as_bytes());
        let loading = Playing {
            video_id: id,
            time: start,
            duration: 0.0,
            state: lounge::LOADING,
            cpn: self.cpn.clone(),
        };
        self.send(&[
            lounge::now_playing(Some(&loading), &self.queue),
            lounge::previous_next(&self.queue),
        ]);
        self.reported = Some(loading);
        self.reported_at = Instant::now();
    }

    /// The video is over: the next one of the phone's queue, when it ran to
    /// its end.
    fn ended(&mut self, play: u64, finished: bool) {
        if self.video.as_ref().is_none_or(|v| v.play != play) {
            return; // One that was replaced.
        }
        self.video = None;
        if finished && self.queue.has_next() {
            self.queue.index += 1;
            return self.play(0.0);
        }
        match self.reported.take() {
            Some(mut last) if finished => {
                last.state = lounge::ENDED;
                last.time = last.duration;
                self.send(&[lounge::state_change(&last)]);
            }
            _ => self.send(&[lounge::now_playing(None, &self.queue)]),
        }
    }

    /// Tell the phone where playback is, when that changed.
    fn report(&mut self) {
        let Some(mpv) = self.mpv() else { return };
        let Some(video) = &mut self.video else { return };
        if !video.volume_set {
            video.volume_set = true;
            return self.set_volume();
        }
        let time = mpv.number("time-pos");
        if time.is_none() && video.started.is_none_or(|at| at.elapsed() < OPENING) {
            return;
        }
        // Another video can be picked on the TV too.
        if let Some(id) = mpv
            .text("path")
            .and_then(|p| p.strip_prefix(yt::watch_url("").as_str()).map(String::from))
        {
            video.id = id;
        }
        let waiting = mpv.flag("paused-for-cache") == Some(true);
        let now = Playing {
            video_id: video.id.clone(),
            time: time.unwrap_or(0.0),
            duration: mpv.number("duration").unwrap_or(0.0),
            state: match (time, mpv.flag("pause") == Some(true)) {
                (None, _) => lounge::LOADING,
                (_, true) => lounge::PAUSED,
                _ if waiting => lounge::LOADING,
                _ => lounge::PLAYING,
            },
            cpn: self.cpn.clone(),
        };
        let volume = mpv.number("volume").map(|v| {
            (
                v.round().clamp(0.0, 100.0) as u32,
                mpv.flag("mute") == Some(true),
            )
        });
        if news(self.reported.as_ref(), &now, self.reported_at.elapsed()) {
            let first = self.reported.as_ref().is_none_or(|r| {
                r.video_id != now.video_id
                    || (r.state == lounge::LOADING && now.state != lounge::LOADING)
            });
            let out = if first {
                lounge::now_playing(Some(&now), &self.queue)
            } else {
                lounge::state_change(&now)
            };
            self.send(&[out]);
            self.reported = Some(now);
            self.reported_at = Instant::now();
        }
        if let Some(v) = volume.filter(|v| *v != self.volume) {
            self.volume = v;
            self.send(&[lounge::volume_changed(v.0, v.1)]);
        }
    }
}

/// Whether the phone would show something wrong without a new report. It
/// counts the seconds of a playing video by itself.
fn news(last: Option<&Playing>, now: &Playing, since: Duration) -> bool {
    let Some(last) = last else { return true };
    let since = since.as_secs_f64();
    let expected = match last.state {
        lounge::PLAYING => last.time + since,
        _ => last.time,
    };
    last.state != now.state
        || last.video_id != now.video_id
        || (last.duration - now.duration).abs() > 1.0
        || (expected - now.time).abs() > 2.5
        || since > 15.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: f64, state: i32) -> Playing {
        Playing {
            video_id: "aqz-KE-bpKQ".into(),
            time,
            duration: 600.0,
            state,
            cpn: String::new(),
        }
    }

    #[test]
    fn a_connection_that_fails_is_not_asked_for_at_once() {
        let mut retry = Retry::default();
        assert!(retry.due());
        // YouTube ends a listen after a while: the next one follows.
        assert!(retry.listen_ended(200, Duration::from_secs(20)));
        // At once, again and again: not in a tight loop.
        for wait in [5, 10, 20, 40, 80, 120, 120] {
            assert_eq!(retry.wait, Duration::from_secs(wait));
            assert!(!retry.listen_ended(200, Duration::ZERO) && !retry.due());
        }
        // It held for a while before the network broke.
        assert!(!retry.listen_ended(0, STEADY));
        assert!(retry.left() <= RETRY);
    }

    #[test]
    fn the_phone_hears_only_what_it_cannot_work_out() {
        let s = Duration::from_secs;
        let playing = at(100.0, lounge::PLAYING);
        assert!(news(None, &playing, s(0)));
        assert!(!news(Some(&playing), &at(105.0, lounge::PLAYING), s(5)));
        // A jump, a pause, and now and then anyway.
        assert!(news(Some(&playing), &at(160.0, lounge::PLAYING), s(5)));
        assert!(news(Some(&playing), &at(105.0, lounge::PAUSED), s(5)));
        assert!(news(Some(&playing), &at(116.0, lounge::PLAYING), s(16)));
        let paused = at(100.0, lounge::PAUSED);
        assert!(!news(Some(&paused), &at(100.0, lounge::PAUSED), s(10)));
    }
}
