//! The home screen's menu and the settings that belong to no section. The
//! remote's menu button opens a few tiles (`quick`), and one of them leads to
//! the page with all settings (`settings`). Here is what both share: the
//! values, saving them, the power of the PC, and updates.

mod quick;
mod settings;

use crate::passthrough;
use crate::refresh;
use crate::update::{self, Failure, Update};
use crate::upscaling::{self, Mode};
use eframe::egui::{self, Align2};
use settings::UPDATES;
use std::borrow::Cow;
use std::path::PathBuf;
use std::time::Duration;
use tv_input::Action;
use tv_platform::{autostart, dirs, power};
use tv_ui::canvas::Canvas;
use tv_ui::jobs::Jobs;
use tv_ui::theme::{self, Weight};
use tv_ui::widgets::{self, ButtonStyle, RowKind};

/// How often the app looks for a new version by itself.
const LOOK_EVERY: Duration = Duration::from_secs(10 * 60);
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Exit,
    Sleep,
    ShutDown,
    Autostart,
    OpenAt,
    Dim,
    Upscaling,
    MatchRate,
    Passthrough,
    Remote,
    Update,
    /// Leads to the page with all settings.
    Settings,
}

/// What of the menu is on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Closed,
    Quick,
    Settings,
}

/// How a row looks, as a tile and on the settings page.
struct Face<'a> {
    icon: &'static str,
    title: &'static str,
    value: Cow<'a, str>,
    kind: Option<RowKind>,
    /// It does something now, so its tile has some colour.
    on: bool,
}

/// Minutes until the home screen goes dark. Zero: never.
const DIM: [u32; 3] = [0, 5, 15];

/// What a button press asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Task {
    Exit,
    Sleep,
    ShutDown,
    Autostart(bool),
    Save,
    Update,
}

#[derive(Debug, Clone, PartialEq)]
enum Updates {
    /// Not looked yet.
    Unknown,
    Looking,
    Current,
    Found(Update),
    /// With the percent that is here.
    Loading(Update, u8),
    /// The installer is on this PC.
    Ready(Update, PathBuf),
    /// The installer is being checked and started.
    Opening(Update),
    Failed(&'static str),
}

enum Message {
    Looked(Result<Option<Update>, Failure>),
    /// The same, but nobody asked for it.
    LookedAlone(Option<Update>),
    Progress(u8),
    Loaded(Update, Result<PathBuf, Failure>),
    Opened(Update, Result<(), Failure>),
    /// Something with the PC's power did not work.
    Power(String),
}

pub struct Menu {
    place: Place,
    /// Where the user was when a page of its own opened.
    before: Place,
    /// The selected one of the tiles.
    spot: usize,
    /// The selected group on the settings page.
    group: usize,
    /// The selected row in it, `None` while the group itself is selected.
    row: Option<usize>,
    /// The question before shutting down, and whether "Shut down" is
    /// selected in it.
    asking: Option<bool>,
    autostart: bool,
    /// The names of the sections.
    apps: Vec<&'static str>,
    /// The section that opens at the start, `None` for the home screen.
    open_at: Option<usize>,
    dim: u32,
    /// How a small video is made large.
    upscaling: Mode,
    /// The screen changes its rate for a video.
    match_rate: bool,
    /// Dolby and DTS go to the amplifier as they are.
    passthrough: bool,
    /// How the phone remote is.
    remote: String,
    /// The user wants its page.
    wants_remote: bool,
    updates: Updates,
    error: Option<String>,
    jobs: Jobs<Message>,
}

impl Menu {
    pub fn new(ctx: &egui::Context, apps: Vec<&'static str>) -> Self {
        let text = std::fs::read_to_string(settings_path()).unwrap_or_default();
        let upscaling = value(&text, "upscaling").and_then(Mode::parse);
        let upscaling = upscaling.unwrap_or_default();
        upscaling::want(upscaling);
        let match_rate = value(&text, "match_frame_rate") == Some("on");
        refresh::want(match_rate);
        let passthrough = value(&text, "audio_passthrough") == Some("on");
        passthrough::want(passthrough);
        Self {
            place: Place::Closed,
            before: Place::Quick,
            spot: 0,
            group: 0,
            row: None,
            asking: None,
            autostart: false,
            open_at: parse_open_at(&text, &apps),
            dim: parse_dim(&text),
            upscaling,
            match_rate,
            passthrough,
            remote: String::new(),
            wants_remote: false,
            apps,
            updates: Updates::Unknown,
            error: None,
            jobs: Jobs::new(ctx),
        }
    }

