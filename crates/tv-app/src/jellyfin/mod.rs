//! The Jellyfin part: sign in to a server, browse it, watch something.
//!
//! - `catfyn_core::fin` decides what the buttons do and which screen shows.
//! - [`server`] talks to the server, on background threads.
//! - [`watch`] plays, with the shared [`Playback`].
//! - [`view`] draws.
//!
//! This file connects them: it carries out what the screens ask for
//! ([`FinEffect`]) and hands the answers back ([`Msg`]).

mod http;
#[cfg(test)]
mod redirect_test;
mod relay;
mod reports;
mod server;
mod settings;
mod stall;
mod view;
mod watch;

use crate::lists;
use crate::playback::{self, Exit, Playback};
use crate::section::{Flow, Section};
use catfyn_core::fin::{Fin, FinEffect, HomeData, Row, Screen, Tab};
use catfyn_core::jellyfin::{self as jf, About, Account, Accounts, Flag, Item, Server};
use catfyn_core::scan::Scan;
use eframe::egui;
use reports::Unsent;
use server::Reply;
use settings::Settings;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tv_input::{Action, osk::Osk};
use tv_ui::canvas::Canvas;
use tv_ui::images::Images;
use tv_ui::jobs::Jobs;
use tv_ui::{theme, widgets};

const OSD: &str = include_str!("../../../../assets/catfyn-osd.lua");
/// How long to look for servers on the network.
const DISCOVERY: Duration = Duration::from_millis(2500);
/// Pictures loading at the same time.
const DOWNLOADS: usize = 6;
/// A message stays this long, and longer the more there is to read.
const TOAST: Duration = Duration::from_millis(1500);
const TOAST_LETTER: Duration = Duration::from_millis(50);
/// How long to wait for the next letter before looking for what is typed.
const TYPING: Duration = Duration::from_millis(400);
/// A Quick Connect code that ends sooner than this is not replaced by itself.
const CODE_AT_LEAST: Duration = Duration::from_secs(60);
/// How long to wait before asking again for what did not load.
const TRY_AGAIN: Duration = Duration::from_secs(20);

/// Answers from background threads.
enum Msg {
    Servers(Vec<Server>),
    /// The answer to a password, and which attempt it is for.
    Password(u64, Reply<Account>),
    /// A Quick Connect code was approved.
    Approved(Account),
    Quick(QuickMsg),
    /// What [`Jellyfin::load`] asked for: the account it belongs to (the user
    /// may have switched since), what it is, and the number of the request.
    Loaded(Account, String, u64, Box<Msg>),
    Home(Reply<HomeData>),
    /// What Home showed before the app was closed, if that is known.
    LastHome(Account, Option<HomeData>),
    Library(String, Reply<Vec<Item>>),
    Seasons(String, Reply<Vec<Item>>),
    Episodes(String, Reply<Vec<Item>>),
    Item(Reply<Box<(Item, About)>>),
    /// Titles like the item with this id.
    Similar(String, Reply<Vec<Item>>),
    Collection(String, Reply<Vec<Item>>),
    Search(String, Reply<Vec<Row>>),
    /// The answer to a switch, and the account it was for.
    Marked(Account, String, Flag, Reply<()>),
    Picture(String, server::Picture),
    /// The server knows where the last video stopped.
    Watched,
    /// A track or a quality was picked in the player.
    Picked(watch::Track),
}

enum QuickMsg {
    /// The code to show, or why there is none (any more).
    Code(Result<String, String>),
    /// The server has Quick Connect turned off.
    Off,
}

pub struct Jellyfin {
    fin: Fin,
    accounts: Accounts,
    settings: Settings,
    config: PathBuf,
    cache: PathBuf,
    jobs: Jobs<Msg>,
    playback: Playback,
    images: Images,
    /// Address to file; `None` when the server has no such picture.
    pictures: HashMap<String, Option<String>>,
    /// Pictures that did not come because the server did not answer.
    late: Vec<String>,
    /// Pictures the last frame wanted.
    wanted: RefCell<Vec<String>>,
    loading: HashSet<String>,
    /// The last request for each thing. The answer to an older one is out of
    /// date.
    requests: HashMap<String, u64>,
    /// What was typed last in the search, and when to look for it.
    typed: Option<(String, Instant)>,
    unsent: Unsent,
    /// Set to true to end the running wait for a Quick Connect approval.
    quick_stop: Arc<AtomicBool>,
    toast: Option<(String, Instant)>,
    /// The attempts to sign in with a password.
    logins: u64,
    /// When to ask again for what the server did not answer.
    again: Option<Instant>,
    /// The section came on screen, and Home was not asked for since.
    opened: bool,
}

