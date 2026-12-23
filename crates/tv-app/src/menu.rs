//! The home screen's menu: closing the app, the power of the PC, and the
//! settings that belong to no section. It slides in from the right when the
//! remote's menu button is pressed.

use crate::passthrough;
use crate::refresh;
use crate::update::{self, Update};
use eframe::egui::{self, Align2};
use std::path::PathBuf;
use std::time::Duration;
use tv_input::Action;
use tv_platform::{autostart, dirs, power};
use tv_ui::canvas::Canvas;
use tv_ui::jobs::Jobs;
use tv_ui::theme::{self, Weight};
use tv_ui::widgets::{self, ButtonStyle, ListRow, RowKind};

const WIDTH: f32 = 440.0;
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
    MatchRate,
    Passthrough,
    Update,
}

/// Exit is last of the ones about power: an accidental OK must not end the app.
const ROWS: [Row; 9] = [
    Row::Sleep,
    Row::ShutDown,
    Row::Exit,
    Row::Autostart,
    Row::OpenAt,
    Row::Dim,
    Row::MatchRate,
    Row::Passthrough,
    Row::Update,
];
/// The row that is selected when the menu opens. A second press on it does no
/// harm.
const FIRST: usize = 3;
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
    Loading(Update),
    /// The installer is on this PC.
    Ready(Update, PathBuf),
    Failed(String),
}

enum Message {
    Looked(Result<Option<Update>, String>),
    /// The same, but nobody asked for it.
    LookedAlone(Result<Option<Update>, String>),
    Loaded(Update, Result<PathBuf, String>),
    /// Something with the PC's power did not work.
    Power(String),
}

pub struct Menu {
    open: bool,
    index: usize,
    /// The question before shutting down, and whether "Shut down" is
    /// selected in it.
    asking: Option<bool>,
    autostart: bool,
    /// The names of the sections.
    apps: Vec<&'static str>,
    /// The section that opens at the start, `None` for the home screen.
    open_at: Option<usize>,
    dim: u32,
    /// The screen changes its rate for a video.
    match_rate: bool,
    /// Dolby and DTS go to the amplifier as they are.
    passthrough: bool,
    updates: Updates,
    error: Option<String>,
    jobs: Jobs<Message>,
}

