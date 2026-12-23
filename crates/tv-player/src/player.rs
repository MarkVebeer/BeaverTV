//! The player the app uses: one mpv process, kept running between videos.

use crate::client::{Client, Value};
use crate::json::Json;
use crate::process::{Process, find_mpv};
use crate::transport::{Stream, unique_address};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// The first start after a boot reads mpv from disk and past the virus
/// scanner, so this is generous.
const START_TIMEOUT: Duration = Duration::from_secs(15);

/// The first command of a list decides if a held key repeats. `cycle` alone
/// does, and would flicker between pause and play. (The `nonrepeatable`
/// prefix is newer than mpv 0.37.)
const TOGGLE_PAUSE: &str = "ignore; cycle pause";

/// For mpv's `audio-spdif`: every kind of Dolby and DTS that an amplifier may
/// take as it is. mpv then has the sound device to itself. It decodes the
/// sound as usual when the device refuses.
pub const DOLBY_DTS: &str = "ac3,eac3,truehd,dts-hd";

/// What mpv does with the keys it gets. Back and Home only report to
/// the app, which decides what they mean on the current screen.
const KEYS: &[(&str, &str)] = &[
    ("LEFT", "no-osd seek -10"),
    ("RIGHT", "no-osd seek 10"),
    ("REWIND", "no-osd seek -10"),
    ("FORWARD", "no-osd seek 10"),
    ("ENTER", TOGGLE_PAUSE),
    ("KP_ENTER", TOGGLE_PAUSE),
    ("SPACE", TOGGLE_PAUSE),
    // An air mouse remote sends its OK and Back as clicks. As a key press,
    // OK also reaches a control bar script that took over ENTER.
    ("MBTN_LEFT", "keypress ENTER"),
    ("MBTN_RIGHT", "script-message tv-back"),
    ("PLAYPAUSE", TOGGLE_PAUSE),
    ("PLAY", "set pause no"),
    ("PAUSE", "set pause yes"),
    ("ESC", "script-message tv-back"),
    ("BS", "script-message tv-back"),
    ("GO_BACK", "script-message tv-back"),
    // The name of GO_BACK in mpv 0.37.
    ("BACK", "script-message tv-back"),
    ("STOP", "script-message tv-back"),
    ("CLOSE_WIN", "script-message tv-back"),
    ("HOME", "script-message tv-home"),
    ("HOMEPAGE", "script-message tv-home"),
];