impl Jellyfin {
    /// `accent` colours the player's controls.
    pub fn new(ctx: &egui::Context, accent: theme::Rgb) -> Self {
        catfyn_core::env::set_version(env!("CARGO_PKG_VERSION"));
        let config = catfyn_core::env::config_dir();
        let accounts = jf::load_accounts(&config);
        let (fin, effects) = Fin::open(&accounts);
        let mut section = Self {
            fin,
            accounts,
            settings: settings::load(&config),
            unsent: Unsent::load(&config),
            config,
            cache: catfyn_core::env::cache_dir(),
            jobs: Jobs::new(ctx),
            playback: Playback::new(ctx, player_config(accent)),
            images: Images::new(),
            pictures: HashMap::new(),
            late: Vec::new(),
            wanted: RefCell::new(Vec::new()),
            loading: HashSet::new(),
            requests: HashMap::new(),
            typed: None,
            quick_stop: Arc::default(),
            toast: None,
            logins: 0,
            again: None,
            opened: false,
        };
        section.carry_out(effects);
        section.show_last_home();
        section
    }

    /// Something to look at until the server has answered.
    fn show_last_home(&self) {
        if let Some(account) = self.accounts.active().cloned() {
            let cache = self.cache.clone();
            self.jobs.spawn(move || {
                let home = server::last_home(&account, &cache);
                Msg::LastHome(account, home)
            });
        }
    }

    fn say(&mut self, text: impl Into<String>) {
        let text = text.into();
        let time = TOAST + TOAST_LETTER * text.chars().count() as u32;
        self.toast = Some((text, Instant::now() + time));
    }

    fn save_accounts(&mut self) {
        if let Err(e) = jf::save_accounts(&self.config, &mut self.accounts) {
            self.say(format!("Could not save the accounts ({e})"));
        }
    }

    /// Another program had the file with the accounts open when the app
    /// started.
    fn read_accounts(&mut self) {
        if !self.accounts.unread {
            return;
        }
        // They are here even when the file cannot be written yet.
        let _ = jf::save_accounts(&self.config, &mut self.accounts);
        if self.accounts.unread || self.accounts.active().is_none() {
            return;
        }
        self.stop_quick_connect();
        let (fin, effects) = Fin::open(&self.accounts);
        self.fin = fin;
        self.carry_out(effects);
    }

    fn save_settings(&mut self) {
        if let Err(e) = settings::save(&self.config, &self.settings) {
            self.say(format!("Could not save the settings ({e})"));
        }
    }

    /// Do what the screens ask for. True when they want to leave the section.
    fn carry_out(&mut self, effects: Vec<FinEffect>) -> bool {
        let mut leave = false;
        for effect in effects {
            leave |= effect == FinEffect::Close;
            self.effect(effect);
        }
        leave
    }

