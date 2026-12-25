//! Playing videos for a section.
//!
//! Every section has its own [`Playback`], and so its own idle mpv: mpv
//! cannot unload a script, and this way no option of one section reaches the
//! other. mpv waits between videos, so a video opens without a program
//! start.
//!
//! A section watches a video with one closure, which has the [`Player`] to
//! itself on a worker thread until the user leaves the video. The window's
//! thread only forwards buttons ([`Playback::key`]) and picks up how it ended
//! ([`Playback::finished`]).
//!
//! The video covers the app's own window ([`set_window`]), which keeps the
//! keyboard. So every button takes the same way, whichever device it is on.

use eframe::egui;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use tv_input::Action;
use tv_platform::remote_keys::RemoteKey;
use tv_platform::video_window;
use tv_player::{Client, Config, Event, Player, Value};

/// The app's window, and the part of it where videos play.
static APP: OnceLock<isize> = OnceLock::new();
static WINDOW: OnceLock<isize> = OnceLock::new();
/// The mpv that plays now, in whichever section.
static PLAYING: Mutex<Option<Arc<Client>>> = Mutex::new(None);

/// Play videos inside the app's window (its `HWND`). Call it on the window's
/// thread, before the sections are made. Without it, mpv opens a window of its
/// own.
pub fn set_window(window: isize) {
    let _ = APP.set(window);
    if let Some(place) = video_window::create(window) {
        let _ = WINDOW.set(place);
    }
}

/// A session's video has just opened.
pub fn opened(player: &mut Player) {
    if let Some(window) = APP.get() {
        crate::refresh::fit(player, *window);
    }
    if let Ok(client) = player.client() {
        crate::upscaling::opened(client);
        let client = client.clone();
        std::thread::spawn(move || log_decoder(&client));
    }
}

/// Write down what decodes the video: the graphics card, or the processor when
/// the card cannot.
fn log_decoder(client: &Client) {
    let text = |name| {
        let value = client.get_property(name).ok()?;
        value.as_str().map(str::to_string)
    };
    let number = |name| client.get_property(name).ok()?.as_f64();
    let mut from = None;
    // It can take a while when the server has to make the video.
    for _ in 0..120 {
        std::thread::sleep(Duration::from_millis(500));
        let way = text("hwdec-current").filter(|way| way != "no" && !way.is_empty());
        // mpv says "no" until the first picture, so look if it moves.
        let now = number("time-pos");
        let plays = now.is_some_and(|now| now > *from.get_or_insert(now) + 2.0);
        if way.is_none() && !plays {
            continue;
        }
        let codec = text("video-format").unwrap_or_default();
        let what = format!("{codec}, {} lines", number("height").unwrap_or(0.0));
        match way {
            Some(way) => tv_platform::log!("the graphics card decodes the video ({what}, {way})"),
            None => tv_platform::log!("the processor decodes the video ({what})"),
        }
        return;
    }
}

/// Press a media button in the video that plays. False when none does.
pub fn media_key(key: RemoteKey) -> bool {
    let Some(client) = playing() else {
        return false;
    };
    let key = match key {
        RemoteKey::PlayPause => "PLAYPAUSE",
        RemoteKey::Play => "PLAY",
        RemoteKey::Pause => "PAUSE",
        RemoteKey::Stop => "STOP",
        RemoteKey::FastForward => "FORWARD",
        RemoteKey::Rewind => "REWIND",
        // These come as an `Action`.
        RemoteKey::Home | RemoteKey::Menu => return false,
    };
    client.send(&["keypress".into(), key.into()]).is_ok()
}

/// What plays, for a phone.
#[derive(Debug, Clone, PartialEq)]
pub struct Playing {
    pub title: String,
    /// In seconds, like the length. That is zero for a live stream.
    pub at: f64,
    pub length: f64,
    pub paused: bool,
}

/// The video that plays now, in whichever section. `None` also while it is
/// being opened.
pub fn now() -> Option<Playing> {
    let client = playing()?;
    let number = |name| client.get_property(name).ok()?.as_f64();
    let at = number("time-pos")?.max(0.0);
    let title = client.get_property("media-title").ok()?;
    let paused = client.get_property("pause").ok()?.as_bool()?;
    // Then the time stands still, too.
    let waits = client.get_property("paused-for-cache").ok()?.as_bool()?;
    Some(Playing {
        title: title
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(200)
            .collect(),
        at,
        length: number("duration").unwrap_or(0.0).max(0.0),
        paused: paused || waits,
    })
}

