//! The phone as the remote. The TV shows a code (`view`), the phone reads it
//! and gets a page from the TV (`docs/remote`), and what the page asks for
//! comes in through a small web server (`server`). It works only in the network
//! at home, and nothing listens before somebody turns it on in the menu.

mod http;
mod phones;
mod server;
mod tv;
pub mod view;

use eframe::egui;
use phones::Phones;
use server::{Server, Shared};
use std::net::Ipv4Addr;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tv::Tv;
pub use tv::{Screen, Typing};
use tv_input::{Action, InputEvent};
use tv_platform::firewall::{self, Door};
use tv_platform::network;
use tv_ui::jobs::Jobs;

/// The name of the rule in Windows Firewall.
const RULE: &str = "BeaverTV phone remote";
/// How often the page looks for another address of the PC.
const LOOK_EVERY: Duration = Duration::from_secs(3);

/// What a phone wants from the window.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// Home, while another program covers the app.
    Home,
    /// Put the text into the keyboard on the screen, and press Done.
    Text { text: String, done: bool },
    /// A video of YouTube.
    Video { id: String, start: f64 },
    /// Only draw: a phone came or went.
    Look,
}

enum Message {
    Started(Result<Server, String>),
    /// What Windows Firewall says, after the user was asked or not.
    Allowed(Door),
    /// The PC in the network, now.
    Place(Vec<Ipv4Addr>, Door),
}

/// What it does now.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Work {
    Nothing,
    /// Windows asks the user whether phones may come in.
    Asking,
    Starting,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Button {
    Done,
    TurnOn,
    TurnOff,
    Allow,
    Forget,
}

/// The page on the TV.
struct Page {
    button: usize,
    /// When the PC was last looked up in the network.
    looked: Option<Instant>,
    /// The picture of the last link, see [`view`].
    picture: Option<(String, egui::TextureHandle)>,
}

pub struct Remote {
    /// The app's own.
    window: isize,
    shared: Arc<Shared>,
    asks: Receiver<Ask>,
    server: Option<Server>,
    work: Work,
    door: Door,
    addresses: Vec<Ipv4Addr>,
    /// The addresses are known, even if there are none.
    looked_up: bool,
    page: Option<Page>,
    jobs: Jobs<Message>,
}

impl Remote {
    /// `input` takes the buttons of the phones.
    pub fn new(ctx: &egui::Context, window: isize, input: Sender<InputEvent>) -> Self {
        Self::with(ctx, window, input, Phones::load())
    }

    fn with(ctx: &egui::Context, window: isize, input: Sender<InputEvent>, phones: Phones) -> Self {
        let (tx, asks) = channel();
        Self {
            window,
            shared: Arc::new(Shared {
                phones: Mutex::new(phones),
                tv: Tv::new(),
                input,
                asks: tx,
                ctx: ctx.clone(),
                in_front: Box::new(move || tv_platform::windows::is_front(window)),
                name: network::local_name(),
            }),
            asks,
            server: None,
            work: Work::Nothing,
            door: Door::Unknown,
            addresses: Vec::new(),
            looked_up: false,
            page: None,
            jobs: Jobs::new(ctx),
        }
    }

    /// One that nobody can turn on, for tests.
    #[cfg(test)]
    pub fn nobody(ctx: &egui::Context) -> Self {
        Self::with(ctx, 0, channel().0, Phones::default())
    }

    /// When the app starts: go on if it was on.
    pub fn start(&mut self) {
        if self.shared.phones().on {
            self.listen();
        }
    }

    /// The words beside its row in the menu: with the phones that are here.
    pub fn label(&self) -> String {
        let here = self.guests().len();
        match (&self.work, here) {
            (Work::Failed(_), _) => "Problem".into(),
            _ if !self.shared.phones().on => "Off".into(),
            (_, 0) => "On".into(),
            (_, 1) => "On · 1 phone".into(),
            _ => format!("On · {here} phones"),
        }
    }

    pub fn is_open(&self) -> bool {
        self.page.is_some()
    }

    /// Show the page. Only now does the code count.
    pub fn open(&mut self) {
        self.shared.phones().new_code();
        self.page = Some(Page {
            button: 0,
            looked: None,
            picture: None,
        });
    }

    pub fn close(&mut self) {
        self.shared.phones().no_code();
        self.page = None;
    }

    /// The buttons of the page, the selected one first when it opens.
    fn buttons(&self) -> Vec<Button> {
        let (on, some) = {
            let phones = self.shared.phones();
            (phones.on, !phones.list().is_empty())
        };
        match &self.work {
            Work::Asking | Work::Starting => return vec![],
            Work::Failed(_) => return vec![Button::TurnOn, Button::TurnOff],
            Work::Nothing => {}
        }
        if !on {
            return vec![Button::TurnOn];
        }
        let mut buttons = vec![Button::TurnOff];
        if !self.guests().is_empty() {
            // The first OK on the phone must not turn it off again.
            buttons.insert(0, Button::Done);
        } else if self.door != Door::Open {
            // Windows Firewall may keep the phones out.
            buttons.insert(0, Button::Allow);
        }
        if some {
            buttons.push(Button::Forget);
        }
        buttons
    }

    fn guests(&self) -> Vec<String> {
        self.server.as_ref().map(Server::guests).unwrap_or_default()
    }