    fn effect(&mut self, effect: FinEffect) {
        let device = self.accounts.device_id.clone();
        match effect {
            FinEffect::Discover => {
                self.jobs.spawn(|| Msg::Servers(jf::discover(DISCOVERY)));
            }
            FinEffect::Login {
                server,
                user,
                password,
            } => {
                self.logins += 1;
                let attempt = self.logins;
                self.jobs.spawn(move || {
                    Msg::Password(attempt, server::login(&device, &server, &user, &password))
                });
            }
            FinEffect::QuickConnect(server) => self.quick_connect(device, server),
            FinEffect::QuickConnectStop => self.stop_quick_connect(),
            FinEffect::LoadHome => {
                let cache = self.cache.clone();
                self.load("home".into(), move |a| {
                    Msg::Home(server::home(&device, a, &cache))
                });
            }
            FinEffect::LoadLibrary(id) => {
                let libraries = self.fin.header_libraries();
                if let Some(lib) = libraries.into_iter().find(|l| l.id == id) {
                    self.load(format!("library {id}"), move |a| {
                        Msg::Library(id, server::library(&device, a, &lib))
                    });
                }
            }
            FinEffect::LoadSeasons(series) => self.load(format!("seasons {series}"), move |a| {
                let list = server::seasons(&device, a, &series);
                Msg::Seasons(series, list)
            }),
            FinEffect::LoadEpisodes { series, season } => {
                self.load(format!("episodes {season}"), move |a| {
                    let list = server::episodes(&device, a, &series, &season);
                    Msg::Episodes(season, list)
                });
            }
            FinEffect::LoadItem(id) => {
                self.load(format!("item {id}"), move |a| {
                    Msg::Item(server::item(&device, a, &id).map(Box::new))
                });
            }
            FinEffect::LoadSimilar { id, of } => {
                self.load(format!("similar {id}"), move |a| {
                    let list = server::similar(&device, a, &of);
                    Msg::Similar(id, list)
                });
            }
            FinEffect::LoadCollection(id) => {
                self.load(format!("collection {id}"), move |a| {
                    let list = server::collection(&device, a, &id);
                    Msg::Collection(id, list)
                });
            }
            FinEffect::Search { text, typing: true } => {
                self.typed = Some((text, Instant::now() + TYPING));
            }
            FinEffect::Search { text, .. } => {
                self.typed = None;
                self.load("search".into(), move |a| {
                    let found = server::search(&device, a, &text);
                    Msg::Search(text, found)
                });
            }
            FinEffect::Mark { id, flag, on } => {
                if let Some(a) = self.accounts.active().cloned() {
                    let unsent = self.unsent.clone();
                    self.jobs.spawn(move || {
                        let result = server::mark(&device, &a, &id, flag, on);
                        if flag == Flag::Watched && result.is_ok() {
                            // This is newer than what waits for the server.
                            unsent.forget(&a, &id);
                        }
                        Msg::Marked(a, id, flag, result)
                    });
                }
            }
            FinEffect::Play { item, from_start } => self.play(*item, from_start),
            FinEffect::SwitchAccount(i) => {
                if i < self.accounts.list.len() {
                    self.accounts.active = i;
                    self.save_accounts();
                }
            }
            FinEffect::SetIncognito(i, on) => {
                if let Some(a) = self.accounts.list.get_mut(i) {
                    a.incognito = on;
                    if on {
                        lists::forget(&self.cache);
                    }
                    self.say(if on {
                        "Incognito: nothing is marked as watched"
                    } else {
                        "Watch progress is saved again"
                    });
                    self.save_accounts();
                }
            }
            FinEffect::SignOut(i) => {
                // On the server as well, in the background.
                if let Some(a) = self.accounts.list.get(i).cloned() {
                    let unsent = self.unsent.clone();
                    std::thread::spawn(move || {
                        unsent.send(&device, &a);
                        unsent.forget_all(&a);
                        if let Err(e) = server::sign_out(&device, &a) {
                            tv_platform::log!("the server did not sign out: {}", e.text);
                        }
                    });
                }
                self.accounts.remove(i);
                lists::forget(&self.cache);
                self.save_accounts();
            }
            FinEffect::ToggleAutoplay => {
                self.settings.autoplay = !self.settings.autoplay;
                self.save_settings();
            }
            FinEffect::CountdownStep(step) => {
                self.settings.countdown =
                    settings::cycle_countdown(self.settings.countdown, step.into());
                self.save_settings();
            }
            FinEffect::SkipStep(step) => {
                self.settings.cycle_skip(step.into());
                self.save_settings();
            }
            FinEffect::Toast(text) => self.say(text),
            // Leaving is up to the caller.
            FinEffect::Close => {}
        }
    }

    /// Show a code, wait for its approval, sign in.
    fn quick_connect(&mut self, device: String, server: Server) {
        self.stop_quick_connect();
        let stop = self.quick_stop.clone();
        let (messages, ctx) = self.jobs.sender();
        std::thread::spawn(move || {
            let send = |msg| {
                if !stop.load(Ordering::Relaxed) {
                    let _ = messages.send(msg);
                    ctx.request_repaint();
                }
            };
            loop {
                let quick = match server::quick_start(&device, &server) {
                    Ok(Some(quick)) => quick,
                    Ok(None) => return send(Msg::Quick(QuickMsg::Off)),
                    Err(e) => return send(Msg::Quick(QuickMsg::Code(Err(e.text)))),
                };
                send(Msg::Quick(QuickMsg::Code(Ok(quick.code.clone()))));
                let shown = Instant::now();
                match server::quick_finish(&device, &server, &quick, &stop) {
                    Some(Ok(account)) => return send(Msg::Approved(account)),
                    // The next code comes by itself, unless something is wrong
                    // with all of them.
                    Some(Err(e))
                        if e.text == server::CODE_EXPIRED && shown.elapsed() > CODE_AT_LEAST => {}
                    Some(Err(e)) => return send(Msg::Quick(QuickMsg::Code(Err(e.text)))),
                    None => return,
                }
            }
        });
    }

