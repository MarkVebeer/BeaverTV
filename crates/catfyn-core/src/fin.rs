//! Catfyn's screens and navigation, as a pure state machine.
//!
//! The app owns one [`Fin`]. Input goes to
//! [`Fin::handle`], which returns [`FinEffect`]s the GUI performs (network
//! jobs, playback) and feeds back with the `on_*` methods. Drawing lives in
//! the app's `ui` module; the Jellyfin API in [`crate::jellyfin`].
//!
//! Screens (a stack; Back pops; Browse is always the lowest one):
//!
//! ```text
//! Connect   servers found on the network · "Enter address"
//! Address   on-screen keyboard for a server address
//! QuickConnect  a code to approve on another device · "Use a password"
//! SignIn    user name, then password (on-screen keyboard)
//! Browse    the tab bar (Home, each library, the account button) above the
//!           open tab's page. Home: Continue watching · Next up · Libraries ·
//!           Latest in <library>… A library: a poster grid. Up from the first
//!           row and Back go to the bar; Back there closes Catfyn
//! Series    seasons row + episode list
//! Details   Resume / Play from start / Go to series
//! Settings  accounts (OK = options: use, incognito, sign out), Add
//!           account, next-episode autoplay and countdown
//! ```

use crate::input::Action;
#[cfg(test)]
use crate::jellyfin::Account;
use crate::jellyfin::{Accounts, Backend, Item, Kind, Server};
use crate::osk::{Osk, OskEvent};
use crate::plex::PlexServer;
use crate::scan::Scan;
use std::collections::HashMap;

/// The accounts and what the home account can continue watching (the
/// rows a launcher can show next to its apps).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Media {
    pub accounts: Accounts,
    /// Rows for a launcher (Continue watching, Movies, TV shows), from the
    /// home account; empty until Catfyn is signed in.
    pub home: Vec<Row>,
}

impl Media {
    /// Item at (row, column) of the Home rows.
    pub fn item(&self, row: usize, col: usize) -> Option<&Item> {
        self.home.get(row).and_then(|r| r.items.get(col))
    }
}

/// Poster grid columns in a library.
pub const GRID_COLS: usize = 6;

/// Whether "Add a server" offers Plex (the `plex` feature). It is the only
/// way in: with no Plex account the rest of the Plex code is never reached.
pub const PLEX: bool = cfg!(feature = "plex");

#[derive(Debug, Clone, PartialEq)]
pub enum FinEffect {
    Discover,
    /// Look for Plex servers on this network.
    DiscoverPlex,
    Login {
        server: Server,
        user: String,
        password: String,
    },
    /// Get a Quick Connect code from this server and wait for its approval.
    /// Answered with [`Fin::on_quick_code`] or [`Fin::on_quick_off`], then
    /// [`Fin::on_login`]. Replaces a code asked for earlier.
    QuickConnect(Server),
    /// Stop waiting for the approval (left the screen).
    QuickConnectStop,
    /// Load the Browse rows of the active account.
    LoadHome,
    LoadLibrary(String),
    LoadSeasons(String),
    LoadEpisodes {
        series: String,
        season: String,
    },
    /// Load one item again, for the page that shows it.
    LoadItem(String),
    Play {
        item: Box<Item>,
        from_start: bool,
    },
    /// Plex: get a code for plex.tv/link (the shell then waits for it to be
    /// entered and answers with [`Fin::on_plex_linked`]).
    PlexPin,
    /// Stop waiting for the code (left the screen).
    PlexStop,
    /// Plex: use this server of the linked plex.tv account.
    PlexUse {
        server: PlexServer,
        user_id: String,
        user_name: String,
        cloud_token: String,
    },
    /// Plex: a server typed in by address, used without a sign-in.
    PlexAddress(String),
    SwitchAccount(usize),
    SetIncognito(usize, bool),
    SignOut(usize),
    /// Settings: "Play next episode automatically" flipped.
    ToggleAutoplay,
    /// Settings: the next-episode countdown one step shorter (-1) / longer.
    CountdownStep(i8),
    /// Settings: the way intros are skipped, the one before (-1) / the next.
    SkipStep(i8),
    /// Leave Catfyn.
    Close,
    Toast(String),
}

/// A row on the Browse screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub title: String,
    pub items: Vec<Item>,
    /// Library tiles (wide, text) instead of posters.
    pub libraries: bool,
}

/// Everything the Browse screen shows, loaded in one go.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HomeData {
    pub resume: Vec<Item>,
    pub next_up: Vec<Item>,
    pub libraries: Vec<Item>,
    /// Latest items per library (same order as `libraries`).
    pub latest: Vec<(String, Vec<Item>)>,
}

fn same_series(a: &Item, b: &Item) -> bool {
    !a.series_id.is_empty() && a.series_id == b.series_id
}

/// Continue watching lists each series once (its most recently played
/// episode, which the server lists first); half-watched movies all stay
/// ("same series, multiple half-played episodes all show up").
pub fn one_per_series(items: &[Item]) -> Vec<Item> {
    let mut v: Vec<Item> = Vec::new();
    for i in items {
        if !v.iter().any(|x| same_series(x, i)) {
            v.push(i.clone());
        }
    }
    v
}

impl HomeData {
    pub fn rows(&self) -> Vec<Row> {
        let mut v = Vec::new();
        if !self.resume.is_empty() {
            v.push(Row {
                title: "Continue watching".into(),
                items: one_per_series(&self.resume),
                libraries: false,
            });
        }
        if !self.next_up.is_empty() {
            v.push(Row {
                title: "Next up".into(),
                items: self.next_up.clone(),
                libraries: false,
            });
        }
        if !self.libraries.is_empty() {
            v.push(Row {
                title: "Libraries".into(),
                items: self.libraries.clone(),
                libraries: true,
            });
        }
        for (lib, items) in &self.latest {
            if !items.is_empty() {
                v.push(Row {
                    title: format!("Latest in {lib}"),
                    items: items.clone(),
                    libraries: false,
                });
            }
        }
        v
    }

    /// What to continue, newest first, no duplicates.
    pub fn continue_items(&self) -> Vec<Item> {
        let mut v = one_per_series(&self.resume);
        for i in &self.next_up {
            if !v.iter().any(|x| x.id == i.id || same_series(x, i)) {
                v.push(i.clone());
            }
        }
        v.truncate(12);
        v
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInStep {
    User,
    Password,
}

#[derive(Debug, Clone)]
pub enum Screen {
    /// Add a server: the Jellyfin | Plex switch (index 0), then Jellyfin's
    /// servers found on the network and "Enter address", or Plex's "Sign in
    /// with Plex" and "Enter address".
    Connect {
        backend: Backend,
        servers: Scan<Server>,
        index: usize,
    },
    Address {
        backend: Backend,
        osk: Box<Osk>,
    },
    /// The code to enter at plex.tv/link (`Busy` while Plex makes one).
    PlexLink {
        code: Scan<String>,
    },
    /// The linked plex.tv account's servers, to pick one.
    PlexServers {
        list: Vec<PlexServer>,
        user_id: String,
        user_name: String,
        cloud_token: String,
        index: usize,
        busy: bool,
    },
    /// Sign in without typing: the code to approve on a device that is
    /// signed in (`Busy` while the server makes one). `index` is the button
    /// of [`quick_actions`] with focus.
    QuickConnect {
        server: Server,
        code: Scan<String>,
        index: usize,
    },
    SignIn {
        server: Server,
        step: SignInStep,
        user: String,
        osk: Box<Osk>,
        busy: bool,
    },
    Browse,
    Series {
        series: Item,
        seasons: Scan<Item>,
        season: usize,
        episodes: Scan<Item>,
        /// false = seasons row, true = episode list.
        in_episodes: bool,
        index: usize,
    },
    Details {
        item: Item,
        index: usize,
    },
    /// Catfyn's settings: the
    /// accounts, "Add account", then playback (the [`SETTINGS_AUTOPLAY`]
    /// to [`SETTINGS_SKIP`] rows after the accounts).
    Settings {
        index: usize,
        /// Options of account `i` open: (i, focused option).
        menu: Option<(usize, usize)>,
    },
}

/// What can have focus in the bar at the top. The page on screen is always
/// [`Tab::Home`] or a [`Tab::Library`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Tab {
    Home,
    /// A library, by id.
    Library(String),
    /// Jellyfin | Plex, when both have an account.
    Switch,
    Account,
}

/// A library's page. It stays while other tabs are open.
#[derive(Debug, Clone)]
pub struct LibraryPage {
    pub items: Scan<Item>,
    pub index: usize,
}

pub const QUICK_NEW: &str = "New code";
pub const QUICK_PASSWORD: &str = "Use a password";

/// Buttons under the Quick Connect code.
pub fn quick_actions(code: &Scan<String>) -> &'static [&'static str] {
    match code {
        Scan::Failed(_) => &[QUICK_NEW, QUICK_PASSWORD],
        _ => &[QUICK_PASSWORD],
    }
}