    /// React to a button while the page is open.
    pub fn handle(&mut self, action: Action) {
        let buttons = self.buttons();
        let Some(page) = &mut self.page else { return };
        page.button = page.button.min(buttons.len().saturating_sub(1));
        match action {
            Action::Left => page.button = page.button.saturating_sub(1),
            Action::Right if page.button + 1 < buttons.len() => page.button += 1,
            Action::Back | Action::Home => self.close(),
            Action::Ok => match buttons.get(page.button) {
                Some(Button::Done) => self.close(),
                Some(Button::TurnOn) => self.turn_on(),
                Some(Button::TurnOff) => self.turn_off(),
                Some(Button::Allow) => self.allow(),
                Some(Button::Forget) => {
                    self.shared.phones().forget_all();
                    self.shared.tv.wake();
                    page.button = 0;
                }
                None => {}
            },
            _ => {}
        }
    }

    fn turn_on(&mut self) {
        {
            let mut phones = self.shared.phones();
            phones.on = true;
            phones.save();
        }
        self.allow();
    }

    fn turn_off(&mut self) {
        self.server = None;
        self.work = Work::Nothing;
        let mut phones = self.shared.phones();
        phones.on = false;
        phones.save();
    }

    /// Let phones through Windows Firewall, before anything listens: else
    /// Windows asks in its own way, and makes a rule against us when that is
    /// closed.
    fn allow(&mut self) {
        self.work = Work::Asking;
        let window = self.window;
        self.jobs.spawn(move || {
            let mut door = look();
            if door != Door::Open {
                let program = std::env::current_exe();
                match program.and_then(|exe| firewall::open(window, RULE, &exe)) {
                    Ok(yes) => tv_platform::log!("phones through the firewall: {yes}"),
                    Err(e) => tv_platform::log!("the firewall stays as it is: {e}"),
                }
                door = look();
            }
            Message::Allowed(door)
        });
    }

    fn listen(&mut self) {
        self.work = Work::Starting;
        let shared = self.shared.clone();
        let port = shared.phones().port;
        self.jobs.spawn(move || {
            let server = Server::start(shared, port);
            Message::Started(server.map_err(|e| e.to_string()))
        });
    }

    /// Take the results of the jobs.
    pub fn update(&mut self, ctx: &egui::Context) {
        for message in self.jobs.drain() {
            match message {
                Message::Allowed(door) => {
                    self.door = door;
                    self.work = Work::Nothing;
                    if self.server.is_none() && self.shared.phones().on {
                        self.listen();
                    }
                }
                Message::Started(result) => self.started(result),
                Message::Place(addresses, door) => {
                    self.addresses = addresses;
                    self.looked_up = true;
                    self.door = door;
                }
            }
        }
        if let Some(page) = &mut self.page {
            if page.looked.is_none_or(|at| at.elapsed() >= LOOK_EVERY) {
                page.looked = Some(Instant::now());
                self.jobs
                    .spawn(|| Message::Place(network::home_addresses(), look()));
            }
            ctx.request_repaint_after(LOOK_EVERY);
        }
    }

    fn started(&mut self, result: Result<Server, String>) {
        self.work = Work::Nothing;
        let mut phones = self.shared.phones();
        match result {
            // It was turned off in the meantime.
            Ok(_) if !phones.on => {}
            Ok(server) => {
                tv_platform::log!("phones can connect at port {}", server.port());
                if phones.port != Some(server.port()) {
                    phones.port = Some(server.port());
                    phones.save();
                }
                self.server = Some(server);
            }
            Err(e) => {
                tv_platform::log!("the phone remote did not start: {e}");
                let port = phones.port.unwrap_or_default();
                self.work = Work::Failed(match port {
                    0 => "The phone remote could not start".into(),
                    port => format!("Another program uses port {port}"),
                });
            }
        }
    }

    /// What the phones want, since the last call.
    pub fn asks(&self) -> Vec<Ask> {
        self.asks
            .try_iter()
            .filter(|ask| *ask != Ask::Look)
            .collect()
    }

    /// What the phones should know.
    pub fn tell(&self, screen: Screen) {
        if self.server.is_some() {
            self.shared.tv.set_screen(screen);
        }
    }

    pub fn bring_to_front(&self) {
        tv_platform::windows::bring_to_front(self.window);
    }
}

fn look() -> Door {
    std::env::current_exe().map_or(Door::Unknown, |exe| firewall::look(&exe, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_can_only_be_added_while_the_page_is_open() {
        let mut remote = Remote::nobody(&egui::Context::default());
        let pair = |remote: &Remote| {
            let mut phones = remote.shared.phones();
            let code = phones.code().unwrap_or_default().to_string();
            phones.pair(&code, "Phone", "").is_ok()
        };
        assert!(!pair(&remote));
        remote.open();
        assert!(pair(&remote));
        remote.handle(Action::Back);
        assert!(!remote.is_open() && !pair(&remote));
    }

    #[test]
    fn the_buttons_fit_what_it_does() {
        let mut remote = Remote::nobody(&egui::Context::default());
        remote.open();
        assert_eq!(remote.buttons(), [Button::TurnOn]);
        assert_eq!(remote.label(), "Off");
        remote.shared.phones().on = true;
        assert_eq!(remote.buttons(), [Button::Allow, Button::TurnOff]);
        remote.door = Door::Open;
        assert_eq!(remote.buttons(), [Button::TurnOff]);
        remote.work = Work::Asking;
        assert_eq!(remote.buttons(), []);
        remote.work = Work::Failed("Another program uses port 8765".into());
        assert_eq!(remote.buttons(), [Button::TurnOn, Button::TurnOff]);
        assert_eq!(remote.label(), "Problem");
    }
}