    /// Look for a new version now and then, for as long as the app runs.
    pub fn watch_updates(&self) {
        let (send, ctx) = self.jobs.sender();
        std::thread::spawn(move || {
            update::clean_up();
            // The start has enough to do.
            std::thread::sleep(Duration::from_secs(5));
            let mut trouble = None;
            loop {
                match update::check() {
                    Ok(found) => {
                        trouble = None;
                        if send.send(Message::LookedAlone(found)).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                    // A PC without a network says so once, not every time.
                    Err(e) if trouble.as_ref() == Some(&e) => {}
                    Err(e) => {
                        e.log();
                        trouble = Some(e);
                    }
                }
                std::thread::sleep(LOOK_EVERY);
            }
        });
    }

    /// A newer version waits in the menu.
    pub fn has_update(&self) -> bool {
        matches!(
            self.updates,
            Updates::Found(_) | Updates::Loading(..) | Updates::Ready(..) | Updates::Opening(_)
        )
    }

    pub fn is_open(&self) -> bool {
        self.place != Place::Closed
    }

    /// The settings are there instead of the home screen.
    pub fn on_settings(&self) -> bool {
        self.place == Place::Settings
    }

    /// The section to open when the app starts.
    pub fn open_at(&self) -> Option<usize> {
        self.open_at
    }

    /// Seconds until the home screen goes dark, if it does.
    pub fn dim_after(&self) -> Option<f64> {
        (self.dim > 0).then(|| f64::from(self.dim) * 60.0)
    }

    pub fn show(&mut self) {
        self.place = Place::Quick;
        self.spot = 0;
        self.asking = None;
        self.error = None;
        // The installer and Windows can change it too.
        self.autostart = autostart::is_on();
    }

    /// Back from a page that the menu has opened, to where it was opened.
    pub fn show_again(&mut self) {
        self.place = self.before;
    }

    /// The user has just picked the phone remote.
    pub fn wants_remote(&mut self) -> bool {
        std::mem::take(&mut self.wants_remote)
    }

    pub fn set_remote(&mut self, text: String) {
        self.remote = text;
    }

    pub fn close(&mut self) {
        if self.is_open() {
            self.before = self.place;
        }
        self.place = Place::Closed;
        self.asking = None;
    }

    pub fn handle(&mut self, ctx: &egui::Context, action: Action) {
        if let Some(task) = self.press(action) {
            self.run(ctx, task);
        }
    }

    /// Move in the menu. What has to happen outside of it comes back.
    fn press(&mut self, action: Action) -> Option<Task> {
        if let Some(sure) = self.asking {
            match action {
                Action::Left => self.asking = Some(false),
                Action::Right => self.asking = Some(true),
                Action::Ok => {
                    self.asking = None;
                    return sure.then_some(Task::ShutDown);
                }
                Action::Back => self.asking = None,
                Action::Home => self.close(),
                _ => {}
            }
            return None;
        }
        match self.place {
            Place::Closed => None,
            Place::Quick => self.press_quick(action),
            Place::Settings => self.press_settings(action),
        }
    }

    fn choose(&mut self, row: Row) -> Option<Task> {
        self.error = None;
        match row {
            Row::Exit => Some(Task::Exit),
            Row::Sleep => Some(Task::Sleep),
            Row::ShutDown => {
                self.asking = Some(false);
                None
            }
            Row::Autostart => Some(Task::Autostart(!self.autostart)),
            Row::OpenAt => self.turn_open_at(true),
            Row::Dim => self.turn_dim(true),
            Row::Upscaling => self.turn_upscaling(true),
            Row::MatchRate => {
                self.match_rate = !self.match_rate;
                Some(Task::Save)
            }
            Row::Passthrough => {
                self.passthrough = !self.passthrough;
                Some(Task::Save)
            }
            Row::Remote => {
                self.wants_remote = true;
                None
            }
            Row::Settings => {
                self.place = Place::Settings;
                self.group = if self.has_update() { UPDATES } else { 0 };
                self.row = None;
                None
            }
            Row::Update => match self.updates {
                Updates::Looking | Updates::Loading(..) | Updates::Opening(_) => None,
                _ => Some(Task::Update),
            },
        }
    }

    /// Left and Right on a row with more than two values.
    fn turn_row(&mut self, row: Row, forward: bool) -> Option<Task> {
        match row {
            Row::OpenAt => self.turn_open_at(forward),
            Row::Dim => self.turn_dim(forward),
            Row::Upscaling => self.turn_upscaling(forward),
            _ => None,
        }
    }

    /// Home, then the sections, then Home again.
    fn turn_open_at(&mut self, forward: bool) -> Option<Task> {
        let count = self.apps.len() + 1;
        let now = self.open_at.map_or(0, |i| i + 1);
        let next = (now + if forward { 1 } else { count - 1 }) % count;
        self.open_at = next.checked_sub(1);
        Some(Task::Save)
    }

    fn turn_dim(&mut self, forward: bool) -> Option<Task> {
        self.dim = turn(&DIM, self.dim, forward);
        Some(Task::Save)
    }

    fn turn_upscaling(&mut self, forward: bool) -> Option<Task> {
        self.upscaling = turn(&Mode::ALL, self.upscaling, forward);
        Some(Task::Save)
    }

    fn run(&mut self, ctx: &egui::Context, task: Task) {
        match task {
            Task::Exit => exit(ctx),
            // Windows answers only after it woke up again.
            Task::Sleep => self.power("The PC could not go to sleep", power::sleep),
            Task::ShutDown => self.power("The PC could not shut down", power::shut_down),
            Task::Autostart(on) => match autostart::set(on) {
                Ok(()) => self.autostart = on,
                Err(e) => self.fail("Windows did not save this", &e),
            },
            Task::Save => {
                upscaling::want(self.upscaling);
                refresh::want(self.match_rate);
                passthrough::want(self.passthrough);
                if let Err(e) = self.save() {
                    self.fail("The setting could not be saved", &e);
                }
            }
            Task::Update => self.update_app(),
        }
    }

    fn power(&self, failed: &'static str, work: fn() -> std::io::Result<()>) {
        let (send, ctx) = self.jobs.sender();
        std::thread::spawn(move || {
            if let Err(e) = work() {
                tv_platform::log!("{failed}: {e}");
                let _ = send.send(Message::Power(failed.into()));
                ctx.request_repaint();
            }
        });
    }

    fn fail(&mut self, text: &str, e: &std::io::Error) {
        tv_platform::log!("{text}: {e}");
        self.error = Some(text.into());
    }

    fn save(&self) -> std::io::Result<()> {
        let name = self.open_at.map_or("Home", |i| self.apps[i]);
        let on_off = |on| if on { "on" } else { "off" };
        let rate = on_off(self.match_rate);
        let sound = on_off(self.passthrough);
        let dim = self.dim;
        let larger = self.upscaling.name();
        let text = format!(
            "open_at = {name}\ndim_minutes = {dim}\nupscaling = {larger}\nmatch_frame_rate = {rate}\naudio_passthrough = {sound}\n"
        );
        tv_platform::fs::write_settings(&settings_path(), &text)
    }

    /// The next step of an update: look, download, or start the installer.
    fn update_app(&mut self) {
        match self.updates.clone() {
            Updates::Found(found) => {
                self.updates = Updates::Loading(found.clone(), 0);
                let (send, ctx) = self.jobs.sender();
                self.jobs.spawn(move || {
                    let file = update::download(&found, |percent| {
                        let _ = send.send(Message::Progress(percent));
                        ctx.request_repaint();
                    });
                    Message::Loaded(found, file)
                });
            }
            Updates::Ready(found, file) => self.install(found, file),
            Updates::Looking | Updates::Loading(..) | Updates::Opening(_) => {}
            Updates::Unknown | Updates::Current | Updates::Failed(_) => {
                self.updates = Updates::Looking;
                self.jobs.spawn(|| Message::Looked(update::check()));
            }
        }
    }

    fn install(&mut self, found: Update, file: PathBuf) {
        self.updates = Updates::Opening(found.clone());
        self.jobs.spawn(move || {
            let opened = update::launch(&found, &file);
            Message::Opened(found, opened)
        });
    }

    /// The version is still there to try again.
    fn update_failed(&mut self, found: Update, e: &Failure) {
        e.log();
        self.updates = Updates::Found(found);
        self.error = Some(e.text.into());
    }

    /// The app looked by itself. This never gets in the way of what the user
    /// started, and says nothing when it did not work.
    fn looked_alone(&mut self, found: Option<Update>) {
        match (found, &self.updates) {
            (_, Updates::Loading(..) | Updates::Opening(_)) => {}
            (Some(new), Updates::Ready(have, _)) if new == *have => {}
            (Some(new), _) => self.updates = Updates::Found(new),
            // The release was taken back, or the network is.
            (None, Updates::Found(_) | Updates::Failed(_)) => self.updates = Updates::Current,
            (None, _) => {}
        }
    }

    /// Take the results of the jobs.
    pub fn update(&mut self, ctx: &egui::Context) {
        if let Some(mode) = upscaling::picked() {
            self.upscaling = mode;
            self.run(ctx, Task::Save);
        }
        for message in self.jobs.drain() {
            match message {
                Message::Looked(Ok(None)) => self.updates = Updates::Current,
                Message::Looked(Ok(Some(found))) => self.updates = Updates::Found(found),
                Message::Looked(Err(e)) => {
                    e.log();
                    self.updates = Updates::Failed(e.text);
                }
                Message::LookedAlone(found) => self.looked_alone(found),
                Message::Progress(now) => {
                    if let Updates::Loading(_, percent) = &mut self.updates {
                        *percent = now;
                    }
                }
                // Whoever left the menu may be watching something.
                Message::Loaded(found, Ok(file)) if self.is_open() => self.install(found, file),
                Message::Loaded(found, Ok(file)) => self.updates = Updates::Ready(found, file),
                Message::Loaded(found, Err(e)) => self.update_failed(found, &e),
                // The installer cannot replace a program that runs.
                Message::Opened(_, Ok(())) => exit(ctx),
                Message::Opened(found, Err(e)) => self.update_failed(found, &e),
                Message::Power(text) => self.error = Some(text),
            }
        }
    }

    fn face(&self, row: Row) -> Face<'_> {
        let plain = |icon, title| Face {
            icon,
            title,
            value: "".into(),
            kind: None,
            on: false,
        };
        let toggle = |icon, title, on| Face {
            value: if on { "On" } else { "Off" }.into(),
            kind: Some(RowKind::Toggle(Some(on))),
            on,
            ..plain(icon, title)
        };
        let choice = |icon, title, value: &'static str| Face {
            value: value.into(),
            kind: Some(RowKind::Choice),
            on: value != "Off",
            ..plain(icon, title)
        };
        match row {
            Row::Exit => plain("close", "Exit"),
            Row::Sleep => plain("moon", "Sleep"),
            Row::ShutDown => plain("power", "Shut down"),
            Row::Autostart => toggle("power", "Start with Windows", self.autostart),
            Row::OpenAt => {
                let name = self.open_at.map_or("Home", |i| self.apps[i]);
                choice("home", "Open at start", name)
            }
            Row::Dim => {
                let value = match self.dim {
                    0 => "Off",
                    5 => "5 min",
                    _ => "15 min",
                };
                choice("moon", "Dim when idle", value)
            }
            Row::Upscaling => {
                let value = match self.upscaling {
                    Mode::Off => "Off",
                    Mode::Fast => "Fast",
                    Mode::Best => "Best",
                };
                choice("spark", "Upscaling", value)
            }
            Row::MatchRate => toggle("sync", "Match frame rate", self.match_rate),
            Row::Passthrough => toggle("speaker", "Audio passthrough", self.passthrough),
            Row::Remote => Face {
                value: self.remote.as_str().into(),
                kind: Some(RowKind::Action),
                on: self.remote.starts_with("On"),
                ..plain("phone", "Phone remote")
            },
            Row::Update => plain("download", "Check for updates"),
            Row::Settings => Face {
                value: if self.has_update() {
                    self.update_text().0.into()
                } else {
                    "".into()
                },
                ..plain("gear", "All settings")
            },
        }
    }