/// Details buttons for an item.
pub fn detail_actions(item: &Item) -> Vec<&'static str> {
    let mut v = Vec::new();
    if item.playable() {
        if item.position > 5.0 {
            v.push("Resume");
            v.push("Play from start");
        } else {
            v.push("Play");
        }
    }
    if item.kind() == Kind::Episode && !item.series_id.is_empty() {
        v.push("Go to series");
    }
    if item.kind() == Kind::Series {
        v.push("Episodes");
    }
    v
}

pub const ACCOUNT_OPTIONS: [&str; 3] = ["Use this account", "Incognito", "Sign out"];

/// Settings rows after the accounts: Add account, then playback.
pub const SETTINGS_ADD: usize = 0;
pub const SETTINGS_AUTOPLAY: usize = 1;
pub const SETTINGS_COUNTDOWN: usize = 2;
pub const SETTINGS_SKIP: usize = 3;
/// Rows after the accounts.
pub const SETTINGS_EXTRA: usize = 4;

#[derive(Debug, Clone)]
pub struct Fin {
    pub stack: Vec<Screen>,
    pub home: Scan<HomeData>,
    /// The open tab.
    pub tab: Tab,
    /// The libraries opened so far, by id.
    pub pages: HashMap<String, LibraryPage>,
    /// Home's focus: row, and the column in each row.
    pub row: usize,
    pub cols: Vec<usize>,
    /// The bar at the top has focus. Always so while the page has nothing to
    /// select: it loads, failed or is empty.
    pub header: bool,
    /// What has focus in the bar.
    pub header_tab: Tab,
    /// Nothing was pressed since Home was opened, so its rows take the focus
    /// when they arrive.
    landing: bool,
    /// Last error to show (sign-in, loading).
    pub error: Option<String>,
}

impl Fin {
    /// Open Catfyn: Browse when an account exists, else Connect (and look
    /// for servers right away).
    pub fn open(accounts: &Accounts) -> (Self, Vec<FinEffect>) {
        let mut f = Fin {
            stack: Vec::new(),
            home: Scan::Idle,
            tab: Tab::Home,
            pages: HashMap::new(),
            row: 0,
            cols: Vec::new(),
            header: true,
            header_tab: Tab::Home,
            landing: true,
            error: None,
        };
        let eff = if accounts.active().is_some() {
            f.stack.push(Screen::Browse);
            f.home = Scan::Busy;
            vec![FinEffect::LoadHome]
        } else {
            f.stack.push(connect_screen());
            vec![FinEffect::Discover]
        };
        (f, eff)
    }

    pub fn screen(&self) -> Option<&Screen> {
        self.stack.last()
    }

    /// Forget what was loaded and wait for Home (another account).
    fn restart(&mut self) {
        self.home = Scan::Busy;
        self.tab = Tab::Home;
        self.pages.clear();
        self.row = 0;
        self.cols.clear();
        self.header = true;
        self.header_tab = Tab::Home;
        self.landing = true;
    }

    /// An on-screen keyboard has focus (typed characters go to it).
    pub fn text_mode(&self) -> bool {
        matches!(
            self.screen(),
            Some(Screen::Address { .. } | Screen::SignIn { .. })
        )
    }