/// Go to `to` seconds in the video that plays.
pub fn seek(to: f64) {
    if let Some(client) = playing() {
        let to = Value::Num(to.max(0.0));
        let _ = client.send(&["seek".into(), to, "absolute".into()]);
    }
}

/// Not under the lock: an mpv that hangs must not hold up a button.
fn playing() -> Option<Arc<Client>> {
    PLAYING.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_playing(client: Option<Arc<Client>>) {
    if let Some(window) = WINDOW.get() {
        video_window::set_playing(*window, client.is_some());
    }
    *PLAYING.lock().unwrap_or_else(|e| e.into_inner()) = client;
}

/// How a watch session ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exit {
    /// The video ended or the user left it: back to the screen before.
    Back,
    /// The user pressed Home.
    Home,
    /// It could not play. A sentence for the user.
    Failed(String),
    /// mpv went away. The session wants to go on in a new one. Never comes
    /// out of [`Playback::finished`].
    Again,
}

type Session = Box<dyn FnMut(&mut Player) -> Exit + Send>;

/// An mpv that leaves a command this long without an answer hangs.
const HANGS: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Shared {
    active: AtomicBool,
    /// The session that waits for mpv to start. Until then the user can call
    /// it off.
    waiting: Mutex<Option<u64>>,
    client: Mutex<Option<Arc<Client>>>,
    /// Straight to the session, not through mpv.
    events: OnceLock<Sender<Event>>,
    exit: Mutex<Option<Exit>>,
}

impl Shared {
    fn client(&self) -> MutexGuard<'_, Option<Arc<Client>>> {
        self.client.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn waiting(&self) -> MutexGuard<'_, Option<u64>> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn exit(&self) -> MutexGuard<'_, Option<Exit>> {
        self.exit.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Get out of the video without mpv's help.
    fn leave(&self, how: Exit) {
        // Not one moment between "it waits" and "it plays".
        let mut waiting = self.waiting();
        if waiting.take().is_some() {
            *self.exit() = Some(how);
            self.active.store(false, Ordering::SeqCst);
            return;
        }
        if let Some(events) = self.events.get() {
            let event = if how == Exit::Home {
                Event::Home
            } else {
                Event::Back
            };
            let _ = events.send(event);
        }
        if let Some(client) = &*self.client()
            && client.silence() > HANGS
        {
            client.give_up();
        }
    }
}

pub struct Playback {
    sessions: Sender<(u64, Session)>,
    count: AtomicU64,
    shared: Arc<Shared>,
}

impl Playback {
    /// Starts mpv in the background.
    pub fn new(ctx: &egui::Context, mut config: Config) -> Self {
        match font_args() {
            Ok(args) => config.extra_args.extend(args),
            Err(e) => tv_platform::log!("the player has no font ({e})"),
        }
        // What the graphics card needs for upscaling takes a while to make.
        let ready = tv_platform::dirs::cache_dir(tv_platform::dirs::APP).join("gpu");
        let ready = format!("--gpu-shader-cache-dir={}", ready.display());
        config.extra_args.push(ready);
        let config = Config {
            window: WINDOW.get().copied(),
            ..config
        };
        let (sessions, queue) = channel();
        let shared = Arc::new(Shared::default());
        let (ctx, for_worker) = (ctx.clone(), shared.clone());
        std::thread::spawn(move || worker(&queue, &for_worker, config, &ctx));
        Self {
            sessions,
            count: AtomicU64::new(0),
            shared,
        }
    }

    /// Watch something. Ignored while another session runs.
    pub fn run(&self, session: impl FnMut(&mut Player) -> Exit + Send + 'static) {
        if self.shared.active.swap(true, Ordering::SeqCst) {
            return;
        }
        let id = self.count.fetch_add(1, Ordering::Relaxed);
        *self.shared.waiting() = Some(id);
        if self.sessions.send((id, Box::new(session))).is_err() {
            *self.shared.exit() = Some(Exit::Failed("The player stopped working".into()));
            self.shared.active.store(false, Ordering::SeqCst);
        }
    }

    /// A video plays, or is about to.
    pub fn active(&self) -> bool {
        self.shared.active.load(Ordering::SeqCst)
    }

    /// How the last session ended. Gives every ending once.
    pub fn finished(&self) -> Option<Exit> {
        if self.active() {
            return None;
        }
        self.shared.exit().take()
    }

    /// The mpv of the video that plays now, for another thread.
    pub fn now_playing(&self) -> impl Fn() -> Option<Arc<Client>> + Send + 'static {
        let shared = self.shared.clone();
        move || {
            let client = shared.client().clone();
            client.filter(|_| shared.active.load(Ordering::SeqCst))
        }
    }