    fn update_text(&self) -> (String, String) {
        let look = "Check for updates".to_string();
        match &self.updates {
            Updates::Unknown => (look, String::new()),
            Updates::Looking => (look, "Looking…".into()),
            Updates::Current => (look, "You have the newest version".into()),
            Updates::Failed(e) => (look, (*e).into()),
            Updates::Found(u) => (format!("Update to {}", u.version), "OK downloads it".into()),
            Updates::Loading(u, percent) => (
                format!("Update to {}", u.version),
                format!("Downloading… {percent}%"),
            ),
            Updates::Opening(u) => (
                format!("Update to {}", u.version),
                "Opening the installer…".into(),
            ),
            Updates::Ready(u, _) => (
                format!("Update to {}", u.version),
                "OK closes the app and opens the installer".into(),
            ),
        }
    }
}

fn exit(ctx: &egui::Context) {
    tv_platform::log!("closed from the menu");
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
}

fn draw_question(c: &Canvas, sure: bool) {
    let c = c.opacity(c.appear("menu-question", 0.18));
    let (x, y) = c.to_design(widgets::modal(&c, 480.0, 190.0).min);
    let title = "Shut down this PC?";
    c.text(
        640.0,
        y + 54.0,
        Align2::CENTER_CENTER,
        title,
        22.0,
        theme::text(),
        Weight::Semibold,
    );
    for (i, label) in ["Cancel", "Shut down"].into_iter().enumerate() {
        let focused = sure == (i == 1);
        let t = c.anim(("menu-answer", i), if focused { 1.0 } else { 0.0 });
        let rect = c.r(x + 36.0 + i as f32 * 212.0, y + 104.0, 196.0, 50.0);
        widgets::button(&c, rect, label, ButtonStyle::Secondary, t);
    }
}