/// Called on the reader thread after each new [`Event`], for example to
/// repaint the app. It must not call the [`Player`].
pub type Waker = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct Config {
    /// mpv's program file. `None` looks beside our program, then on the PATH.
    pub mpv: Option<PathBuf>,
    /// Draw into this window (its `HWND`) instead of a window of mpv's own.
    /// mpv fills it with a child window, which is only there while a video
    /// is. The keyboard stays with the window: send keys on with mpv's
    /// `keypress` command.
    pub window: Option<isize>,
    /// For a window of mpv's own.
    pub fullscreen: bool,
    /// More mpv options, after our own.
    pub extra_args: Vec<String>,
    pub waker: Option<Waker>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mpv: None,
            window: None,
            fullscreen: true,
            extra_args: Vec::new(),
            waker: None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Media<'a> {
    File(&'a Path),
    /// `http://` or `https://`.
    Url(&'a str),
}

#[derive(Debug, Clone, Default)]
pub struct PlayOptions {
    /// Where to start, in seconds.
    pub start: f64,
    pub title: Option<String>,
    /// More mpv options (name without dashes, value) for this video only.
    /// Lists take one entry per item, for example
    /// `http-header-fields-append`. Subtitles on a server belong in
    /// `subtitles`: mpv opens `sub-files` before it starts the video.
    pub options: Vec<(String, String)>,
    /// Separate subtitle files. They load while the video already plays, so
    /// one that cannot be reached holds nothing up.
    pub subtitles: Vec<Subtitle>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Subtitle {
    pub url: String,
    /// Shown in the list of subtitles.
    pub title: String,
    /// Language code, such as `eng`. May be empty.
    pub lang: String,
    /// Turn it on when it has loaded. mpv's own choice (`slang`) is made
    /// before that and does not see these files.
    pub select: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EndReason {
    /// Played to the end.
    Finished,
    /// Stopped, or replaced by another video.
    Stopped,
    Failed(String),
}

/// `id` is what [`Player::play`] returned.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The video is open and starts to play.
    Loaded {
        id: u64,
    },
    Ended {
        id: u64,
        reason: EndReason,
        /// The last known position, to resume from.
        position: Option<f64>,
    },
    Paused(bool),
    Back,
    Home,
    /// Any other `script-message` from a script inside mpv, with all its
    /// arguments.
    Message(Vec<String>),
    /// mpv is gone without being asked. The next [`Player::play`] starts it
    /// again.
    Exited,
}

/// What plays now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// The current video, `None` when idle.
    pub id: Option<u64>,
    pub loaded: bool,
    pub paused: bool,
    pub position: Option<f64>,
    pub duration: Option<f64>,
}

/// What the reader thread knows about the videos.
#[derive(Default)]
struct Progress {
    now: Mutex<Now>,
    changed: Condvar,
}

#[derive(Default)]
struct Now {
    state: State,
    /// The highest id that has ended.
    ended: u64,
    /// mpv is gone.
    gone: bool,
}

impl Progress {
    /// Waits until a video is open. False when it ended before that.
    fn wait_loaded(&self, id: u64) -> bool {
        let over = |now: &Now| now.gone || now.ended >= id;
        let loaded = |now: &Now| now.state.id == Some(id) && now.state.loaded;
        let now = self
            .changed
            .wait_while(self.now.lock().unwrap(), |now| !over(now) && !loaded(now))
            .unwrap();
        !over(&now)
    }
}

struct Running {
    // Dropped in this order: the connection first, then the process.
    client: Arc<Client>,
    process: Process,
    progress: Arc<Progress>,
    /// mpv counts its videos from 1 in every process; we never reuse an id.
    first_id: u64,
}

/// The methods wait for mpv's answer. Starting takes longest, so call
/// [`Player::start`] when the app opens, away from the thread that draws.
pub struct Player {
    config: Config,
    running: Option<Running>,
    events: Receiver<Event>,
    send: Sender<Event>,
    next_first_id: u64,
    /// Counts the calls of `play`. Held while subtitles are sent, so they
    /// cannot land on the video after theirs.
    turn: Arc<Mutex<u64>>,
}

impl Player {
    pub fn new(config: Config) -> Self {
        let (send, events) = channel();
        Self {
            config,
            running: None,
            events,
            send,
            next_first_id: 0,
            turn: Arc::default(),
        }
    }

    /// Starts mpv if it is not running.
    pub fn start(&mut self) -> io::Result<()> {
        if let Some(running) = &mut self.running
            && running.process.exit_status().is_none()
            && running.client.get_property("pid").is_ok()
        {
            return Ok(());
        }
        self.end_process();
        let program = match &self.config.mpv {
            Some(path) => path.clone(),
            None => find_mpv()
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "mpv is not installed"))?,
        };
        let address = unique_address();
        let mut process = Process::start(&program, &arguments(&self.config, &address))?;
        let stream = match connect(&address, &mut process) {
            Ok(stream) => stream,
            Err(e) => {
                process.finish(Duration::ZERO);
                return Err(e);
            }
        };

        let first_id = self.next_first_id;
        let progress = Arc::new(Progress::default());
        let mut tracker = Tracker {
            progress: progress.clone(),
            first_id,
        };
        let send = self.send.clone();
        let waker = self.config.waker.clone();
        let client = Client::new(stream, move |message| {
            if let Some(event) = tracker.handle(message) {
                let _ = send.send(event);
                if let Some(waker) = &waker {
                    waker();
                }
            }
        })?;
        for (i, name) in ["time-pos", "duration", "pause"].iter().enumerate() {
            client.command(&[
                "observe_property".into(),
                Value::Num(i as f64 + 1.0),
                (*name).into(),
            ])?;
        }
        // From 0.42 on, mpv has a second way to load from the net. It ignores
        // `stream-lavf-o`, so it gives up where the sections want it to try
        // again. Older versions do not know the option.
        let _ = client.set_property("curl-enabled", false);
        // Only for the log.
        let _ = client.command(&["request_log_messages".into(), "error".into()]);
        for (key, command) in KEYS {
            // Key names differ between mpv versions. An unknown one is no
            // reason not to play.
            match client.command(&["keybind".into(), (*key).into(), (*command).into()]) {
                Err(e) if e.kind() != io::ErrorKind::Other => return Err(e),
                _ => {}
            }
        }
        self.running = Some(Running {
            client: Arc::new(client),
            process,
            progress,
            first_id,
        });
        Ok(())
    }

    /// Plays a video in place of the current one and returns its id. It
    /// returns before the video is open: [`Event::Loaded`] or
    /// [`Event::Ended`] follows.
    pub fn play(&mut self, media: Media, options: &PlayOptions) -> io::Result<u64> {
        let url = address_of(media)?;
        self.start()?;
        let Some(running) = &self.running else {
            return Err(not_running());
        };
        let mut file_options = Vec::new();
        if options.start.is_finite() && options.start > 0.0 {
            // "+" keeps a time from being read as anything else.
            file_options.push((
                "start".into(),
                format!("+{:.3}", options.start).as_str().into(),
            ));
        }
        if let Some(title) = &options.title {
            file_options.push(("force-media-title".into(), title.as_str().into()));
        }
        for (name, value) in &options.options {
            file_options.push((name.clone(), value.as_str().into()));
        }
        let turn = {
            let mut turn = self.turn.lock().unwrap();
            *turn += 1;
            *turn
        };
        running.client.set_property("pause", false)?;
        if self.config.window.is_none() {
            running.process.allow_foreground();
        }
        let reply = running.client.command_named(vec![
            ("name".into(), "loadfile".into()),
            ("url".into(), url.as_str().into()),
            ("flags".into(), "replace".into()),
            ("options".into(), Value::Map(file_options)),
        ])?;
        let entry = reply
            .get("playlist_entry_id")
            .and_then(Json::as_f64)
            .ok_or_else(|| io::Error::other("mpv did not name the new video"))?;
        let id = running.first_id + entry as u64;
        self.next_first_id = self.next_first_id.max(id);
        if !options.subtitles.is_empty() {
            let (client, progress) = (running.client.clone(), running.progress.clone());
            let (turns, subtitles) = (self.turn.clone(), options.subtitles.clone());
            std::thread::Builder::new()
                .name("mpv-subtitles".into())
                .spawn(move || {
                    if !progress.wait_loaded(id) {
                        return;
                    }
                    let now = turns.lock().unwrap();
                    if *now == turn {
                        add_subtitles(&client, &subtitles);
                    }
                })?;
        }
        Ok(id)
    }

    /// Ends the video. mpv closes its window and waits for the next one.
    pub fn stop(&self) -> io::Result<()> {
        self.client()?.command(&["stop".into()]).map(|_| ())
    }

    pub fn set_paused(&self, paused: bool) -> io::Result<()> {
        self.client()?.set_property("pause", paused)
    }

    pub fn toggle_pause(&self) -> io::Result<()> {
        self.client()?
            .command(&["cycle".into(), "pause".into()])
            .map(|_| ())
    }

    /// Moves by `seconds`, back when negative.
    pub fn seek_by(&self, seconds: f64) -> io::Result<()> {
        self.seek(seconds, "relative")
    }

    /// Moves to `seconds` from the start, exactly.
    pub fn seek_to(&self, seconds: f64) -> io::Result<()> {
        self.seek(seconds, "absolute+exact")
    }

    fn seek(&self, seconds: f64, how: &str) -> io::Result<()> {
        self.client()?
            .command(&["seek".into(), seconds.into(), how.into()])
            .map(|_| ())
    }

    /// The direct connection, for anything without a method here. A clone
    /// works on any thread and fails once this mpv is gone.
    pub fn client(&self) -> io::Result<&Arc<Client>> {
        self.running
            .as_ref()
            .map(|r| &r.client)
            .ok_or_else(not_running)
    }

    pub fn state(&self) -> State {
        self.running
            .as_ref()
            .map(|r| r.progress.now.lock().unwrap().state.clone())
            .unwrap_or_default()
    }

    /// Puts an event among mpv's own, for example [`Event::Home`]: that way
    /// the button also works while mpv hangs.
    pub fn sender(&self) -> Sender<Event> {
        self.send.clone()
    }

    /// The next event, if there is one.
    pub fn poll_event(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    /// The next event, waiting for it up to `timeout`.
    pub fn wait_event(&self, timeout: Duration) -> Option<Event> {
        self.events.recv_timeout(timeout).ok()
    }

    fn end_process(&mut self) {
        if let Some(Running {
            client,
            mut process,
            ..
        }) = self.running.take()
        {
            let asked = client.command(&["quit".into()]).is_ok();
            process.finish(Duration::from_secs(if asked { 2 } else { 0 }));
            drop(client);
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.end_process();
    }
}

/// mpv gives these up by itself when the video ends.
fn add_subtitles(client: &Client, subtitles: &[Subtitle]) {
    for subtitle in subtitles {
        let sent = client.send_async(&[
            "sub-add".into(),
            subtitle.url.as_str().into(),
            if subtitle.select { "select" } else { "auto" }.into(),
            subtitle.title.as_str().into(),
            subtitle.lang.as_str().into(),
        ]);
        if sent.is_err() {
            return;
        }
    }
}

fn not_running() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "mpv is not running")
}