    fn stop_quick_connect(&mut self) {
        self.quick_stop.store(true, Ordering::Relaxed);
        self.quick_stop = Arc::default();
    }

    /// Ask the active account's server for `what`.
    fn load(&mut self, what: String, work: impl FnOnce(&Account) -> Msg + Send + 'static) {
        if let Some(account) = self.accounts.active().cloned() {
            let number = self.requests.entry(what.clone()).or_default();
            *number += 1;
            let number = *number;
            self.jobs.spawn(move || {
                let msg = work(&account);
                Msg::Loaded(account, what, number, Box::new(msg))
            });
        }
    }

    /// The account is still the one in use.
    fn in_use(&self, account: &Account) -> bool {
        self.accounts
            .active()
            .is_some_and(|a| a.server == account.server && a.user_id == account.user_id)
    }

    fn play(&mut self, item: Item, from_start: bool) {
        let Some(account) = self.accounts.active().cloned() else {
            return;
        };
        let (messages, ctx) = self.jobs.sender();
        let picks = messages.clone();
        let mut watch = watch::Watch {
            device: self.accounts.device_id.clone(),
            account,
            item,
            from_start,
            place: None,
            kept_at: None,
            crashes: 0,
            speed: 1.0,
            settings: self.settings.clone(),
            converting: watch::Converting::default(),
            picked: Box::new(move |track| {
                let _ = picks.send(Msg::Picked(track));
            }),
            cache: self.cache.clone(),
            unsent: self.unsent.clone(),
            broke: None,
        };
        self.toast = None;
        self.playback.run(move |player| {
            let (messages, ctx) = (messages.clone(), ctx.clone());
            watch.run(player, move || {
                let _ = messages.send(Msg::Watched);
                ctx.request_repaint();
            })
        });
    }

    /// The answer for the screens. When the server was not there, it is asked
    /// again later. A refusal can mean that the sign-in is no good, which Home
    /// finds out.
    fn checked<T>(&mut self, reply: Reply<T>) -> Result<T, String> {
        reply.map_err(|e| {
            match e.status {
                Some(401) => self.effect(FinEffect::LoadHome),
                None | Some(500..) => self.again = Some(Instant::now() + TRY_AGAIN),
                _ => {}
            }
            e.text
        })
    }

    fn sign_in(&mut self, account: Account) {
        self.stop_quick_connect();
        self.accounts.add(account);
        self.save_accounts();
        let effects = self.fin.on_login(Ok(()));
        self.carry_out(effects);
    }

    /// The server of the account in use, to sign in there again.
    fn server(&self) -> Option<Server> {
        self.accounts.active().map(|a| Server {
            id: String::new(),
            name: if a.server_name.is_empty() {
                a.server.clone()
            } else {
                a.server_name.clone()
            },
            address: a.server.clone(),
        })
    }