impl Menu {
    pub fn new(ctx: &egui::Context, apps: Vec<&'static str>) -> Self {
        let text = std::fs::read_to_string(settings_path()).unwrap_or_default();
        let match_rate = value(&text, "match_frame_rate") == Some("on");
        refresh::want(match_rate);
        let passthrough = value(&text, "audio_passthrough") == Some("on");
        passthrough::want(passthrough);
        Self {
            open: false,
            index: 0,
            asking: None,
            autostart: false,
            open_at: parse_open_at(&text, &apps),
            dim: parse_dim(&text),
            match_rate,
            passthrough,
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
            // The start has enough to do.
            std::thread::sleep(Duration::from_secs(5));
            while send.send(Message::LookedAlone(update::check())).is_ok() {
                ctx.request_repaint();
                std::thread::sleep(LOOK_EVERY);
            }
        });
    }

    /// A newer version waits in the menu.
    pub fn has_update(&self) -> bool {
        matches!(
            self.updates,
            Updates::Found(_) | Updates::Loading(_) | Updates::Ready(..)
        )
    }

    pub fn is_open(&self) -> bool {
        self.open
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
        self.open = true;
        self.index = FIRST;
        self.asking = None;
        self.error = None;
        // The installer and Windows can change it too.
        self.autostart = autostart::is_on();
    }

    pub fn close(&mut self) {
        self.open = false;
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
        let row = ROWS[self.index];
        match action {
            Action::Up => self.index = self.index.saturating_sub(1),
            Action::Down => self.index = (self.index + 1).min(ROWS.len() - 1),
            Action::Back | Action::Home | Action::Options => self.close(),
            Action::Left if row == Row::OpenAt => return self.turn_open_at(false),
            Action::Right if row == Row::OpenAt => return self.turn_open_at(true),
            Action::Left if row == Row::Dim => return self.turn_dim(false),
            Action::Right if row == Row::Dim => return self.turn_dim(true),
            Action::Ok => return self.choose(row),
            _ => {}
        }
        None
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
            Row::MatchRate => {
                self.match_rate = !self.match_rate;
                Some(Task::Save)
            }
            Row::Passthrough => {
                self.passthrough = !self.passthrough;
                Some(Task::Save)
            }
            Row::Update => match self.updates {
                Updates::Looking | Updates::Loading(_) => None,
                _ => Some(Task::Update),
            },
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
        let now = DIM.iter().position(|d| *d == self.dim).unwrap_or(0);
        self.dim = DIM[(now + if forward { 1 } else { DIM.len() - 1 }) % DIM.len()];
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
                refresh::want(self.match_rate);
                passthrough::want(self.passthrough);
                if let Err(e) = self.save() {
                    self.fail("The setting could not be saved", &e);
                }
            }
            Task::Update => self.update_app(ctx),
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
        std::fs::create_dir_all(dirs::config_dir(dirs::APP))?;
        let name = self.open_at.map_or("Home", |i| self.apps[i]);
        let on_off = |on| if on { "on" } else { "off" };
        let rate = on_off(self.match_rate);
        let sound = on_off(self.passthrough);
        let dim = self.dim;
        let text = format!(
            "open_at = {name}\ndim_minutes = {dim}\nmatch_frame_rate = {rate}\naudio_passthrough = {sound}\n"
        );
        std::fs::write(settings_path(), text)
    }

    /// The next step of an update: look, download, or start the installer.
    fn update_app(&mut self, ctx: &egui::Context) {
        match self.updates.clone() {
            Updates::Found(found) => {
                self.updates = Updates::Loading(found.clone());
                self.jobs.spawn(move || {
                    let file = update::download(&found);
                    Message::Loaded(found, file)
                });
            }
            Updates::Ready(_, file) => self.install(ctx, &file),
            Updates::Looking | Updates::Loading(_) => {}
            Updates::Unknown | Updates::Current | Updates::Failed(_) => {
                self.updates = Updates::Looking;
                self.jobs.spawn(|| Message::Looked(update::check()));
            }
        }
    }

    /// The installer cannot replace a program that runs.
    fn install(&mut self, ctx: &egui::Context, file: &std::path::Path) {
        match update::launch(file) {
            Ok(()) => exit(ctx),
            Err(e) => self.error = Some(e),
        }
    }

    /// The app looked by itself. This never gets in the way of what the user
    /// started, and says nothing when it did not work.
    fn looked_alone(&mut self, result: Result<Option<Update>, String>) {
        match (result, &self.updates) {
            (Err(_), _) | (_, Updates::Loading(_)) => {}
            (Ok(Some(new)), Updates::Ready(have, _)) if new == *have => {}
            (Ok(Some(new)), _) => self.updates = Updates::Found(new),
            // The release was taken back.
            (Ok(None), Updates::Found(_)) => self.updates = Updates::Current,
            (Ok(None), _) => {}
        }
    }

    /// Take the results of the jobs.
    pub fn update(&mut self, ctx: &egui::Context) {
        for message in self.jobs.drain() {
            match message {
                Message::Looked(Ok(None)) => self.updates = Updates::Current,
                Message::Looked(Ok(Some(found))) => self.updates = Updates::Found(found),
                Message::Loaded(found, Ok(file)) => {
                    self.updates = Updates::Ready(found, file.clone());
                    // Whoever left the menu may be watching something.
                    if self.open {
                        self.install(ctx, &file);
                    }
                }
                Message::Looked(Err(e)) => self.updates = Updates::Failed(e),
                Message::LookedAlone(result) => self.looked_alone(result),
                Message::Loaded(found, Err(e)) => {
                    // It is still there to try again.
                    self.updates = Updates::Found(found);
                    self.error = Some(e);
                }
                Message::Power(text) => self.error = Some(text),
            }
        }
    }

    pub fn draw(&self, c: &Canvas) {
        let target = if self.open { 1.0 } else { 0.0 };
        let (k, _) = c.spring("menu", target, 0.36, 1.0);
        let k = k.clamp(0.0, 1.0);
        if k < 0.01 {
            return;
        }
        c.opacity(k).scrim();
        let x = 1280.0 - 24.0 - WIDTH;
        let panel = c.translated((WIDTH + 48.0) * (1.0 - k), 0.0);
        panel.sheet(panel.r(x, 24.0, WIDTH, 672.0), 30.0);
        self.draw_rows(&panel, x + 24.0);
        if let Some(sure) = self.asking {
            draw_question(c, sure);
        }
    }

    fn draw_rows(&self, c: &Canvas, x: f32) {
        widgets::title(c, x + 4.0, 46.0, "Menu", 27.0);
        widgets::section(c, x + 4.0, 108.0, "Power");
        widgets::section(c, x + 4.0, 286.0, "Settings");
        for (i, row) in ROWS.iter().enumerate() {
            let y = 126.0 + i as f32 * 50.0 + if i < 3 { 0.0 } else { 26.0 };
            let focused = self.open && self.asking.is_none() && i == self.index;
            let t = c.anim(("menu-row", i), if focused { 1.0 } else { 0.0 });
            self.draw_row(c, c.r(x, y, WIDTH - 48.0, 45.0), *row, t);
        }
        let (text, color) = match &self.error {
            Some(error) => (error.clone(), theme::rgb(theme::DANGER)),
            None => (format!("BeaverTV {VERSION}"), theme::text2()),
        };
        let line = |y, text: &str, size, color| {
            let text = c.fit(text, WIDTH - 56.0, size, Weight::Medium);
            c.text(
                x + 4.0,
                y,
                Align2::LEFT_CENTER,
                &text,
                size,
                color,
                Weight::Medium,
            );
        };
        line(620.0, &text, 15.0, color);
        line(
            642.0,
            r"Log: %LOCALAPPDATA%\BeaverTV\logs",
            13.0,
            theme::text3(),
        );
        line(668.0, "Back closes the menu", 13.0, theme::text3());
    }

    fn draw_row(&self, c: &Canvas, rect: egui::Rect, row: Row, t: f32) {
        let update = self.update_text();
        let (title, subtitle, value, kind, icon) = match row {
            Row::Exit => ("Exit BeaverTV", "", "", None, "close"),
            Row::Sleep => ("Sleep", "", "", None, "moon"),
            Row::ShutDown => ("Shut down", "", "", None, "power"),
            Row::Autostart => {
                let on = RowKind::Toggle(Some(self.autostart));
                ("Start with Windows", "", "", Some(on), "tv")
            }
            Row::OpenAt => {
                let name = self.open_at.map_or("Home", |i| self.apps[i]);
                ("Open at start", "", name, Some(RowKind::Choice), "home")
            }
            Row::Dim => {
                let value = match self.dim {
                    0 => "Off",
                    5 => "5 min",
                    _ => "15 min",
                };
                ("Dim when idle", "", value, Some(RowKind::Choice), "moon")
            }
            Row::MatchRate => {
                let on = RowKind::Toggle(Some(self.match_rate));
                ("Match frame rate", "", "", Some(on), "sync")
            }
            Row::Passthrough => {
                let on = RowKind::Toggle(Some(self.passthrough));
                ("Audio passthrough", "", "", Some(on), "speaker")
            }
            Row::Update => (update.0.as_str(), update.1.as_str(), "", None, "download"),
        };
        let notice = row == Row::Update && self.has_update();
        let row = ListRow {
            title,
            subtitle,
            value,
            kind,
            icon: Some(icon),
            disabled: false,
        };
        widgets::list_row(c, rect, &row, t);
        if notice {
            let (right, middle) = c.to_design(rect.right_center());
            widgets::notice_dot(c, right - 26.0, middle);
        }
    }

    fn update_text(&self) -> (String, String) {
        let look = "Check for updates".to_string();
        match &self.updates {
            Updates::Unknown => (look, String::new()),
            Updates::Looking => (look, "Looking…".into()),
            Updates::Current => (look, "You have the newest version".into()),
            Updates::Failed(e) => (look, e.clone()),
            Updates::Found(u) => (format!("Update to {}", u.version), "OK downloads it".into()),
            Updates::Loading(u) => (
                format!("Update to {}", u.version),
                "Downloading… Then the installer opens".into(),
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

    fn menu() -> Menu {
        Menu {
            open: true,
            index: 0,
            asking: None,
            autostart: false,
            apps: vec!["YouTube", "Jellyfin"],
            open_at: None,
            dim: 5,
            match_rate: false,
            passthrough: false,
            updates: Updates::Unknown,
            error: None,
            jobs: Jobs::new(&egui::Context::default()),
        }
    }

    fn press(menu: &mut Menu, actions: &[Action]) -> Option<Task> {
        actions.iter().fold(None, |_, a| menu.press(*a))
    }

    #[test]
    fn moves_one_row_per_step_and_stops_at_the_ends() {
        let mut m = menu();
        press(&mut m, &[Up]);
        assert_eq!(m.index, 0);
        press(&mut m, &[Down, Down]);
        assert_eq!(m.index, 2);
        press(&mut m, &[Down; 9]);
        assert_eq!(ROWS[m.index], Row::Update);
    }

    #[test]
    fn an_accidental_ok_ends_nothing_and_back_only_closes_the_menu() {
        let mut m = menu();
        m.show();
        assert_eq!(ROWS[m.index], Row::Autostart);
        assert_eq!(press(&mut m, &[Up, Ok]), Some(Task::Exit));
        for action in [Back, Home, Options] {
            let mut m = menu();
            assert_eq!(press(&mut m, &[action]), None);
            assert!(!m.is_open());
        }
    }

    #[test]
    fn shutting_down_needs_a_second_deliberate_step() {
        let mut m = menu();
        assert_eq!(press(&mut m, &[Down, Ok, Ok]), None);
        assert_eq!(press(&mut m, &[Ok, Right, Back]), None);
        assert!(m.is_open());
        assert_eq!(press(&mut m, &[Ok, Right, Ok]), Some(Task::ShutDown));
    }

    #[test]
    fn open_at_goes_around_and_is_read_back() {
        let mut m = menu();
        m.index = 4;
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
        let mut m = menu();
        m.index = 5;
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
    fn matching_the_frame_rate_is_off_until_it_is_turned_on() {
        let mut m = menu();
        m.index = 6;
        for on in [true, false] {
            assert_eq!(m.press(Ok), Some(Task::Save));
            assert_eq!(m.match_rate, on);
        }
    }

    #[test]
    fn the_passthrough_is_off_until_it_is_turned_on() {
        let mut m = menu();
        m.index = 7;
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
        let after = |before: Updates, result| {
            let mut m = menu();
            m.updates = before;
            m.looked_alone(result);
            m.updates
        };
        assert_eq!(
            after(Updates::Unknown, Result::Ok(Some(a.clone()))),
            found(&a)
        );
        assert_eq!(after(found(&a), Result::Ok(Some(b.clone()))), found(&b));
        assert_eq!(after(found(&a), Err("offline".into())), found(&a));
        assert_eq!(after(found(&a), Result::Ok(None)), Updates::Current);
        assert_eq!(after(ready(&a), Result::Ok(Some(a.clone()))), ready(&a));
        assert_eq!(after(ready(&a), Result::Ok(Some(b.clone()))), found(&b));
        let loading = Updates::Loading(a.clone());
        assert_eq!(after(loading.clone(), Result::Ok(Some(b))), loading);
        assert_eq!(after(Updates::Looking, Result::Ok(None)), Updates::Looking);
        assert_eq!(
            after(Updates::Unknown, Err("offline".into())),
            Updates::Unknown
        );
    }

    #[test]
    fn an_update_that_runs_is_not_started_twice() {
        let mut m = menu();
        m.index = 8;
        m.updates = Updates::Looking;
        assert_eq!(m.press(Ok), None);
        m.updates = Updates::Failed("no".into());
        assert_eq!(m.press(Ok), Some(Task::Update));
    }
}