fn arguments(config: &Config, address: &str) -> Vec<String> {
    let mut args: Vec<String> = [
        // Settings of an mpv the user has for themselves stay out.
        "--no-config",
        "--idle=yes",
        // No window while idle, so the app shows.
        "--force-window=no",
        "--keep-open=no",
        "--no-terminal",
        "--save-position-on-quit=no",
        "--resume-playback=no",
        // The graphics card decodes what it can. mpv leaves this off, and a
        // processor alone rarely keeps up with 4K.
        "--hwdec=auto-safe",
        // Pictures change together with the screen, and the sound follows by
        // an amount that nobody hears. mpv goes back to its usual way where
        // this does not work.
        "--video-sync=display-resample",
        // Only our keys. The on-screen controller needs a mouse.
        "--input-default-bindings=no",
        "--osc=no",
        // An air mouse moves the pointer all the time.
        "--cursor-autohide=always",
        // The control bars draw the position themselves.
        "--osd-bar=no",
    ]
    .map(String::from)
    .to_vec();
    if config.window.is_some() {
        // Otherwise Windows gives the media buttons to mpv as well, also
        // while another program is in front.
        args.push("--media-controls=no".into());
    }
    args.push(match config.window {
        // Window handles have 32 bits, and mpv takes no negative number.
        Some(window) => format!("--wid={}", window as u32),
        None => format!(
            "--fullscreen={}",
            if config.fullscreen { "yes" } else { "no" }
        ),
    });
    args.push(format!("--input-ipc-server={address}"));
    args.extend(config.extra_args.iter().cloned());
    args
}