    fn message(&mut self, msg: Msg) {
        match msg {
            Msg::Servers(list) => self.fin.on_discovered(list),
            Msg::Password(attempt, result) => {
                // Unless the user stopped waiting for it.
                let waits = matches!(self.fin.screen(), Some(Screen::SignIn { busy: true, .. }));
                if waits && attempt == self.logins {
                    match result {
                        Ok(account) => self.sign_in(account),
                        Err(e) => {
                            self.fin.on_login(Err(e.text));
                        }
                    }
                }
            }
            Msg::Approved(account) => self.sign_in(account),
            Msg::Quick(QuickMsg::Code(result)) => self.fin.on_quick_code(result),
            Msg::Quick(QuickMsg::Off) => self.fin.on_quick_off(),
            Msg::Loaded(account, what, number, msg) => {
                if self.in_use(&account) && self.requests.get(&what) == Some(&number) {
                    self.message(*msg);
                }
            }
            Msg::Home(Err(e)) if e.status == Some(401) => {
                if let (Some(server), Some(a)) = (self.server(), self.accounts.active()) {
                    self.fin.on_expired(server, a.user_name.clone());
                }
            }
            Msg::Home(result) => {
                let result = self.checked(result);
                match &result {
                    Ok(_) => self.catch_up(),
                    // Else nothing would tell that the lists are old.
                    Err(e) if self.fin.is_old() && std::mem::take(&mut self.opened) => {
                        self.say(e.clone());
                    }
                    Err(_) => {}
                }
                self.fin.on_home(result);
            }
            Msg::LastHome(account, home) => {
                if let Some(home) = home.filter(|_| self.in_use(&account)) {
                    self.fin.on_last_home(home);
                }
            }
            Msg::Library(id, result) => {
                let result = self.checked(result);
                self.fin.on_library(&id, result);
            }
            Msg::Seasons(id, result) => {
                let result = self.checked(result);
                let effects = self.fin.on_seasons(&id, result);
                self.carry_out(effects);
            }
            Msg::Episodes(season, result) => {
                let result = self.checked(result);
                self.fin.on_episodes(&season, result);
            }
            Msg::Item(result) => {
                // The page shows what the card knew when there is no answer.
                if let Ok(answer) = self.checked(result) {
                    self.fin.on_item(&answer.0, &answer.1);
                }
            }
            Msg::Collection(id, result) => {
                let result = self.checked(result);
                self.fin.on_collection(&id, result);
            }
            Msg::Search(text, result) => {
                let result = self.checked(result);
                self.fin.on_search(&text, result);
            }
            Msg::Similar(id, result) => {
                if let Ok(list) = self.checked(result) {
                    self.fin.on_similar(&id, &list);
                }
            }
            Msg::Marked(account, id, flag, result) => {
                if self.in_use(&account) {
                    let result = result.map_err(|e| e.text);
                    let effects = self.fin.on_marked(&id, flag, result);
                    self.carry_out(effects);
                }
            }
            Msg::Picture(url, picture) => {
                self.loading.remove(&url);
                let path = match picture {
                    server::Picture::Here(path) => Some(path),
                    server::Picture::Missing => None,
                    server::Picture::Later => {
                        self.late.push(url.clone());
                        self.again.get_or_insert(Instant::now() + TRY_AGAIN);
                        None
                    }
                };
                self.pictures.insert(url, path);
            }
            Msg::Picked(track) => {
                track.keep(&mut self.settings);
                self.save_settings();
            }
            Msg::Watched => {
                let effects = self.fin.after_watching();
                self.carry_out(effects);
            }
        }
    }

    /// The server is there: tell it what it missed.
    fn catch_up(&mut self) {
        let Some(account) = self.accounts.active().cloned() else {
            return;
        };
        if self.playback.active() || !self.unsent.any(&account) {
            return;
        }
        let (unsent, device) = (self.unsent.clone(), self.accounts.device_id.clone());
        let (messages, ctx) = self.jobs.sender();
        std::thread::spawn(move || {
            if unsent.send(&device, &account) {
                let _ = messages.send(Msg::Watched);
                ctx.request_repaint();
            }
        });
    }

    /// The server may be back by now. What is on screen stays until it is.
    fn ask_again(&mut self) {
        self.again = None;
        for url in std::mem::take(&mut self.late) {
            self.pictures.remove(&url);
        }
        let mut effects = self.fin.retry();
        let account = self.accounts.active();
        if effects.is_empty() && account.is_some_and(|a| self.unsent.any(a)) {
            effects.push(FinEffect::LoadHome);
        }
        self.carry_out(effects);
    }

    /// Download what the last frame wanted, a few at a time.
    fn fetch_pictures(&mut self) {
        for url in self.wanted.take() {
            if self.loading.len() >= DOWNLOADS {
                break;
            }
            if self.pictures.contains_key(&url) || !self.loading.insert(url.clone()) {
                continue;
            }
            let cache = self.cache.clone();
            self.jobs.spawn(move || {
                let picture = server::fetch_image(&cache, &url);
                Msg::Picture(url, picture)
            });
        }
    }

    /// Something on screen turns while it waits.
    fn waiting(&self) -> bool {
        let library = self.fin.library().map(|page| &page.items);
        let searching =
            self.fin.tab == Tab::Search && matches!(self.fin.search.results, Scan::Busy);
        searching
            || matches!(self.fin.home, Scan::Busy)
            || matches!(library, Some(Scan::Busy))
            || matches!(
                self.fin.screen(),
                Some(Screen::Details(page)) if matches!(page.titles, Scan::Busy)
            )
            || matches!(
                self.fin.screen(),
                Some(
                    Screen::Connect {
                        servers: Scan::Busy,
                        ..
                    } | Screen::QuickConnect { .. }
                        | Screen::SignIn { busy: true, .. }
                        | Screen::Series {
                            seasons: Scan::Busy,
                            ..
                        }
                        | Screen::Series {
                            episodes: Scan::Busy,
                            ..
                        }
                )
            )
    }
}

