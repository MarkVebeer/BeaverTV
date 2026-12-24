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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use tv_input::Action;
use tv_platform::remote_keys::RemoteKey;
use tv_platform::video_window;
use tv_player::{Client, Config, Event, Player};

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
    let playing = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(client) = &*playing else {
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

#[derive(Default)]
struct Shared {
    active: AtomicBool,
    client: Mutex<Option<Arc<Client>>>,
    /// Straight to the session, not through mpv.
    events: OnceLock<Sender<Event>>,
    exit: Mutex<Option<Exit>>,
}

impl Shared {
    fn client(&self) -> MutexGuard<'_, Option<Arc<Client>>> {
        self.client.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn exit(&self) -> MutexGuard<'_, Option<Exit>> {
        self.exit.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub struct Playback {
    sessions: Sender<Session>,
    shared: Arc<Shared>,
}

impl Playback {
    /// Starts mpv in the background.
    pub fn new(ctx: &egui::Context, mut config: Config) -> Self {
        match font_args() {
            Ok(args) => config.extra_args.extend(args),
            Err(e) => tv_platform::log!("the player has no font ({e})"),
        }
        let config = Config {
            window: WINDOW.get().copied(),
            ..config
        };
        let (sessions, queue) = channel::<Session>();
        let shared = Arc::new(Shared::default());
        let (ctx, for_worker) = (ctx.clone(), shared.clone());
        std::thread::spawn(move || worker(&queue, &for_worker, config, &ctx));
        Self { sessions, shared }
    }

    /// Watch something. Ignored while another session runs.
    pub fn run(&self, session: impl FnMut(&mut Player) -> Exit + Send + 'static) {
        if self.shared.active.swap(true, Ordering::SeqCst) {
            return;
        }
        if self.sessions.send(Box::new(session)).is_err() {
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
        if let Some(events) = self.shared.events.get() {
            let _ = events.send(Event::Back);
        }
    }

    /// Press a button in the player. Home goes past mpv, so it also gets the
    /// user out when mpv hangs.
    pub fn key(&self, action: Action) {
        if action == Action::Home {
            if let Some(events) = self.shared.events.get() {
                let _ = events.send(Event::Home);
            }
            return;
        }
        let Some(key) = key_name(action) else { return };
        if let Some(client) = &*self.shared.client() {
            let _ = client.send(&["keypress".into(), key.into()]);
        }
    }
}

fn key_name(action: Action) -> Option<&'static str> {
    #[allow(unreachable_patterns)]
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

fn worker(queue: &Receiver<Session>, shared: &Shared, config: Config, ctx: &egui::Context) {
    let mut player = Player::new(config);
    let _ = shared.events.set(player.sender());
    start(&mut player, shared);
    while let Ok(mut session) = queue.recv() {
        let exit = loop {
            // mpv may have gone since the last video. Home counts from the
            // moment that this one was asked for.
            let error = start(&mut player, shared);
            let mut home = false;
            while let Some(event) = player.poll_event() {
                home |= event == Event::Home;
            }
            let exit = match error {
                _ if home => Exit::Home,
                Some(e) => Exit::Failed(no_player(&e)),
                None => {
                    if let Ok(client) = player.client() {
                        crate::subtitles::apply(client);
                    }
                    set_playing(player.client().ok().cloned());
                    session(&mut player)
                }
            };
            if exit != Exit::Again {
                break exit;
            }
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
        while player.poll_event().is_some() {}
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
fn no_player(e: &std::io::Error) -> String {
    let what = match e.kind() {
        std::io::ErrorKind::NotFound => "is missing. Please install BeaverTV again",
        _ => "did not start. Please try again",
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

/// The part that both control bars have.
const EXTRAS: (&str, &str) = (
    "--@include player-extras.lua",
    include_str!("../../../assets/player-extras.lua"),
);

/// Put a control bar that is built into the program where mpv can read it.
pub fn script(name: &str, text: &str) -> std::io::Result<PathBuf> {
    let dir = tv_platform::dirs::cache_dir(tv_platform::dirs::APP);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(name);
    std::fs::write(&path, text.replace(EXTRAS.0, EXTRAS.1))?;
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
    fn without_a_working_mpv_there_is_a_sentence() {
        let missing = exit_with(r"C:\no-such-folder\mpv.exe");
        let text = "The video player is missing. Please install BeaverTV again";
        assert_eq!(missing, Exit::Failed(text.into()));
        let broken = exit_with(r"C:\Windows\System32\whoami.exe");
        let text = "The video player did not start. Please try again";
        assert_eq!(broken, Exit::Failed(text.into()));
    }
}