fn connect(address: &str, process: &mut Process) -> io::Result<Stream> {
    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        // Until mpv has made the pipe this fails with "not found", and with
        // "busy" while mpv prepares the next instance.
        let error = match Stream::connect(address) {
            Ok(stream) => return Ok(stream),
            Err(e) => e,
        };
        if let Some(status) = process.exit_status() {
            return Err(io::Error::other(format!("mpv did not start ({status})")));
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("mpv is not reachable: {error}"),
            ));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn address_of(media: Media) -> io::Result<String> {
    let invalid = |text: &str| io::Error::new(io::ErrorKind::InvalidInput, text.to_string());
    match media {
        Media::File(path) => {
            // Absolute, so no file name can look like one of mpv's protocols.
            let path = std::path::absolute(path)?;
            if !path.is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("no such file: {}", path.display()),
                ));
            }
            path.to_str()
                .map(str::to_string)
                .ok_or_else(|| invalid("the file name is not valid Unicode"))
        }
        Media::Url(url) => {
            let (scheme, rest) = url.split_once("://").unwrap_or_default();
            let http = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
            if !http || rest.is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control())
            {
                return Err(invalid("not a web address"));
            }
            Ok(url.into())
        }
    }
}

/// Turns mpv's events into [`State`] and [`Event`].
struct Tracker {
    progress: Arc<Progress>,
    first_id: u64,
}

impl Tracker {
    fn handle(&mut self, message: Option<&Json>) -> Option<Event> {
        let event = self.update(message);
        self.progress.changed.notify_all();
        event
    }