    pub fn rows(&self) -> Vec<Row> {
        match &self.home {
            Scan::Done(v) => v.first().map(HomeData::rows).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn col(&self, row: usize) -> usize {
        self.cols.get(row).copied().unwrap_or(0)
    }

    fn set_col(&mut self, row: usize, c: usize) {
        if self.cols.len() <= row {
            self.cols.resize(row + 1, 0);
        }
        self.cols[row] = c;
    }

    /// The open library's page. `None` on Home.
    pub fn library(&self) -> Option<&LibraryPage> {
        match &self.tab {
            Tab::Library(id) => self.pages.get(id),
            _ => None,
        }
    }

    /// What the bar holds, from left to right.
    pub fn tabs(&self, accounts: &Accounts) -> Vec<Tab> {
        let libraries = self.header_libraries();
        std::iter::once(Tab::Home)
            .chain(libraries.into_iter().map(|l| Tab::Library(l.id)))
            .chain(header_switch(accounts).then_some(Tab::Switch))
            .chain(std::iter::once(Tab::Account))
            .collect()
    }

    /// The open tab has something to select below the bar.
    fn has_content(&self) -> bool {
        match self.tab {
            Tab::Library(_) => self.library().is_some_and(|p| !p.items.items().is_empty()),
            _ => !self.rows().is_empty(),
        }
    }

    /// Focus on the open tab in the bar.
    fn focus_header(&mut self) {
        self.header = true;
        self.header_tab = self.tab.clone();
    }

    /// The focus leaves a page with nothing to select.
    fn settle(&mut self) {
        if !self.header && !self.has_content() {
            self.focus_header();
        }
    }

    /// Show a tab. Pages that are there keep their place; a library loads
    /// again behind what it shows, because watching changes it.
    fn open_tab(&mut self, tab: Tab) -> Vec<FinEffect> {
        let same = self.tab == tab;
        self.tab = tab;
        self.header_tab = self.tab.clone();
        self.header = !self.has_content();
        if same && !self.header {
            return vec![];
        }
        match &self.tab {
            Tab::Library(id) => {
                let page = self.pages.entry(id.clone()).or_insert(LibraryPage {
                    items: Scan::Idle,
                    index: 0,
                });
                match page.items {
                    Scan::Busy => return vec![],
                    Scan::Done(_) => {}
                    _ => page.items = Scan::Busy,
                }
                vec![FinEffect::LoadLibrary(id.clone())]
            }
            _ if matches!(self.home, Scan::Failed(_) | Scan::Idle) => {
                self.home = Scan::Busy;
                vec![FinEffect::LoadHome]
            }
            _ => vec![],
        }
    }

    /// The card with focus on Home.
    pub fn focused_item(&self) -> Option<Item> {
        if self.header || self.tab != Tab::Home {
            return None;
        }
        let rows = self.rows();
        rows.get(self.row)
            .and_then(|r| r.items.get(self.col(self.row)))
            .cloned()
    }

    fn back(&mut self) -> Vec<FinEffect> {
        self.error = None;
        self.stack.pop();
        if self.stack.is_empty() {
            return vec![FinEffect::Close];
        }
        vec![]
    }

    /// Open an item from anywhere: libraries, series, details.
    fn open_item(&mut self, item: Item) -> Vec<FinEffect> {
        match item.kind() {
            Kind::Library => self.open_tab(Tab::Library(item.id)),
            Kind::Series => self.open_series(item),
            Kind::Season => {
                // A season tile: its series' episodes.
                let series = Item {
                    id: item.series_id.clone(),
                    name: item.series_name.clone(),
                    kind_raw: "Series".into(),
                    ..Item::default()
                };
                self.open_series(series)
            }
            _ => {
                self.stack.push(Screen::Details { item, index: 0 });
                vec![]
            }
        }
    }

    pub fn open_series(&mut self, series: Item) -> Vec<FinEffect> {
        let id = series.id.clone();
        self.stack.push(Screen::Series {
            series,
            seasons: Scan::Busy,
            season: 0,
            episodes: Scan::Idle,
            in_episodes: false,
            index: 0,
        });
        vec![FinEffect::LoadSeasons(id)]
    }

    pub fn handle(&mut self, action: Action, accounts: &Accounts) -> Vec<FinEffect> {
        self.landing = false;
        let Some(screen) = self.stack.last_mut() else {
            return vec![FinEffect::Close];
        };
        match screen {
            Screen::Connect {
                backend,
                servers,
                index,
            } => {
                let n = 1 + connect_rows(*backend, servers);
                // Without Plex there is no switch to focus.
                let first = usize::from(!PLEX);
                // Each side looks for its own servers when it is chosen.
                let toggle = |backend: &mut Backend| {
                    *backend = match backend {
                        Backend::Jellyfin => Backend::Plex,
                        Backend::Plex => Backend::Jellyfin,
                    };
                    vec![match backend {
                        Backend::Jellyfin => FinEffect::Discover,
                        Backend::Plex => FinEffect::DiscoverPlex,
                    }]
                };
                match action {
                    Action::Up => *index = index.saturating_sub(1).max(first),
                    Action::Down => *index = (*index + 1).min(n - 1),
                    Action::Left | Action::Right | Action::Ok | Action::OkLong if *index == 0 => {
                        *servers = Scan::Busy;
                        return toggle(backend);
                    }
                    Action::Ok | Action::OkLong => {
                        let i = *index - 1;
                        match backend {
                            Backend::Jellyfin => {
                                if let Some(s) = servers.items().get(i).cloned() {
                                    self.error = None;
                                    self.stack.push(quick_connect(&s));
                                    return vec![FinEffect::QuickConnect(s)];
                                } else {
                                    self.stack.push(address_screen(Backend::Jellyfin));
                                }
                            }
                            Backend::Plex if i == 0 => {
                                self.error = None;
                                self.stack.push(Screen::PlexLink { code: Scan::Busy });
                                return vec![FinEffect::PlexPin];
                            }
                            // A server found on this network.
                            Backend::Plex if i <= servers.items().len() => {
                                self.error = None;
                                let s = &servers.items()[i - 1];
                                return vec![FinEffect::PlexAddress(s.address.clone())];
                            }
                            Backend::Plex => self.stack.push(address_screen(Backend::Plex)),
                        }
                    }
                    Action::Options => {
                        *servers = Scan::Busy;
                        return vec![match backend {
                            Backend::Jellyfin => FinEffect::Discover,
                            Backend::Plex => FinEffect::DiscoverPlex,
                        }];
                    }
                    Action::Back => return self.back(),
                    _ => {}
                }
                vec![]
            }
            Screen::Address { backend, osk } => match osk.handle(action) {
                OskEvent::Submitted => {
                    let text = osk.text().to_string();
                    if *backend == Backend::Plex {
                        return match crate::plex::normalize_address(&text) {
                            Some(address) => {
                                self.error = None;
                                vec![FinEffect::PlexAddress(address)]
                            }
                            None => {
                                self.error = Some("That doesn't look like a server address".into());
                                vec![]
                            }
                        };
                    }
                    match crate::jellyfin::normalize_address(&text) {
                        Some(address) => {
                            self.error = None;
                            self.stack.pop();
                            let server = Server {
                                id: String::new(),
                                name: text.trim().to_string(),
                                address,
                            };
                            self.stack.push(quick_connect(&server));
                            vec![FinEffect::QuickConnect(server)]
                        }
                        None => {
                            self.error = Some("That doesn't look like a server address".into());
                            vec![]
                        }
                    }
                }
                OskEvent::Unhandled if action == Action::Back => self.back(),
                _ => vec![],
            },
            Screen::PlexLink { code } => match action {
                Action::Back => {
                    let mut v = vec![FinEffect::PlexStop];
                    v.extend(self.back());
                    v
                }
                // Expired or failed: OK asks for a new code.
                Action::Ok | Action::OkLong if matches!(code, Scan::Failed(_)) => {
                    *code = Scan::Busy;
                    self.error = None;
                    vec![FinEffect::PlexStop, FinEffect::PlexPin]
                }
                _ => vec![],
            },
            Screen::PlexServers {
                list,
                user_id,
                user_name,
                cloud_token,
                index,
                busy,
            } => {
                if *busy {
                    return if action == Action::Back {
                        self.back()
                    } else {
                        vec![]
                    };
                }
                match action {
                    Action::Back => return self.back(),
                    Action::Up => *index = index.saturating_sub(1),
                    Action::Down => *index = (*index + 1).min(list.len().saturating_sub(1)),
                    Action::Ok | Action::OkLong if *index < list.len() => {
                        *busy = true;
                        self.error = None;
                        return vec![FinEffect::PlexUse {
                            server: list[*index].clone(),
                            user_id: user_id.clone(),
                            user_name: user_name.clone(),
                            cloud_token: cloud_token.clone(),
                        }];
                    }
                    _ => {}
                }
                vec![]
            }
            Screen::QuickConnect {
                server,
                code,
                index,
            } => {
                let actions = quick_actions(code);
                match action {
                    Action::Back => {
                        let mut v = vec![FinEffect::QuickConnectStop];
                        v.extend(self.back());
                        return v;
                    }
                    Action::Left => *index = index.saturating_sub(1),
                    Action::Right => *index = (*index + 1).min(actions.len() - 1),
                    Action::Ok | Action::OkLong if actions[*index] == QUICK_NEW => {
                        *code = Scan::Busy;
                        *index = 0;
                        return vec![FinEffect::QuickConnect(server.clone())];
                    }
                    // The code stays valid underneath: Back returns to it.
                    Action::Ok | Action::OkLong => {
                        let screen = sign_in(server.clone());
                        self.stack.push(screen);
                    }
                    _ => {}
                }
                vec![]
            }
            Screen::SignIn {
                server,
                step,
                user,
                osk,
                busy,
            } => {
                if *busy {
                    return vec![];
                }
                match osk.handle(action) {
                    OskEvent::Submitted => match step {
                        SignInStep::User => {
                            let name = osk.text().trim().to_string();
                            if name.is_empty() {
                                return vec![];
                            }
                            *user = name;
                            *step = SignInStep::Password;
                            **osk = Osk::new(true, "Sign in");
                            vec![]
                        }
                        SignInStep::Password => {
                            *busy = true;
                            self.error = None;
                            vec![FinEffect::Login {
                                server: server.clone(),
                                user: user.clone(),
                                password: osk.text().to_string(),
                            }]
                        }
                    },
                    OskEvent::Unhandled if action == Action::Back => {
                        if *step == SignInStep::Password {
                            *step = SignInStep::User;
                            let mut o = Osk::new(false, "Next");
                            o.set_text(user);
                            **osk = o;
                            vec![]
                        } else {
                            self.back()
                        }
                    }
                    _ => vec![],
                }
            }
            Screen::Browse => self.handle_browse(action, accounts),
            Screen::Series {
                series,
                seasons,
                season,
                episodes,
                in_episodes,
                index,
            } => {
                let ns = seasons.items().len();
                let ne = episodes.items().len();
                match action {
                    Action::Back => return self.back(),
                    Action::Left if !*in_episodes && *season > 0 => {
                        *season -= 1;
                        return load_season(series, seasons, *season, episodes, index);
                    }
                    Action::Right if !*in_episodes && *season + 1 < ns => {
                        *season += 1;
                        return load_season(series, seasons, *season, episodes, index);
                    }
                    Action::Ok | Action::OkLong if !*in_episodes => {
                        return load_season(series, seasons, *season, episodes, index);
                    }
                    Action::Down if !*in_episodes && ne > 0 => *in_episodes = true,
                    Action::Down if *in_episodes => *index = (*index + 1).min(ne.saturating_sub(1)),
                    Action::Up if *in_episodes && *index == 0 => *in_episodes = false,
                    Action::Up if *in_episodes => *index -= 1,
                    Action::Ok if *in_episodes && *index < ne => {
                        let it = episodes.items()[*index].clone();
                        return vec![FinEffect::Play {
                            item: Box::new(it),
                            from_start: false,
                        }];
                    }
                    Action::OkLong | Action::Options if *in_episodes && *index < ne => {
                        let it = episodes.items()[*index].clone();
                        self.stack.push(Screen::Details { item: it, index: 0 });
                    }
                    _ => {}
                }
                vec![]
            }
            Screen::Details { item, index } => {
                let acts = detail_actions(item);
                match action {
                    // The menu button also closes what it opened.
                    Action::Back | Action::Options => return self.back(),
                    Action::Left | Action::Up => *index = index.saturating_sub(1),
                    Action::Right | Action::Down => {
                        *index = (*index + 1).min(acts.len().saturating_sub(1))
                    }
                    Action::Ok | Action::OkLong => {
                        let item = item.clone();
                        return match acts.get(*index).copied() {
                            Some("Resume") | Some("Play") => vec![FinEffect::Play {
                                item: Box::new(item),
                                from_start: false,
                            }],
                            Some("Play from start") => vec![FinEffect::Play {
                                item: Box::new(item),
                                from_start: true,
                            }],
                            Some("Go to series") => {
                                let series = Item {
                                    server: item.server.clone(),
                                    backend: item.backend,
                                    id: item.series_id.clone(),
                                    name: item.series_name.clone(),
                                    kind_raw: "Series".into(),
                                    thumb: item.series_thumb.clone(),
                                    art: item.art.clone(),
                                    ..Item::default()
                                };
                                self.open_series(series)
                            }
                            Some("Episodes") => self.open_series(item),
                            _ => vec![],
                        };
                    }
                    _ => {}
                }
                vec![]
            }
            Screen::Settings { index, menu } => {
                let accs = accounts.list.len();
                let n = accs + SETTINGS_EXTRA;
                if let Some((i, opt)) = menu {
                    match action {
                        Action::Back => *menu = None,
                        Action::Up => *opt = opt.saturating_sub(1),
                        Action::Down => *opt = (*opt + 1).min(ACCOUNT_OPTIONS.len() - 1),
                        Action::Ok | Action::OkLong => {
                            let (i, opt) = (*i, *opt);
                            *menu = None;
                            return match opt {
                                0 => {
                                    self.stack.pop();
                                    self.restart();
                                    vec![FinEffect::SwitchAccount(i), FinEffect::LoadHome]
                                }
                                1 => {
                                    let on = !accounts.list.get(i).is_some_and(|a| a.incognito);
                                    vec![FinEffect::SetIncognito(i, on)]
                                }
                                _ => {
                                    let last = accounts.list.len() <= 1;
                                    let mut v = vec![FinEffect::SignOut(i)];
                                    if last {
                                        // No account left: start over.
                                        self.stack.clear();
                                        self.stack.push(connect_screen());
                                        self.home = Scan::Idle;
                                        v.push(FinEffect::Discover);
                                    } else if i == accounts.active {
                                        self.restart();
                                        v.push(FinEffect::LoadHome);
                                    }
                                    v
                                }
                            };
                        }
                        _ => {}
                    }
                    return vec![];
                }
                match action {
                    Action::Back => return self.back(),
                    Action::Up => *index = index.saturating_sub(1),
                    Action::Down => *index = (*index + 1).min(n - 1),
                    Action::Ok if *index == accs + SETTINGS_ADD => {
                        self.stack.push(connect_screen());
                        return vec![FinEffect::Discover];
                    }
                    Action::Ok if *index == accs + SETTINGS_AUTOPLAY => {
                        return vec![FinEffect::ToggleAutoplay];
                    }
                    Action::Left if *index == accs + SETTINGS_COUNTDOWN => {
                        return vec![FinEffect::CountdownStep(-1)];
                    }
                    Action::Right | Action::Ok if *index == accs + SETTINGS_COUNTDOWN => {
                        return vec![FinEffect::CountdownStep(1)];
                    }
                    Action::Left if *index == accs + SETTINGS_SKIP => {
                        return vec![FinEffect::SkipStep(-1)];
                    }
                    Action::Right | Action::Ok if *index == accs + SETTINGS_SKIP => {
                        return vec![FinEffect::SkipStep(1)];
                    }
                    Action::Ok | Action::OkLong | Action::Options if *index < accs => {
                        *menu = Some((*index, 0));
                    }
                    _ => {}
                }
                vec![]
            }
        }
    }

    /// The libraries shown as header tabs.
    pub fn header_libraries(&self) -> Vec<Item> {
        match &self.home {
            Scan::Done(v) => v.first().map(|d| d.libraries.clone()).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn handle_browse(&mut self, action: Action, accounts: &Accounts) -> Vec<FinEffect> {
        if self.header {
            return self.handle_header(action, accounts);
        }
        if action == Action::Back {
            self.focus_header();
            return vec![];
        }
        if self.tab != Tab::Home {
            return self.handle_library(action);
        }
        let rows = self.rows();
        match action {
            Action::Up if self.row == 0 => self.focus_header(),
            Action::Up => self.row -= 1,
            Action::Down if self.row + 1 < rows.len() => self.row += 1,
            Action::Left => {
                let c = self.col(self.row);
                self.set_col(self.row, c.saturating_sub(1));
            }
            Action::Right => {
                let n = rows.get(self.row).map_or(0, |r| r.items.len());
                let c = self.col(self.row);
                self.set_col(self.row, (c + 1).min(n.saturating_sub(1)));
            }
            Action::Options | Action::OkLong => {
                if let Some(it) = self.focused_item() {
                    // A library has nothing to choose from.
                    if it.kind() == Kind::Library {
                        return self.open_item(it);
                    }
                    self.stack.push(Screen::Details { item: it, index: 0 });
                }
            }
            Action::Ok => {
                if let Some(it) = self.focused_item() {
                    // Continue watching / Next up: play right away.
                    if it.playable() && self.row < 2 && !rows[self.row].libraries {
                        return vec![FinEffect::Play {
                            item: Box::new(it),
                            from_start: false,
                        }];
                    }
                    return self.open_item(it);
                }
            }
            _ => {}
        }
        vec![]
    }

    fn handle_header(&mut self, action: Action, accounts: &Accounts) -> Vec<FinEffect> {
        let tabs = self.tabs(accounts);
        let at = tabs.iter().position(|t| *t == self.header_tab).unwrap_or(0);
        match action {
            Action::Down => self.header = !self.has_content(),
            Action::Left => self.header_tab = tabs[at.saturating_sub(1)].clone(),
            Action::Right => self.header_tab = tabs[(at + 1).min(tabs.len() - 1)].clone(),
            Action::Ok | Action::OkLong => match &tabs[at] {
                Tab::Switch => return self.switch_backend(accounts),
                Tab::Account => self.stack.push(Screen::Settings {
                    index: accounts.active,
                    menu: None,
                }),
                tab => return self.open_tab(tab.clone()),
            },
            Action::Back => return self.back(),
            _ => {}
        }
        vec![]
    }

    /// The poster grid of the open library.
    fn handle_library(&mut self, action: Action) -> Vec<FinEffect> {
        let Tab::Library(id) = &self.tab else {
            return vec![];
        };
        let Some(page) = self.pages.get_mut(id) else {
            return vec![];
        };
        let list = page.items.items();
        let Some(item) = list.get(page.index) else {
            return vec![];
        };
        match action {
            Action::Ok => {
                let item = item.clone();
                return self.open_item(item);
            }
            // The same menu as on the first page.
            Action::OkLong | Action::Options => {
                let item = item.clone();
                self.stack.push(Screen::Details { item, index: 0 });
            }
            a => match crate::util::grid_move(page.index, a, GRID_COLS, list.len()) {
                Some(i) => page.index = i,
                None => self.focus_header(),
            },
        }
        vec![]
    }

    // ---------------------------------------------------------- results

    pub fn on_discovered(&mut self, servers: Vec<Server>) {
        self.on_discovered_for(Backend::Jellyfin, servers);
    }

    /// Servers found for `kind` (ignored when the switch moved on).
    pub fn on_discovered_for(&mut self, kind: Backend, servers: Vec<Server>) {
        for s in &mut self.stack {
            if let Screen::Connect {
                backend,
                servers: sc,
                index,
            } = s
                && *backend == kind
            {
                *sc = Scan::Done(servers.clone());
                // Focus stays where it is (on the switch too), within the list.
                *index = (*index).min(connect_rows(kind, sc));
            }
        }
    }

    /// The Quick Connect code, or why there is none (any more).
    pub fn on_quick_code(&mut self, result: Result<String, String>) {
        for s in &mut self.stack {
            if let Screen::QuickConnect { code, index, .. } = s {
                *code = match &result {
                    Ok(c) => Scan::Done(vec![c.clone()]),
                    Err(e) => Scan::Failed(e.clone()),
                };
                *index = 0;
            }
        }
    }

    /// This server has Quick Connect turned off: the password it is.
    pub fn on_quick_off(&mut self) {
        let Some(at) = self
            .stack
            .iter()
            .position(|s| matches!(s, Screen::QuickConnect { .. }))
        else {
            return;
        };
        let Screen::QuickConnect { server, .. } = self.stack.remove(at) else {
            return;
        };
        // Unless the user chose the password already.
        if at == self.stack.len() {
            self.stack.push(sign_in(server));
        }
    }

    /// Sign-in finished. On success the caller has stored the account;
    /// Catfyn goes to Browse.
    pub fn on_login(&mut self, result: Result<(), String>) -> Vec<FinEffect> {
        match result {
            Ok(()) => {
                self.stack.clear();
                self.stack.push(Screen::Browse);
                self.restart();
                self.error = None;
                vec![FinEffect::LoadHome]
            }
            Err(e) => {
                match self.stack.last_mut() {
                    Some(Screen::SignIn { busy, osk, .. }) => {
                        *busy = false;
                        osk.clear();
                    }
                    Some(Screen::PlexServers { busy, .. }) => *busy = false,
                    _ => {}
                }
                self.error = Some(e);
                vec![]
            }
        }
    }

    /// The code for plex.tv/link (or why there is none).
    pub fn on_plex_pin(&mut self, result: Result<String, String>) {
        if let Some(Screen::PlexLink { code }) = self.stack.last_mut() {
            *code = match result {
                Ok(c) => Scan::Done(vec![c]),
                Err(e) => Scan::Failed(e),
            };
        }
    }

    /// The code was entered (or it expired / failed): the account's
    /// servers. One server is used straight away; several are listed.
    pub fn on_plex_linked(
        &mut self,
        result: Result<(String, String, String, Vec<PlexServer>), String>,
    ) -> Vec<FinEffect> {
        if !matches!(self.stack.last(), Some(Screen::PlexLink { .. })) {
            return vec![];
        }
        let (user_id, user_name, cloud_token, list) = match result {
            Ok(r) if r.3.is_empty() => {
                self.on_plex_pin(Err("This Plex account has no servers".into()));
                return vec![];
            }
            Ok(r) => r,
            Err(e) => {
                self.on_plex_pin(Err(e));
                return vec![];
            }
        };
        let one = list.len() == 1;
        self.stack.pop();
        self.stack.push(Screen::PlexServers {
            list: list.clone(),
            user_id: user_id.clone(),
            user_name: user_name.clone(),
            cloud_token: cloud_token.clone(),
            index: 0,
            busy: one,
        });
        if one {
            vec![FinEffect::PlexUse {
                server: list[0].clone(),
                user_id,
                user_name,
                cloud_token,
            }]
        } else {
            vec![]
        }
    }

    /// Browse's Jellyfin | Plex switch: the other kind's account (the first
    /// one shown on Home, else the first).
    fn switch_backend(&mut self, accounts: &Accounts) -> Vec<FinEffect> {
        let now = accounts.active().map_or(Backend::Jellyfin, |a| a.backend);
        let want = if now == Backend::Plex {
            Backend::Jellyfin
        } else {
            Backend::Plex
        };
        let pick = accounts
            .list
            .iter()
            .position(|a| a.backend == want && !a.incognito)
            .or_else(|| accounts.list.iter().position(|a| a.backend == want));
        let Some(i) = pick else {
            return vec![];
        };
        self.restart();
        // On the switch, to go back with another press.
        self.header_tab = Tab::Switch;
        self.landing = false;
        vec![FinEffect::SwitchAccount(i), FinEffect::LoadHome]
    }

    /// Home's rows. When there are some already, the focus stays on its card
    /// and an error changes nothing.
    pub fn on_home(&mut self, result: Result<HomeData, String>) {
        match result {
            Ok(d) => {
                self.change_home(|f| f.home = Scan::Done(vec![d]));
                self.error = None;
            }
            Err(_) if matches!(self.home, Scan::Done(_)) => {}
            Err(e) => {
                self.home = Scan::Failed(e.clone());
                self.error = Some(e);
            }
        }
    }

    /// Change what Home shows. Every row keeps its place by title, and its
    /// column by item, as far as they are still there.
    fn change_home(&mut self, change: impl FnOnce(&mut Self)) {
        let places: Vec<(String, Option<String>, usize)> = self
            .rows()
            .into_iter()
            .enumerate()
            .map(|(i, r)| {
                let col = self.col(i);
                (r.title, r.items.get(col).map(|i| i.id.clone()), col)
            })
            .collect();
        change(self);
        let rows = self.rows();
        self.cols = rows
            .iter()
            .map(|r| {
                let old = places.iter().find(|p| p.0 == r.title);
                let same = |id: &String| r.items.iter().position(|i| i.id == *id);
                old.map_or(0, |(_, id, col)| {
                    let col = id.as_ref().and_then(same).unwrap_or(*col);
                    col.min(r.items.len() - 1)
                })
            })
            .collect();
        self.row = places
            .get(self.row)
            .and_then(|old| rows.iter().position(|r| r.title == old.0))
            .unwrap_or(self.row)
            .min(rows.len().saturating_sub(1));
        // A library may be gone from the server.
        let libraries = self.header_libraries();
        let gone =
            |t: &Tab| matches!(t, Tab::Library(id) if !libraries.iter().any(|l| l.id == *id));
        if gone(&self.tab) {
            self.tab = Tab::Home;
            self.focus_header();
        }
        if gone(&self.header_tab) {
            self.header_tab = self.tab.clone();
        }
        if std::mem::take(&mut self.landing) {
            self.header = false;
        }
        self.settle();
    }

    /// What to load again after watching something, so that every open
    /// screen shows the new positions. The other libraries load again when
    /// they are opened. The answers leave the focus where it is.
    pub fn after_watching(&self) -> Vec<FinEffect> {
        let mut v = vec![FinEffect::LoadHome];
        if let Tab::Library(id) = &self.tab {
            v.push(FinEffect::LoadLibrary(id.clone()));
        }
        v.extend(self.stack.iter().filter_map(|s| {
            match s {
                Screen::Series {
                    series,
                    seasons,
                    season,
                    ..
                } => seasons
                    .items()
                    .get(*season)
                    .map(|s| FinEffect::LoadEpisodes {
                        series: series.id.clone(),
                        season: s.id.clone(),
                    }),
                Screen::Details { item, .. } => Some(FinEffect::LoadItem(item.id.clone())),
                _ => None,
            }
        }));
        v
    }

    pub fn refresh_item(&mut self, fresh: Item) {
        for s in &mut self.stack {
            if let Screen::Details { item, index } = s
                && item.id == fresh.id
            {
                *index = (*index).min(detail_actions(&fresh).len().saturating_sub(1));
                *item = fresh.clone();
            }
        }
    }

    /// A library's items. When there are some already, the focus stays on its
    /// poster and an error changes nothing.
    pub fn on_library(&mut self, id: &str, result: Result<Vec<Item>, String>) {
        if let Some(page) = self.pages.get_mut(id) {
            reload_list(&mut page.items, &mut page.index, result);
        }
        self.settle();
    }

    pub fn on_seasons(
        &mut self,
        series_id: &str,
        result: Result<Vec<Item>, String>,
    ) -> Vec<FinEffect> {
        let mut eff = vec![];
        for s in &mut self.stack {
            if let Screen::Series {
                series,
                seasons,
                season,
                episodes,
                index,
                ..
            } = s
                && series.id == series_id
            {
                *seasons = match &result {
                    Ok(v) => Scan::Done(v.clone()),
                    Err(e) => Scan::Failed(e.clone()),
                };
                // The first season not fully watched.
                *season = seasons.items().iter().position(|x| !x.played).unwrap_or(0);
                eff = load_season(series, seasons, *season, episodes, index);
            }
        }
        eff
    }

    /// A season's episodes: like [`Fin::on_library`], but new ones start at
    /// the first episode not watched yet.
    pub fn on_episodes(&mut self, season_id: &str, result: Result<Vec<Item>, String>) {
        for s in &mut self.stack {
            if let Screen::Series {
                seasons,
                season,
                episodes,
                index,
                ..
            } = s
                && seasons
                    .items()
                    .get(*season)
                    .is_some_and(|x| x.id == season_id)
            {
                let first = !matches!(episodes, Scan::Done(_));
                reload_list(episodes, index, result.clone());
                if first {
                    *index = episodes.items().iter().position(|x| !x.played).unwrap_or(0);
                }
            }
        }
    }
}

/// Put a new answer in a list, with `index` on the same item. A list that is
/// there already stays when the answer is an error.
fn reload_list(list: &mut Scan<Item>, index: &mut usize, result: Result<Vec<Item>, String>) {
    match result {
        Ok(new) => {
            let id = list.items().get(*index).map(|i| &i.id);
            *index = new
                .iter()
                .position(|i| Some(&i.id) == id)
                .unwrap_or(*index)
                .min(new.len().saturating_sub(1));
            *list = Scan::Done(new);
        }
        Err(_) if matches!(list, Scan::Done(_)) => {}
        Err(e) => *list = Scan::Failed(e),
    }
}

/// "Add a server", on Jellyfin (looking for servers), the first entry
/// focused.
fn connect_screen() -> Screen {
    Screen::Connect {
        backend: Backend::Jellyfin,
        servers: Scan::Busy,
        index: 1,
    }
}

/// Entries under the Jellyfin | Plex switch.
fn connect_rows(backend: Backend, servers: &Scan<Server>) -> usize {
    match backend {
        Backend::Jellyfin => servers.items().len() + 1,
        Backend::Plex => servers.items().len() + 2,
    }
}

fn address_screen(backend: Backend) -> Screen {
    Screen::Address {
        backend,
        osk: Box::new(Osk::new(false, "Next")),
    }
}

/// Browse shows a Jellyfin | Plex switch when both have an account.
pub fn header_switch(accounts: &Accounts) -> bool {
    accounts.backends().len() > 1
}

fn quick_connect(server: &Server) -> Screen {
    Screen::QuickConnect {
        server: server.clone(),
        code: Scan::Busy,
        index: 0,
    }
}

fn sign_in(server: Server) -> Screen {
    Screen::SignIn {
        server,
        step: SignInStep::User,
        user: String::new(),
        osk: Box::new(Osk::new(false, "Next")),
        busy: false,
    }
}

fn load_season(
    series: &Item,
    seasons: &Scan<Item>,
    season: usize,
    episodes: &mut Scan<Item>,
    index: &mut usize,
) -> Vec<FinEffect> {
    *index = 0;
    match seasons.items().get(season) {
        Some(s) => {
            *episodes = Scan::Busy;
            vec![FinEffect::LoadEpisodes {
                series: series.id.clone(),
                season: s.id.clone(),
            }]
        }
        None => {
            *episodes = Scan::Done(Vec::new());
            vec![]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    fn item(id: &str, kind: &str) -> Item {
        Item {
            id: id.into(),
            name: id.into(),
            kind_raw: kind.into(),
            ..Item::default()
        }
    }

    fn signed_in() -> Accounts {
        let mut a = Accounts::default();
        a.add(Account {
            server: "http://s:8096".into(),
            user_id: "u".into(),
            token: "t".into(),
            ..Account::default()
        });
        a
    }

    fn type_text(f: &mut Fin, a: &Accounts, text: &str) -> Vec<FinEffect> {
        let mut out = vec![];
        for c in text.chars() {
            out.extend(f.handle(Char(c), a));
        }
        out
    }

    /// Press the OSK's Done key: Enter on a physical keyboard submits.
    fn submit(f: &mut Fin, a: &Accounts) -> Vec<FinEffect> {
        // Move focus to the Done key by typing then pressing OK on it:
        // the OSK treats Char('\n') as nothing, so use its API directly.
        if let Some(Screen::Address { osk, .. } | Screen::SignIn { osk, .. }) = f.stack.last_mut() {
            let rows = osk.rows();
            let r = rows.len() - 1;
            let c = rows[r]
                .iter()
                .position(|k| matches!(k.kind, crate::osk::KeyKind::Done))
                .unwrap();
            osk.set_focus(r, c);
        }
        f.handle(Ok, a)
    }

    fn movies(ids: &[&str]) -> Vec<Item> {
        ids.iter().map(|id| item(id, "Movie")).collect()
    }

    /// On Home, with two libraries and three rows: Next up (n1, n2),
    /// Libraries (films, shows), Latest in films (m1, m2).
    fn at_home() -> (Fin, Accounts) {
        let a = signed_in();
        let (mut f, _) = Fin::open(&a);
        f.on_home(Result::Ok(home_data()));
        (f, a)
    }

    fn home_data() -> HomeData {
        HomeData {
            next_up: movies(&["n1", "n2"]),
            libraries: vec![
                item("films", "CollectionFolder"),
                item("shows", "CollectionFolder"),
            ],
            latest: vec![("films".into(), movies(&["m1", "m2"]))],
            ..HomeData::default()
        }
    }

    fn lib(id: &str) -> Tab {
        Tab::Library(id.into())
    }

    fn press(f: &mut Fin, a: &Accounts, keys: &[Action]) -> Vec<FinEffect> {
        keys.iter().flat_map(|k| f.handle(*k, a)).collect()
    }

    /// Eight films, from `at_home`, with the focus on the first poster.
    fn in_films() -> (Fin, Accounts) {
        let (mut f, a) = at_home();
        assert_eq!(
            press(&mut f, &a, &[Up, Right, Ok]),
            [FinEffect::LoadLibrary("films".into())]
        );
        let ids = ["f0", "f1", "f2", "f3", "f4", "f5", "f6", "f7"];
        f.on_library("films", Result::Ok(movies(&ids)));
        f.handle(Down, &a);
        (f, a)
    }

    #[test]
    fn the_menu_button_opens_and_closes_an_items_page_in_a_library() {
        let (mut f, a) = in_films();
        f.handle(Right, &a);
        for open in [Options, OkLong] {
            assert!(f.handle(open, &a).is_empty());
            assert!(
                matches!(f.stack.last(), Some(Screen::Details { item, .. }) if item.id == "f1")
            );
            f.handle(Options, &a);
            assert!(matches!(f.screen(), Some(Screen::Browse)));
            assert_eq!((f.library().unwrap().index, f.header), (1, false));
        }
    }

    #[test]
    fn the_tab_bar_holds_home_the_libraries_and_the_account() {
        let (mut f, a) = at_home();
        assert!(!f.header, "the rows take the focus when they arrive");
        // Down a row and right, then up again to the bar.
        press(&mut f, &a, &[Down, Right, Up, Right, Up]);
        assert!(f.header);
        assert_eq!(f.header_tab, Tab::Home);
        for want in [lib("films"), lib("shows"), Tab::Account, Tab::Account] {
            f.handle(Right, &a);
            assert_eq!(f.header_tab, want);
        }
        // Moving along the bar opens nothing.
        assert_eq!(f.tab, Tab::Home);
        // Down: exactly where it was, from any tab.
        assert!(f.handle(Down, &a).is_empty());
        assert_eq!(f.focused_item().unwrap().id, "n2");
        f.handle(Down, &a);
        assert_eq!(f.focused_item().unwrap().id, "shows");
        // Back: the bar, on the open tab, then out.
        assert!(f.handle(Back, &a).is_empty());
        assert_eq!((f.header, &f.header_tab), (true, &Tab::Home));
        assert_eq!(f.handle(Back, &a), [FinEffect::Close]);
    }

    #[test]
    fn a_library_is_a_tab_like_home() {
        let (mut f, a) = in_films();
        assert_eq!(f.tab, lib("films"));
        assert!(!f.header);
        press(&mut f, &a, &[Right, Down]);
        assert_eq!(f.library().unwrap().index, 7);
        // One Up is one row; the next one is the bar.
        f.handle(Up, &a);
        assert_eq!((f.library().unwrap().index, f.header), (1, false));
        f.handle(Up, &a);
        assert_eq!((f.header, &f.header_tab), (true, &lib("films")));
        f.handle(Down, &a);
        assert_eq!((f.library().unwrap().index, f.header), (1, false));
        // Back does the same, and once more leaves.
        assert!(f.handle(Back, &a).is_empty());
        assert_eq!((f.header, &f.header_tab), (true, &lib("films")));
        // OK on the open tab goes into its page again.
        assert!(f.handle(Ok, &a).is_empty());
        assert!(!f.header);
        press(&mut f, &a, &[Back]);
        assert_eq!(f.handle(Back, &a), [FinEffect::Close]);
    }

    #[test]
    fn tabs_keep_their_place_and_do_not_pile_up() {
        let (mut f, a) = in_films();
        f.handle(Right, &a);
        // Home has its rows: straight into them, at the old card.
        assert!(press(&mut f, &a, &[Up, Left, Ok]).is_empty());
        assert_eq!((&f.tab, f.header), (&Tab::Home, false));
        assert_eq!(f.focused_item().unwrap().id, "n1");
        // The Libraries row opens the same tab, with what it had. It loads
        // again quietly.
        assert_eq!(
            press(&mut f, &a, &[Down, Ok]),
            [FinEffect::LoadLibrary("films".into())]
        );
        assert_eq!((f.library().unwrap().index, f.header), (1, false));
        assert_eq!(f.stack.len(), 1);
        // The new answer has a film before it: still on the same one.
        f.on_library("films", Result::Ok(movies(&["new", "f0", "f1"])));
        assert_eq!(f.library().unwrap().index, 2);
        // An error changes nothing.
        f.on_library("films", Err("Can't reach the server".into()));
        assert_eq!((f.library().unwrap().index, f.header), (2, false));
        // Another library, and Home again.
        press(&mut f, &a, &[Up, Right, Ok]);
        assert_eq!((&f.tab, f.stack.len()), (&lib("shows"), 1));
        press(&mut f, &a, &[Left, Left, Ok]);
        assert_eq!(f.focused_item().unwrap().id, "films");
    }

    #[test]
    fn a_page_returns_to_the_poster_it_was_opened_from() {
        let (mut f, a) = in_films();
        press(&mut f, &a, &[Right, Right, Ok]);
        assert!(matches!(f.screen(), Some(Screen::Details { item, .. }) if item.id == "f2"));
        f.handle(Back, &a);
        assert_eq!((f.library().unwrap().index, f.header), (2, false));
        // The settings return to their button.
        press(&mut f, &a, &[Up, Right, Right, Ok]);
        assert!(matches!(f.screen(), Some(Screen::Settings { .. })));
        f.handle(Back, &a);
        assert_eq!((f.header, &f.header_tab), (true, &Tab::Account));
        assert_eq!(f.tab, lib("films"));
    }

    #[test]
    fn a_library_without_posters_keeps_the_focus_in_the_bar() {
        for empty in [
            Result::Ok(vec![]),
            Err("Can't reach the server".to_string()),
        ] {
            let (mut f, a) = at_home();
            press(&mut f, &a, &[Up, Right, Ok]);
            let on_tab = |f: &Fin| f.header && f.header_tab == lib("films");
            assert!(on_tab(&f), "it loads");
            f.handle(Down, &a);
            assert!(on_tab(&f));
            // A second press does not load twice.
            assert!(f.handle(Ok, &a).is_empty());
            f.on_library("films", empty);
            for key in [Down, Up] {
                f.handle(key, &a);
                assert!(on_tab(&f));
            }
            // OK tries again.
            assert_eq!(f.handle(Ok, &a), [FinEffect::LoadLibrary("films".into())]);
            assert!(on_tab(&f));
            // The other tabs are there all the time.
            press(&mut f, &a, &[Left, Ok]);
            assert_eq!(f.focused_item().unwrap().id, "n1");
        }
    }

    #[test]
    fn a_library_that_empties_gives_the_focus_to_the_bar() {
        let (mut f, _) = in_films();
        f.on_library("films", Result::Ok(vec![]));
        assert_eq!((f.header, &f.header_tab), (true, &lib("films")));
        // The library itself is gone from the server.
        f.on_home(Result::Ok(HomeData {
            libraries: vec![item("shows", "CollectionFolder")],
            ..home_data()
        }));
        assert_eq!((&f.tab, &f.header_tab), (&Tab::Home, &Tab::Home));
        assert!(f.header);
    }

    #[test]
    fn home_does_not_take_the_focus_from_who_moved_on() {
        let a = signed_in();
        let (mut f, _) = Fin::open(&a);
        assert_eq!((f.header, &f.header_tab), (true, &Tab::Home));
        // To the account button before the libraries are known.
        f.handle(Right, &a);
        assert_eq!(f.header_tab, Tab::Account);
        f.on_home(Result::Ok(home_data()));
        assert_eq!((f.header, &f.header_tab), (true, &Tab::Account));
    }

    #[test]
    fn another_account_starts_on_its_home() {
        let (mut f, mut a) = in_films();
        a.list.push(Account {
            user_id: "u2".into(),
            ..a.list[0].clone()
        });
        press(&mut f, &a, &[Up, Right, Right, Ok]);
        assert_eq!(
            press(&mut f, &a, &[Down, Ok, Ok]),
            [FinEffect::SwitchAccount(1), FinEffect::LoadHome]
        );
        assert_eq!((&f.tab, f.pages.len()), (&Tab::Home, 0));
        // A late answer for the account before is not shown.
        f.on_library("films", Result::Ok(movies(&["f0"])));
        assert!(f.pages.is_empty());
        f.on_home(Result::Ok(home_data()));
        assert_eq!(f.focused_item().unwrap().id, "n1");
    }

    #[test]
    fn first_open_connects_and_signs_in() {
        let none = Accounts::default();
        let (mut f, eff) = Fin::open(&none);
        assert_eq!(eff, vec![FinEffect::Discover]);
        f.on_discovered(vec![Server {
            id: "1".into(),
            name: "Den".into(),
            address: "http://10.0.0.5:8096".into(),
        }]);
        let eff = f.handle(Ok, &none);
        assert!(matches!(&eff[..], [FinEffect::QuickConnect(s)] if s.name == "Den"));
        f.handle(Ok, &none); // "Use a password"
        assert!(f.text_mode());
        type_text(&mut f, &none, "ok");
        assert!(submit(&mut f, &none).is_empty());
        type_text(&mut f, &none, "pw");
        let eff = submit(&mut f, &none);
        assert!(
            matches!(&eff[0], FinEffect::Login { user, password, .. } if user == "ok" && password == "pw")
        );
        // Wrong password: stay, show the error, keyboard cleared.
        assert!(
            f.on_login(Err("Wrong user name or password".into()))
                .is_empty()
        );
        assert!(f.error.is_some());
        assert_eq!(f.on_login(Result::Ok(())), vec![FinEffect::LoadHome]);
        assert!(matches!(f.screen(), Some(Screen::Browse)));
    }

    #[test]
    fn manual_address() {
        let none = Accounts::default();
        let (mut f, _) = Fin::open(&none);
        f.on_discovered(vec![]);
        f.handle(Ok, &none); // "Enter address"
        type_text(&mut f, &none, "nas");
        let eff = submit(&mut f, &none);
        assert!(matches!(&eff[..], [FinEffect::QuickConnect(s)] if s.address == "http://nas:8096"));
        assert!(
            matches!(f.screen(), Some(Screen::QuickConnect { server, .. }) if server.address == "http://nas:8096")
        );
    }

    /// The Quick Connect screen of a server found on the network.
    fn at_quick_connect(none: &Accounts) -> Fin {
        let (mut f, _) = Fin::open(none);
        f.on_discovered(vec![Server {
            id: "1".into(),
            name: "Den".into(),
            address: "http://10.0.0.5:8096".into(),
        }]);
        f.handle(Ok, none);
        f
    }

    #[test]
    fn quick_connect_signs_in_and_makes_new_codes() {
        let none = Accounts::default();
        let mut f = at_quick_connect(&none);
        f.on_quick_code(Result::Ok("123456".into()));
        assert!(
            matches!(f.screen(), Some(Screen::QuickConnect { code: Scan::Done(c), .. }) if c[0] == "123456")
        );
        // Expired: OK asks for another one, Right goes to the password.
        f.on_quick_code(Err("The code has expired".into()));
        assert!(matches!(
            &f.handle(Ok, &none)[..],
            [FinEffect::QuickConnect(_)]
        ));
        f.on_quick_code(Err("The code has expired".into()));
        f.handle(Right, &none);
        assert!(f.handle(Ok, &none).is_empty());
        assert!(matches!(f.screen(), Some(Screen::SignIn { .. })));
        // Back returns to the code, and from there to the servers.
        f.handle(Back, &none);
        assert!(matches!(f.screen(), Some(Screen::QuickConnect { .. })));
        assert_eq!(f.handle(Back, &none), vec![FinEffect::QuickConnectStop]);
        assert!(matches!(f.screen(), Some(Screen::Connect { .. })));
        // Approved.
        f.handle(Ok, &none);
        f.on_quick_code(Result::Ok("654321".into()));
        assert_eq!(f.on_login(Result::Ok(())), vec![FinEffect::LoadHome]);
        assert!(matches!(f.screen(), Some(Screen::Browse)));
    }

    #[test]
    fn quick_connect_off_asks_for_the_password() {
        let none = Accounts::default();
        let mut f = at_quick_connect(&none);
        f.on_quick_off();
        assert!(matches!(f.screen(), Some(Screen::SignIn { .. })));
        f.handle(Back, &none);
        assert!(matches!(f.screen(), Some(Screen::Connect { .. })));
        // Chosen before the server answered: what was typed stays.
        f.handle(Ok, &none);
        f.handle(Ok, &none);
        type_text(&mut f, &none, "kat");
        f.on_quick_off();
        assert!(matches!(f.screen(), Some(Screen::SignIn { osk, .. }) if osk.text() == "kat"));
        f.handle(Back, &none);
        assert!(matches!(f.screen(), Some(Screen::Connect { .. })));
    }

    #[cfg(feature = "plex")]
    #[test]
    fn plex_sign_in_with_a_code() {
        let none = Accounts::default();
        let (mut f, _) = Fin::open(&none);
        f.on_discovered(vec![]);
        // Up to the switch, over to Plex, down to "Sign in with Plex".
        f.handle(Up, &none);
        assert_eq!(f.handle(Right, &none), vec![FinEffect::DiscoverPlex]);
        assert!(matches!(
            f.screen(),
            Some(Screen::Connect {
                backend: Backend::Plex,
                ..
            })
        ));
        // A server found on the network is offered under "Sign in".
        f.on_discovered_for(
            Backend::Plex,
            vec![Server {
                id: "m1".into(),
                name: "Den".into(),
                address: "http://10.0.0.9:32400".into(),
            }],
        );
        // Jellyfin's late answer does not land on the Plex side.
        f.on_discovered(vec![]);
        f.handle(Down, &none);
        f.handle(Down, &none);
        assert_eq!(
            f.handle(Ok, &none),
            vec![FinEffect::PlexAddress("http://10.0.0.9:32400".into())]
        );
        f.handle(Up, &none);
        assert_eq!(f.handle(Ok, &none), vec![FinEffect::PlexPin]);
        f.on_plex_pin(Result::Ok("A1B2".into()));
        assert!(
            matches!(f.screen(), Some(Screen::PlexLink { code: Scan::Done(c) }) if c[0] == "A1B2")
        );
        let server = |name: &str| PlexServer {
            name: name.into(),
            id: "s1".into(),
            token: "t".into(),
            addresses: vec!["http://10.0.0.9:32400".into()],
            owned: true,
        };
        // Two servers: pick one.
        let eff = f.on_plex_linked(Result::Ok((
            "u".into(),
            "kat".into(),
            "cloud".into(),
            vec![server("Den"), server("Office")],
        )));
        assert!(eff.is_empty());
        f.handle(Down, &none);
        assert!(matches!(
            &f.handle(Ok, &none)[0],
            FinEffect::PlexUse { server, user_name, .. } if server.name == "Office" && user_name == "kat"
        ));
        // Can't reach it: the list again, with the error.
        f.on_login(Err("Can't reach Office".into()));
        assert!(matches!(
            f.screen(),
            Some(Screen::PlexServers { busy: false, .. })
        ));
        assert_eq!(f.on_login(Result::Ok(())), vec![FinEffect::LoadHome]);
    }

    #[cfg(feature = "plex")]
    #[test]
    fn plex_code_backs_out_and_retries() {
        let none = Accounts::default();
        let (mut f, _) = Fin::open(&none);
        f.handle(Up, &none);
        f.handle(Ok, &none); // the switch: Plex
        f.handle(Down, &none);
        f.handle(Ok, &none);
        // One server is used straight away.
        f.on_plex_pin(Result::Ok("ZZZZ".into()));
        f.on_plex_pin(Err("The code expired".into()));
        assert_eq!(
            f.handle(Ok, &none),
            vec![FinEffect::PlexStop, FinEffect::PlexPin]
        );
        let back = f.handle(Back, &none);
        assert_eq!(back[0], FinEffect::PlexStop);
        assert!(matches!(f.screen(), Some(Screen::Connect { .. })));
        // A Plex address goes straight to the server (no user name).
        f.handle(Down, &none);
        f.handle(Ok, &none);
        type_text(&mut f, &none, "10.0.0.9");
        assert_eq!(
            submit(&mut f, &none),
            vec![FinEffect::PlexAddress("http://10.0.0.9:32400".into())]
        );
    }

    #[test]
    fn switch_between_jellyfin_and_plex() {
        let mut a = signed_in();
        a.add(crate::jellyfin::Account {
            backend: Backend::Plex,
            server: "http://10.0.0.9:32400".into(),
            user_id: "p1".into(),
            ..Default::default()
        });
        a.active = 0;
        assert!(header_switch(&a));
        let (mut f, _) = Fin::open(&a);
        f.on_home(Result::Ok(HomeData::default()));
        // No rows: the bar has focus. After Home and the (no) libraries comes
        // the switch, then the account button.
        assert_eq!((f.header, &f.header_tab), (true, &Tab::Home));
        assert_eq!(
            press(&mut f, &a, &[Right, Ok]),
            vec![FinEffect::SwitchAccount(1), FinEffect::LoadHome]
        );
        f.handle(Right, &a);
        f.handle(Ok, &a);
        assert!(matches!(f.screen(), Some(Screen::Settings { .. })));
    }

    #[test]
    fn browse_rows_play_and_open() {
        let a = signed_in();
        let (mut f, eff) = Fin::open(&a);
        assert_eq!(eff, vec![FinEffect::LoadHome]);
        let mut ep = item("e1", "Episode");
        ep.position = 100.0;
        f.on_home(Result::Ok(HomeData {
            resume: vec![ep.clone()],
            next_up: vec![],
            libraries: vec![item("lib", "CollectionFolder")],
            latest: vec![("Movies".into(), vec![item("m1", "Movie")])],
        }));
        assert_eq!(f.rows().len(), 3);
        assert_eq!(
            f.handle(Ok, &a),
            vec![FinEffect::Play {
                item: Box::new(ep),
                from_start: false
            }]
        );
        // Libraries row → library grid.
        f.handle(Down, &a);
        assert_eq!(f.handle(Ok, &a), vec![FinEffect::LoadLibrary("lib".into())]);
        f.on_library(
            "lib",
            Result::Ok(vec![item("s1", "Series"), item("m2", "Movie")]),
        );
        f.handle(Down, &a);
        assert_eq!(f.handle(Ok, &a), vec![FinEffect::LoadSeasons("s1".into())]);
        let mut s1 = item("se1", "Season");
        s1.played = true;
        let eff = f.on_seasons("s1", Result::Ok(vec![s1, item("se2", "Season")]));
        assert_eq!(
            eff,
            vec![FinEffect::LoadEpisodes {
                series: "s1".into(),
                season: "se2".into()
            }]
        );
        f.on_episodes("se2", Result::Ok(vec![item("x1", "Episode")]));
        f.handle(Down, &a);
        assert!(matches!(&f.handle(Ok, &a)[0], FinEffect::Play { item, .. } if item.id == "x1"));
        // Back ×3: Series → library → its tab → close.
        f.handle(Back, &a);
        assert!(matches!(f.screen(), Some(Screen::Browse)));
        assert_eq!((&f.tab, f.header), (&lib("lib"), false));
        f.handle(Back, &a);
        assert!(f.header);
        assert_eq!(f.handle(Back, &a), vec![FinEffect::Close]);
    }

    #[test]
    fn home_refresh_keeps_focus_on_a_remaining_card() {
        let a = signed_in();
        let (mut f, _) = Fin::open(&a);
        let mut data = HomeData {
            resume: vec![item("m1", "Movie"), item("m2", "Movie")],
            ..Default::default()
        };
        f.on_home(Result::Ok(data.clone()));
        f.handle(Right, &a);
        assert_eq!(f.focused_item().unwrap().id, "m2");
        data.resume.pop();
        f.on_home(Result::Ok(data));
        assert_eq!(f.focused_item().unwrap().id, "m1");
        assert!(matches!(&f.handle(Ok, &a)[..], [FinEffect::Play { item, .. }] if item.id == "m1"));
    }

    #[test]
    fn details_actions() {
        let mut m = item("m", "Movie");
        assert_eq!(detail_actions(&m), vec!["Play"]);
        m.position = 600.0;
        assert_eq!(detail_actions(&m), vec!["Resume", "Play from start"]);
        let mut e = item("e", "Episode");
        e.series_id = "s".into();
        assert_eq!(detail_actions(&e), vec!["Play", "Go to series"]);
    }

    #[test]
    fn accounts_menu() {
        let mut a = signed_in();
        a.add(Account {
            server: "http://s:8096".into(),
            user_id: "u2".into(),
            token: "t2".into(),
            ..Account::default()
        });
        let (mut f, _) = Fin::open(&a);
        f.on_home(Result::Ok(HomeData::default()));
        assert!(f.header, "an empty Home leaves the focus in the bar");
        press(&mut f, &a, &[Right, Ok]);
        assert!(matches!(
            f.screen(),
            Some(Screen::Settings { index: 1, .. })
        ));
        f.handle(Ok, &a); // menu of account 1
        assert_eq!(
            f.handle(Down, &a)
                .into_iter()
                .chain(f.handle(Ok, &a))
                .collect::<Vec<_>>(),
            vec![FinEffect::SetIncognito(1, true)]
        );
        f.handle(Up, &a);
        f.handle(Ok, &a);
        assert_eq!(
            f.handle(Ok, &a),
            vec![FinEffect::SwitchAccount(0), FinEffect::LoadHome]
        );
        assert!(matches!(f.screen(), Some(Screen::Browse)));
        // After the accounts (the screen opens on the active one, 1):
        // Add account, then playback settings.
        press(&mut f, &a, &[Right, Ok]);
        f.handle(Down, &a);
        assert_eq!(f.handle(Down, &a), vec![]);
        assert_eq!(f.handle(Ok, &a), vec![FinEffect::ToggleAutoplay]);
        f.handle(Down, &a);
        assert_eq!(f.handle(Left, &a), vec![FinEffect::CountdownStep(-1)]);
        assert_eq!(f.handle(Right, &a), vec![FinEffect::CountdownStep(1)]);
        assert_eq!(f.handle(Down, &a), vec![]);
        assert_eq!(f.handle(Ok, &a), vec![FinEffect::SkipStep(1)]);
        assert_eq!(f.handle(Down, &a), vec![], "it is the last row");
        f.handle(Up, &a);
        f.handle(Up, &a);
        f.handle(Up, &a);
        assert_eq!(f.handle(Ok, &a), vec![FinEffect::Discover]);
    }

    #[test]
    fn failed_home_retries_on_ok() {
        let a = signed_in();
        let (mut f, _) = Fin::open(&a);
        f.on_home(Err("Can't reach the server".into()));
        // The focus shows on Home's tab, whatever is pressed.
        f.handle(Down, &a);
        assert_eq!((f.header, &f.header_tab), (true, &Tab::Home));
        assert_eq!(f.handle(Ok, &a), vec![FinEffect::LoadHome]);
        assert!(matches!(f.home, Scan::Busy));
        // The app tries by itself as well: nothing moves.
        f.handle(Right, &a);
        f.on_home(Err("Can't reach the server".into()));
        assert_eq!((f.header, &f.header_tab), (true, &Tab::Account));
    }

    #[test]
    fn home_continue_items_merge() {
        let d = HomeData {
            resume: vec![item("a", "Movie")],
            next_up: vec![item("a", "Movie"), item("b", "Episode")],
            ..Default::default()
        };
        let ids: Vec<String> = d.continue_items().into_iter().map(|i| i.id).collect();
        assert_eq!(ids, ["a", "b"]);
        // One entry per series: the most recent episode stays, the other
        // half-watched ones of the same show go; Next up's episode of that
        // show is a duplicate too.
        let ep = |id: &str, series: &str| {
            let mut e = item(id, "Episode");
            e.series_id = series.into();
            e
        };
        let d = HomeData {
            resume: vec![
                ep("s1e3", "show1"),
                item("film", "Movie"),
                ep("s1e2", "show1"),
                ep("x2", "show2"),
            ],
            next_up: vec![ep("s1e4", "show1"), ep("y1", "show3")],
            ..Default::default()
        };
        let ids: Vec<String> = d.continue_items().into_iter().map(|i| i.id).collect();
        assert_eq!(ids, ["s1e3", "film", "x2", "y1"]);
        let ids: Vec<String> = d.rows()[0].items.iter().map(|i| i.id.clone()).collect();
        assert_eq!(ids, ["s1e3", "film", "x2"]);
    }

    #[test]
    fn a_refresh_after_watching_keeps_the_focus() {
        let item = |id: &str| Item {
            id: id.into(),
            name: id.into(),
            kind_raw: "Movie".into(),
            ..Item::default()
        };
        let data = |resume: &[&str], next: &[&str]| HomeData {
            resume: resume.iter().map(|i| item(i)).collect(),
            next_up: next.iter().map(|i| item(i)).collect(),
            ..HomeData::default()
        };
        let accounts = Accounts::default();
        let (mut f, _) = Fin::open(&accounts);
        f.stack = vec![Screen::Browse];
        f.on_home(Result::Ok(data(&["a", "b", "c"], &["x", "y"])));
        f.handle(Action::Right, &accounts);
        f.handle(Action::Right, &accounts);
        assert_eq!(f.focused_item().unwrap().id, "c");
        // The one just watched moves to the front, the focus goes with it.
        f.on_home(Result::Ok(data(&["c", "a", "b"], &["x", "y"])));
        assert_eq!(f.focused_item().unwrap().id, "c");
        // Watched to the end: its neighbour gets the focus.
        f.on_home(Result::Ok(data(&["a", "b"], &["x", "y"])));
        assert!(f.focused_item().is_some());
        // The row above is gone: still on the same title.
        f.handle(Action::Down, &accounts);
        f.handle(Action::Right, &accounts);
        assert_eq!(f.focused_item().unwrap().id, "y");
        f.on_home(Result::Ok(data(&[], &["x", "y"])));
        assert_eq!(f.focused_item().unwrap().id, "y");
    }
}