impl Section for Jellyfin {
    fn open(&mut self, _ctx: &egui::Context) {
        self.read_accounts();
        self.opened = true;
        // The server may have news, or was not awake when the app started.
        match (self.fin.screen(), &self.fin.home) {
            (Some(Screen::Connect { .. }), _) => {
                self.carry_out(vec![FinEffect::Discover]);
            }
            (_, Scan::Done(_)) => {
                let effects = self.fin.after_watching();
                self.carry_out(effects);
            }
            (_, Scan::Failed(_)) => {
                self.fin.home = Scan::Busy;
                self.carry_out(vec![FinEffect::LoadHome]);
            }
            _ => {}
        }
    }

    fn handle(&mut self, _ctx: &egui::Context, action: Action) -> Flow {
        if self.playback.active() {
            self.playback.key(action);
            return Flow::Stay;
        }
        // Back on the first screen takes it off the stack. It has to be there
        // when the section opens again.
        let first = match self.fin.stack.as_slice() {
            [only] => Some(only.clone()),
            _ => None,
        };
        let effects = self.fin.handle(action, &self.accounts);
        if !self.carry_out(effects) {
            return Flow::Stay;
        }
        self.fin.stack.extend(first);
        Flow::Leave
    }

    fn update(&mut self, ctx: &egui::Context) -> Flow {
        for msg in self.jobs.drain() {
            self.message(msg);
        }
        if let Some(at) = self.again {
            let left = at.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.ask_again();
            } else {
                ctx.request_repaint_after(left);
            }
        }
        if let Some((text, at)) = self.typed.take() {
            let left = at.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.effect(FinEffect::Search {
                    text,
                    typing: false,
                });
            } else {
                self.typed = Some((text, at));
                ctx.request_repaint_after(left);
            }
        }
        let Some(exit) = self.playback.finished() else {
            return Flow::Stay;
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        match exit {
            Exit::Back | Exit::Again => Flow::Stay,
            Exit::Home => Flow::Leave,
            Exit::Failed(why) => {
                self.say(why);
                // It may have been the sign-in.
                self.effect(FinEffect::LoadHome);
                Flow::Stay
            }
        }
    }

    fn draw(&mut self, c: &Canvas, now: f64) {
        let pictures = view::FinPics {
            images: &self.images,
            cache: &self.pictures,
            wanted: &self.wanted,
        };
        view::draw(c, &self.fin, &self.accounts, &self.settings, &pictures, now);
        self.fetch_pictures();
        if self.playback.active() {
            widgets::toast(c, "Opening the video… Back to cancel", 1.0);
        } else if let Some((text, until)) = &self.toast {
            let left = until
                .saturating_duration_since(Instant::now())
                .as_secs_f32();
            if left > 0.0 {
                widgets::toast(c, text, (left / 0.3).min(1.0));
            } else {
                self.toast = None;
            }
        }
        if self.waiting() || self.toast.is_some() || !self.loading.is_empty() {
            c.ctx.request_repaint();
        }
    }

    fn text_mode(&self) -> bool {
        self.fin.text_mode() && !self.playback.active()
    }

    fn keyboard(&mut self) -> Option<&mut Osk> {
        if !Section::text_mode(self) {
            return None;
        }
        self.fin.keyboard()
    }

    fn playing(&self) -> bool {
        self.playback.active()
    }
}

/// How the player loads a video. It would send the sign-in along to wherever
/// a server points, so it does not follow.
const NETWORK: &str = "reconnect=1,reconnect_streamed=1,reconnect_on_network_error=1,\
                       reconnect_delay_max=5,max_redirects=0";

fn player_config((r, g, b): theme::Rgb) -> tv_player::Config {
    let mut args = vec![
        "--ytdl=no".to_string(),
        format!("--stream-lavf-o={NETWORK}"),
        format!("--script-opts=catfyn_osd-accent={r:02x}{g:02x}{b:02x}"),
    ];
    match playback::script("catfyn-osd.lua", OSD) {
        Ok(path) => args.push(format!("--script={}", path.display())),
        // The plain buttons of tv-player still work.
        Err(e) => tv_platform::log!("no player controls: {e}"),
    }
    tv_player::Config {
        extra_args: args,
        ..tv_player::Config::default()
    }
}