    fn update(&mut self, message: Option<&Json>) -> Option<Event> {
        let mut now = self.progress.now.lock().unwrap();
        let Now { state, ended, gone } = &mut *now;
        let Some(message) = message else {
            *state = State::default();
            *gone = true;
            return Some(Event::Exited);
        };
        let text = |key: &str| message.get(key).and_then(Json::as_str);
        let id = || {
            message
                .get("playlist_entry_id")
                .and_then(Json::as_f64)
                .map(|n| self.first_id + n as u64)
        };
        match text("event")? {
            "start-file" => {
                *state = State {
                    id: id(),
                    paused: state.paused,
                    ..State::default()
                };
                None
            }
            "file-loaded" => {
                state.loaded = true;
                state.id.map(|id| Event::Loaded { id })
            }
            "end-file" => {
                let id = id()?;
                *ended = (*ended).max(id);
                let current = state.id == Some(id);
                let position = state.position.filter(|_| current);
                if current {
                    *state = State {
                        paused: state.paused,
                        ..State::default()
                    };
                }
                let reason = match text("reason") {
                    Some("eof") => EndReason::Finished,
                    Some("error") => {
                        let why = text("file_error").unwrap_or("unknown error");
                        tv_platform::log!("mpv could not play: {why}");
                        EndReason::Failed(why.into())
                    }
                    _ => EndReason::Stopped,
                };
                Some(Event::Ended {
                    id,
                    reason,
                    position,
                })
            }
            "property-change" => {
                let data = message.get("data");
                let number = data.and_then(Json::as_f64);
                match text("name")? {
                    // mpv clears these before end-file; the last value is the
                    // place to resume from.
                    "time-pos" if state.id.is_some() && number.is_some() => {
                        state.position = number;
                    }
                    "duration" if state.id.is_some() && number.is_some() => {
                        state.duration = number;
                    }
                    "pause" => {
                        let paused = data.and_then(Json::as_bool)?;
                        if state.paused != paused {
                            state.paused = paused;
                            return Some(Event::Paused(paused));
                        }
                    }
                    _ => {}
                }
                None
            }
            "client-message" => {
                let args: Vec<String> = message
                    .get("args")?
                    .as_arr()?
                    .iter()
                    .filter_map(|a| a.as_str().map(str::to_string))
                    .collect();
                match args.first()?.as_str() {
                    "tv-back" => Some(Event::Back),
                    "tv-home" => Some(Event::Home),
                    _ => Some(Event::Message(args)),
                }
            }
            "log-message" => {
                let (from, what) = (text("prefix")?, text("text")?);
                tv_platform::log!("mpv {from}: {}", what.trim());
                None
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse_json;

    #[test]
    fn only_files_and_web_addresses_play() {
        for bad in [
            "--script=x",
            "file:///etc/passwd",
            "ytdl://x",
            "http://",
            "http://a b",
        ] {
            assert!(address_of(Media::Url(bad)).is_err(), "{bad}");
        }
        assert!(address_of(Media::Url("HTTPS://example.com/a?b=c")).is_ok());
        assert!(address_of(Media::File(Path::new("no-such-file.mkv"))).is_err());
        let file = address_of(Media::File(Path::new("Cargo.toml"))).unwrap();
        assert!(Path::new(&file).is_absolute());
    }

    #[test]
    fn a_replaced_video_does_not_end_the_new_one() {
        let progress = Arc::new(Progress::default());
        let mut tracker = Tracker {
            progress: progress.clone(),
            first_id: 10,
        };
        let mut send = |line: &str| tracker.handle(Some(&parse_json(line).unwrap()));
        send(r#"{"event":"start-file","playlist_entry_id":1}"#);
        assert_eq!(
            send(r#"{"event":"file-loaded"}"#),
            Some(Event::Loaded { id: 11 })
        );
        send(r#"{"event":"property-change","name":"time-pos","data":7.5}"#);
        send(r#"{"event":"property-change","name":"time-pos"}"#);
        assert_eq!(
            send(r#"{"event":"end-file","reason":"stop","playlist_entry_id":1}"#),
            Some(Event::Ended {
                id: 11,
                reason: EndReason::Stopped,
                position: Some(7.5)
            })
        );
        send(r#"{"event":"start-file","playlist_entry_id":2}"#);
        send(r#"{"event":"property-change","name":"time-pos","data":1}"#);
        // A late end of the first video leaves the second alone.
        assert_eq!(
            send(r#"{"event":"end-file","reason":"stop","playlist_entry_id":1}"#),
            Some(Event::Ended {
                id: 11,
                reason: EndReason::Stopped,
                position: None
            })
        );
        assert_eq!(progress.now.lock().unwrap().state.id, Some(12));
        assert_eq!(progress.now.lock().unwrap().state.position, Some(1.0));
    }
}