    /// End the video, as Back does with nothing open over it.
    pub fn leave(&self) {
        self.shared.leave(Exit::Back);
    }

    /// Press a button in the player. Home goes past mpv, so it also gets the
    /// user out when mpv hangs. Back does then, and while mpv still starts:
    /// there is nothing open that it could close first.
    pub fn key(&self, action: Action) {
        if action == Action::Home {
            return self.shared.leave(Exit::Home);
        }
        if action == Action::Back && (self.shared.waiting().is_some() || self.hangs()) {
            return self.shared.leave(Exit::Back);
        }
        let Some(key) = key_name(action) else { return };
        if let Some(client) = &*self.shared.client() {
            let _ = client.send(&["keypress".into(), key.into()]);
        }
    }

    fn hangs(&self) -> bool {
        let client = self.shared.client();
        client.as_ref().is_some_and(|c| c.silence() > HANGS)
    }
}

fn key_name(action: Action) -> Option<&'static str> {
    Some(match action {
        Action::Up => "UP",
        Action::Down => "DOWN",
        Action::Left => "LEFT",
        Action::Right => "RIGHT",
        Action::Ok | Action::OkLong => "ENTER",
        Action::Back => "ESC",
        Action::Options => "MENU",
        _ => return None,
    })
}

fn worker(queue: &Receiver<(u64, Session)>, shared: &Shared, config: Config, ctx: &egui::Context) {
    let mut player = Player::new(config);
    let _ = shared.events.set(player.sender());
    start(&mut player, shared);
    while let Ok((id, mut session)) = queue.recv() {
        let exit = loop {
            // mpv may have gone since the last video.
            let error = start(&mut player, shared);
            // What came before this is over. Later buttons are for the video.
            while player.poll_event().is_some() {}
            if shared.waiting().take_if(|w| *w == id).is_none() {
                break None;
            }
            let exit = match error {
                Some(e) => Exit::Failed(no_player(&e)),
                None => {
                    if let Ok(client) = player.client() {
                        crate::subtitles::apply(client);
                        crate::upscaling::apply(client);
                    }
                    set_playing(player.client().ok().cloned());
                    session(&mut player)
                }
            };
            if exit != Exit::Again {
                break Some(exit);
            }
            *shared.waiting() = Some(id);
            // The user may have left just before that.
            let left = std::iter::from_fn(|| player.poll_event()).find_map(|event| match event {
                Event::Back => Some(Exit::Back),
                Event::Home => Some(Exit::Home),
                _ => None,
            });
            if left.is_some() && shared.waiting().take().is_some() {
                break left;
            }
        };
        crate::upscaling::closed();
        // The user left before the video.
        let Some(mut exit) = exit else {
            set_playing(None);
            continue;
        };
        set_playing(None);
        // Without waiting: an mpv that hangs must not keep the user here.
        if let Ok(client) = player.client() {
            let _ = client.send(&["stop".into()]);
        }
        if let Exit::Failed(why) = &exit {
            tv_platform::log!("playback failed: {why}");
        }
        // What this video left behind is not for the next one.
        while let Some(event) = player.poll_event() {
            // An mpv that hangs can fail the video before the button counts.
            match event {
                Event::Home if matches!(exit, Exit::Failed(_)) => exit = Exit::Home,
                Event::Back if matches!(exit, Exit::Failed(_)) => exit = Exit::Back,
                _ => {}
            }
        }
        *shared.exit() = Some(exit);
        shared.active.store(false, Ordering::SeqCst);
        ctx.request_repaint();
        // The user need not wait for this. The next video does.
        crate::refresh::restore(&player);
        // A new mpv now if this one hangs or is gone.
        start(&mut player, shared);
    }
}

/// mpv's options for the font of the app: the control bars and mpv's own
/// messages use it, and Windows does not have it. mpv reads the folder only
/// once, before it draws its first text.
fn font_args() -> std::io::Result<[String; 2]> {
    let dir = tv_platform::dirs::cache_dir(tv_platform::dirs::APP).join("fonts");
    std::fs::create_dir_all(&dir)?;
    for (name, data) in tv_ui::theme::FONT_FILES {
        let path = dir.join(name);
        // The other section's mpv may have the file open.
        if std::fs::metadata(&path).is_ok_and(|m| m.len() == data.len() as u64) {
            continue;
        }
        std::fs::write(&path, data)?;
    }
    Ok([
        format!("--osd-fonts-dir={}", dir.display()),
        "--osd-font=Inter".into(),
    ])
}

/// The sentence for the TV when mpv did not start. The log has the reason.
pub fn no_player(e: &std::io::Error) -> String {
    let what = match e.kind() {
        std::io::ErrorKind::NotFound => "is missing. Install BeaverTV again",
        _ => "did not start. Try again",
    };
    format!("The video player {what}")
}