fn settings_path() -> PathBuf {
    dirs::config_dir(dirs::APP).join("app.conf")
}

/// The value of `key` in the settings file.
fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim())
}

fn parse_open_at(text: &str, apps: &[&str]) -> Option<usize> {
    let name = value(text, "open_at")?;
    apps.iter().position(|a| *a == name)
}

/// The choice after `now`, or the one before. Around at the ends.
fn turn<T: PartialEq + Copy>(choices: &[T], now: T, forward: bool) -> T {
    let at = choices.iter().position(|c| *c == now).unwrap_or(0);
    let step = if forward { 1 } else { choices.len() - 1 };
    choices[(at + step) % choices.len()]
}

fn parse_dim(text: &str) -> u32 {
    value(text, "dim_minutes")
        .and_then(|v| v.parse().ok())
        .filter(|d| DIM.contains(d))
        .unwrap_or(5)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;
    use quick::SPOTS;
    use settings::GROUPS;

    fn menu() -> Menu {
        Menu {
            place: Place::Quick,
            before: Place::Quick,
            spot: 0,
            group: 0,
            row: None,
            asking: None,
            autostart: false,
            apps: vec!["YouTube", "Jellyfin"],
            open_at: None,
            dim: 5,
            upscaling: Mode::Off,
            match_rate: false,
            passthrough: false,
            remote: String::new(),
            wants_remote: false,
            updates: Updates::Unknown,
            error: None,
            jobs: Jobs::new(&egui::Context::default()),
        }
    }

    /// The settings page with `row` selected.
    fn on(row: Row) -> Menu {
        let mut m = menu();
        m.place = Place::Settings;
        let has = |g: &settings::Group| g.rows.contains(&row);
        m.group = GROUPS.iter().position(has).unwrap();
        m.row = GROUPS[m.group].rows.iter().position(|r| *r == row);
        m
    }

    /// The tiles with `row` selected.
    fn tile(row: Row) -> Menu {
        let mut m = menu();
        m.spot = SPOTS.iter().position(|r| *r == row).unwrap();
        m
    }

    fn press(menu: &mut Menu, actions: &[Action]) -> Option<Task> {
        actions.iter().fold(None, |_, a| menu.press(*a))
    }

    #[test]
    fn the_first_tile_ends_nothing_and_back_only_closes_the_menu() {
        let mut m = menu();
        m.show();
        assert_eq!(SPOTS[m.spot], Row::Upscaling);
        for action in [Back, Home, Options] {
            let mut m = menu();
            assert_eq!(press(&mut m, &[action]), None);
            assert!(!m.is_open());
        }
    }

    #[test]
    fn shutting_down_needs_a_second_deliberate_step() {
        let mut m = tile(Row::ShutDown);
        assert_eq!(press(&mut m, &[Ok, Ok]), None);
        assert_eq!(press(&mut m, &[Ok, Right, Back]), None);
        assert!(m.is_open());
        assert_eq!(press(&mut m, &[Ok, Right, Ok]), Some(Task::ShutDown));
        assert_eq!(tile(Row::Sleep).press(Ok), Some(Task::Sleep));
        assert_eq!(tile(Row::Exit).press(Ok), Some(Task::Exit));
    }

    #[test]
    fn ok_on_a_tile_takes_the_next_value_and_arrows_only_move() {
        let mut m = tile(Row::Upscaling);
        let mut seen = Vec::new();
        for _ in 0..3 {
            assert_eq!(m.press(Ok), Some(Task::Save));
            seen.push(m.upscaling);
        }
        assert_eq!(seen, [Mode::Fast, Mode::Best, Mode::Off]);
        assert_eq!(press(&mut m, &[Right]), None);
        assert_eq!((SPOTS[m.spot], m.upscaling), (Row::MatchRate, Mode::Off));
        let mut m = tile(Row::Dim);
        assert_eq!(m.press(Ok), Some(Task::Save));
        assert_eq!(m.dim, 15);
    }

    #[test]
    fn back_leads_from_the_settings_to_their_tile_and_home_closes_all() {
        let mut m = tile(Row::Settings);
        press(&mut m, &[Ok]);
        assert!(m.on_settings() && m.is_open());
        assert_eq!((m.group, m.row), (0, None));
        press(&mut m, &[Down, Ok, Down]);
        assert_eq!((m.group, m.row), (1, Some(1)));
        press(&mut m, &[Back]);
        assert_eq!((m.group, m.row), (1, None));
        press(&mut m, &[Back]);
        assert!(m.is_open() && !m.on_settings());
        assert_eq!(SPOTS[m.spot], Row::Settings);
        press(&mut m, &[Ok, Right, Home]);
        assert!(!m.is_open());
    }

    #[test]
    fn the_settings_stop_at_the_ends_and_left_leads_to_the_groups() {
        let mut m = on(Row::MatchRate);
        press(&mut m, &[Down, Down, Down]);
        assert_eq!(m.row, Some(2));
        press(&mut m, &[Up, Up, Up]);
        assert_eq!(m.row, Some(0));
        // Here Left is the value before.
        assert_eq!(m.press(Left), Some(Task::Save));
        assert_eq!((m.row, m.upscaling), (Some(0), Mode::Best));
        press(&mut m, &[Down, Left]);
        assert_eq!((m.group, m.row, m.match_rate), (0, None, false));
        press(&mut m, &[Up]);
        assert_eq!(m.group, 0);
        press(&mut m, &[Down; GROUPS.len() + 1]);
        assert_eq!(m.group, UPDATES);
    }

    #[test]
    fn the_phone_remote_leads_back_to_where_it_was_opened() {
        for (mut m, settings) in [(tile(Row::Remote), false), (on(Row::Remote), true)] {
            assert_eq!(m.press(Ok), None);
            assert!(m.wants_remote());
            m.close();
            // The shell closes everything once more when a section opens.
            m.close();
            m.show_again();
            assert!(m.is_open());
            assert_eq!(m.on_settings(), settings);
        }
    }

    #[test]
    fn a_new_version_shows_on_the_tile_and_leads_to_the_updates() {
        let mut m = tile(Row::Settings);
        assert_eq!(m.face(Row::Settings).value, "");
        m.updates = Updates::Found(Update::sample("9.0.0"));
        assert_eq!(m.face(Row::Settings).value, "Update to 9.0.0");
        assert_eq!(m.press(Ok), None);
        assert_eq!((m.group, m.row), (UPDATES, None));
        assert_eq!(press(&mut m, &[Ok, Ok]), Some(Task::Update));
    }

    #[test]
    fn a_download_is_installed_only_while_the_menu_or_the_settings_are_open() {
        for (place, opens) in [
            (Place::Closed, false),
            (Place::Quick, true),
            (Place::Settings, true),
        ] {
            let mut m = menu();
            m.place = place;
            let new = Update::sample("9.0.0");
            m.updates = Updates::Loading(new.clone(), 100);
            let file = PathBuf::from("no-such-setup.exe");
            m.jobs
                .sender()
                .0
                .send(Message::Loaded(new, Result::Ok(file)))
                .unwrap();
            m.update(&egui::Context::default());
            assert_eq!(matches!(m.updates, Updates::Opening(_)), opens, "{place:?}");
        }
    }

    #[test]
    fn open_at_goes_around_and_is_read_back() {
        let mut m = on(Row::OpenAt);
        let mut seen = Vec::new();
        for action in [Right, Ok, Right, Left] {
            assert_eq!(m.press(action), Some(Task::Save));
            seen.push(m.open_at);
        }
        assert_eq!(seen, [Some(0), Some(1), None, Some(1)]);
        assert_eq!(parse_open_at("open_at = Jellyfin\n", &m.apps), Some(1));
        assert_eq!(parse_open_at("open_at = Home\n", &m.apps), None);
        assert_eq!(parse_open_at("", &m.apps), None);
    }

    #[test]
    fn dimming_goes_around_and_is_read_back() {
        let mut m = on(Row::Dim);
        let mut seen = Vec::new();
        for action in [Right, Ok, Left] {
            assert_eq!(m.press(action), Some(Task::Save));
            seen.push(m.dim_after());
        }
        assert_eq!(seen, [Some(900.0), None, Some(900.0)]);
        // The line is missing in the file of an older version.
        let read = ["", "dim_minutes = 0", "dim_minutes = 15", "dim_minutes = x"];
        assert_eq!(read.map(parse_dim), [5, 0, 15, 5]);
    }

    #[test]
    fn upscaling_goes_from_off_to_best_and_around() {
        let mut m = on(Row::Upscaling);
        let mut seen = Vec::new();
        for action in [Right, Ok, Right, Left] {
            assert_eq!(m.press(action), Some(Task::Save));
            seen.push(m.upscaling);
        }
        assert_eq!(seen, [Mode::Fast, Mode::Best, Mode::Off, Mode::Best]);
    }

    #[test]
    fn matching_the_frame_rate_is_off_until_it_is_turned_on() {
        let mut m = on(Row::MatchRate);
        for on in [true, false] {
            assert_eq!(m.press(Ok), Some(Task::Save));
            assert_eq!(m.match_rate, on);
        }
    }

    #[test]
    fn the_passthrough_is_off_until_it_is_turned_on() {
        let mut m = on(Row::Passthrough);
        for on in [true, false] {
            assert_eq!(m.press(Ok), Some(Task::Save));
            assert_eq!(m.passthrough, on);
        }
    }

    #[test]
    fn looking_alone_never_disturbs_what_the_user_started() {
        let (a, b) = (Update::sample("9.0.0"), Update::sample("9.1.0"));
        let ready = |u: &Update| Updates::Ready(u.clone(), PathBuf::from("setup.exe"));
        let found = |u: &Update| Updates::Found(u.clone());
        let after = |before: Updates, looked| {
            let mut m = menu();
            m.updates = before;
            m.looked_alone(looked);
            m.updates
        };
        let new = |u: &Update| Some(u.clone());
        assert_eq!(after(Updates::Unknown, new(&a)), found(&a));
        assert_eq!(after(found(&a), new(&b)), found(&b));
        assert_eq!(after(found(&a), None), Updates::Current);
        assert_eq!(after(Updates::Failed("no"), None), Updates::Current);
        assert_eq!(after(ready(&a), new(&a)), ready(&a));
        assert_eq!(after(ready(&a), new(&b)), found(&b));
        for busy in [Updates::Loading(a.clone(), 7), Updates::Opening(a.clone())] {
            assert_eq!(after(busy.clone(), new(&b)), busy);
        }
        assert_eq!(after(Updates::Looking, None), Updates::Looking);
    }

    #[test]
    fn a_download_that_fails_can_be_tried_again() {
        let mut m = menu();
        let new = Update::sample("9.0.0");
        m.updates = Updates::Loading(new.clone(), 0);
        let send = m.jobs.sender().0;
        send.send(Message::Progress(42)).unwrap();
        m.update(&egui::Context::default());
        assert_eq!(m.update_text().1, "Downloading… 42%");
        let failure = Failure::sample("The download failed");
        send.send(Message::Loaded(new.clone(), Err(failure)))
            .unwrap();
        m.update(&egui::Context::default());
        assert_eq!(m.updates, Updates::Found(new));
        assert_eq!(m.error.as_deref(), Some("The download failed"));
        m = Menu {
            updates: m.updates,
            ..on(Row::Update)
        };
        assert_eq!(m.press(Ok), Some(Task::Update));
    }

    #[test]
    fn an_update_that_runs_is_not_started_twice() {
        let mut m = on(Row::Update);
        m.updates = Updates::Looking;
        assert_eq!(m.press(Ok), None);
        m.updates = Updates::Failed("no");
        assert_eq!(m.press(Ok), Some(Task::Update));
    }
}