fn start(player: &mut Player, shared: &Shared) -> Option<std::io::Error> {
    let error = player.start().err();
    if let Some(e) = &error {
        tv_platform::log!("the player did not start: {e}");
    }
    *shared.client() = player.client().ok().cloned();
    error
}

/// Whether a video did not start because mpv is gone or hangs. The session
/// goes on in a new one then ([`Exit::Again`]).
pub fn mpv_is_gone(e: &std::io::Error) -> bool {
    use std::io::ErrorKind::{InvalidInput, Other};
    !matches!(e.kind(), InvalidInput | Other)
}

/// Run slow work (a server request) on its own thread while the user can
/// still leave with Back or Home. For use inside a session.
pub fn wait_for<T: Send + 'static>(
    player: &Player,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Exit> {
    let (send, result) = channel();
    std::thread::spawn(move || {
        let _ = send.send(work());
    });
    loop {
        match result.recv_timeout(Duration::from_millis(30)) {
            Ok(value) => return Ok(value),
            Err(RecvTimeoutError::Disconnected) => {
                return Err(Exit::Failed("Something went wrong".into()));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        while let Some(event) = player.poll_event() {
            match event {
                Event::Back => return Err(Exit::Back),
                Event::Home => return Err(Exit::Home),
                _ => {}
            }
        }
    }
}

/// The parts that both control bars have.
const SHARED: [(&str, &str); 2] = [
    (
        "--@include player-extras.lua",
        include_str!("../../../assets/player-extras.lua"),
    ),
    (
        "--@include player-buttons.lua",
        include_str!("../../../assets/player-buttons.lua"),
    ),
];

/// A control bar with the shared parts in it.
pub fn with_shared(text: &str) -> String {
    SHARED
        .iter()
        .fold(text.to_owned(), |all, (line, part)| all.replace(line, part))
}

/// Put a control bar that is built into the program where mpv can read it.
pub fn script(name: &str, text: &str) -> std::io::Result<PathBuf> {
    let dir = tv_platform::dirs::cache_dir(tv_platform::dirs::APP);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(name);
    std::fs::write(&path, with_shared(text))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Runs a session with something that is not mpv.
    fn exit_with(program: &str) -> Exit {
        let playback = Playback::new(
            &egui::Context::default(),
            Config {
                mpv: Some(program.into()),
                ..Config::default()
            },
        );
        playback.run(|_| panic!("nothing can play"));
        ending(&playback)
    }

    fn ending(playback: &Playback) -> Exit {
        let start = Instant::now();
        loop {
            if let Some(exit) = playback.finished() {
                assert_eq!(playback.finished(), None, "every ending comes once");
                return exit;
            }
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_video_can_be_left_before_mpv_is_there() {
        let (sessions, queue) = channel();
        let playback = Playback {
            sessions,
            count: AtomicU64::new(0),
            shared: Arc::default(),
        };
        for (button, exit) in [(Action::Back, Exit::Back), (Action::Home, Exit::Home)] {
            playback.run(|_| panic!("the user has left"));
            playback.key(Action::Ok);
            assert!(playback.active());
            playback.key(button);
            assert_eq!(playback.finished(), Some(exit));
        }
        // The next video does not suffer from it.
        playback.run(|_| panic!("nothing can play"));
        let config = Config {
            mpv: Some(r"C:\no-such-folder\mpv.exe".into()),
            ..Config::default()
        };
        let shared = playback.shared.clone();
        std::thread::spawn(move || worker(&queue, &shared, config, &egui::Context::default()));
        assert!(matches!(ending(&playback), Exit::Failed(_)));
    }

    #[test]
    fn without_a_working_mpv_there_is_a_sentence() {
        let missing = exit_with(r"C:\no-such-folder\mpv.exe");
        let text = "The video player is missing. Install BeaverTV again";
        assert_eq!(missing, Exit::Failed(text.into()));
        let broken = exit_with(r"C:\Windows\System32\whoami.exe");
        let text = "The video player did not start. Try again";
        assert_eq!(broken, Exit::Failed(text.into()));
    }

    #[test]
    fn control_bars_get_all_their_shared_parts() {
        for bar in [
            include_str!("../../../assets/cattube-osd.lua"),
            include_str!("../../../assets/catfyn-osd.lua"),
        ] {
            for (line, _) in SHARED {
                assert_eq!(bar.matches(line).count(), 1, "{line}");
            }
            assert!(!with_shared(bar).contains("\n--@include"));
        }
    }
}
