//! The screens of the Jellyfin section and the way between them, without any
//! drawing or network.
//!
//! The app owns one [`Fin`]. Input goes to [`Fin::handle`], which returns
//! [`FinEffect`]s for the app to carry out (requests, playback). What came of
//! them goes back in with the `on_*` methods. Drawing lives in
//! the app's `jellyfin/view.rs`; the Jellyfin API is in [`crate::jellyfin`].
//!
//! Screens (a stack; Back pops; Browse is always the lowest one):
//!
//! ```text
//! Connect   servers found on the network · "Enter address"
//! Address   on-screen keyboard for a server address
//! QuickConnect  a code to approve on another device · "Use a password"
//! SignIn    user name, then password (on-screen keyboard)
//! Browse    the tab bar (Home, each library, Search, the account button)
//!           above the open tab's page. Home: Continue watching · Next up ·
//!           Libraries · Latest in <library>… A library: a poster grid.
//!           Search: an on-screen keyboard above rows of results. Up from the
//!           first row and Back go to the bar; Back there leaves
//! Series    watched switch · seasons row · episode list
//! Details   buttons (Resume / Play from start, watched, favorite, Go to
//!           series) · cast · More like this. A collection: Play (the next
//!           film of it), watched, favorite · its titles
//! Settings  accounts (OK = options: use, incognito, sign out), Add
//!           an account, next-episode autoplay and countdown
//! ```

mod details;
mod home;
mod search;

pub use details::{DetailAction, Details, detail_actions};
pub use home::{HomeData, Row, one_per_series};
pub use search::Search;

use crate::input::Action;
#[cfg(test)]
use crate::jellyfin::Account;
use crate::jellyfin::{About, Accounts, Backend, Flag, Item, Kind, Server};
use crate::osk::{Edge, Osk, OskEvent};
use crate::plex::PlexServer;
use crate::scan::Scan;
use std::collections::HashMap;

/// What a page says instead of its rows when the saved sign-in is no good.
pub const EXPIRED: &str = "Your sign-in has expired";
/// The one failure of a sign-in that is about what was typed.
pub const WRONG_PASSWORD: &str = "Wrong user name or password";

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
    /// Load everything about one item, for the page that shows it.
    LoadItem(String),
    /// Load titles like `of`, for the page of the item `id`.
    LoadSimilar {
        id: String,
        of: String,
    },
    /// Load the titles of a collection.
    LoadCollection(String),
    /// Look for titles by name. While `typing` it can wait for the next
    /// letter. Answered with [`Fin::on_search`].
    Search {
        text: String,
        typing: bool,
    },
    /// Tell the server that an item is watched or a favorite, or not.
    /// Answered with [`Fin::on_marked`].
    Mark {
        id: String,
        flag: Flag,
        on: bool,
    },
    Play {
        item: Box<Item>,
        from_start: bool,
    },
    /// Plex: get a code for plex.tv/link (the app then waits for it to be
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
    /// Back to the home screen.
    Close,
    Toast(String),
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
        series: Box<Item>,
        seasons: Scan<Item>,
        season: usize,
        episodes: Scan<Item>,
        /// See [`series_area`].
        area: SeriesArea,
        index: usize,
    },
    Details(Box<Details>),
    /// The settings: the accounts, "Add an account", then playback (the [`SETTINGS_AUTOPLAY`]
    /// to [`SETTINGS_SKIP`] rows after the accounts).
    Settings {
        index: usize,
        /// Options of account `i` open: (i, focused option).
        menu: Option<(usize, usize)>,
    },
}

/// What can have focus in the bar at the top. The page on screen is always
/// [`Tab::Home`], a [`Tab::Library`] or [`Tab::Search`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Tab {
    Home,
    /// A library, by id.
    Library(String),
    Search,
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

/// The part of a series page with focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeriesArea {
    /// The button at the top: the watched switch, or "Try again" when the
    /// seasons did not load.
    Button,
    Seasons,
    Episodes,
}

/// Where the focus shows: on the button while there are no seasons.
pub fn series_area(area: SeriesArea, seasons: &Scan<Item>) -> SeriesArea {
    if seasons.items().is_empty() {
        SeriesArea::Button
    } else {
        area
    }
}

/// A switch the server has not confirmed yet. The screen shows it already.
#[derive(Debug, Clone)]
struct Change {
    id: String,
    flag: Flag,
    /// What the user chose last.
    wanted: bool,
    /// What the server was asked for. One request at a time, so that they
    /// arrive in order.
    asked: bool,
    /// What the server said yes to since the first press.
    confirmed: Option<bool>,
    /// The items it changed, as they were before the first press.
    before: HashMap<String, Item>,
    /// Home's focus before and after its rows changed.
    focus: [(usize, Vec<usize>); 2],
}

/// Whether a switch on `id` changes `item`: marking a series marks its
/// episodes.
fn concerns(item: &Item, id: &str, flag: Flag) -> bool {
    item.id == id || (flag == Flag::Watched && item.series_id == id)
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

pub const ACCOUNT_OPTIONS: [&str; 3] = ["Use this account", "Incognito", "Sign out"];

/// Settings rows after the accounts: "Add an account", then playback.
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
    pub search: Search,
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
    changes: Vec<Change>,
    /// The server that no longer knows the saved sign-in. OK on Home signs in
    /// there again.
    expired: Option<Server>,
    /// The last error of a sign-in.
    pub error: Option<String>,
}

impl Fin {
    /// Open the section: Browse when an account exists, else Connect (and look
    /// for servers right away).
    pub fn open(accounts: &Accounts) -> (Self, Vec<FinEffect>) {
        let mut f = Fin {
            stack: Vec::new(),
            home: Scan::Idle,
            tab: Tab::Home,
            pages: HashMap::new(),
            search: Search::new(),
            row: 0,
            cols: Vec::new(),
            header: true,
            header_tab: Tab::Home,
            landing: true,
            changes: Vec::new(),
            expired: None,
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
        self.search = Search::new();
        self.row = 0;
        self.cols.clear();
        self.header = true;
        self.header_tab = Tab::Home;
        self.landing = true;
        self.changes.clear();
        self.expired = None;
    }

    /// An on-screen keyboard has focus (typed characters go to it).
    pub fn text_mode(&self) -> bool {
        match self.screen() {
            Some(Screen::Address { .. } | Screen::SignIn { .. }) => true,
            Some(Screen::Browse) => {
                self.tab == Tab::Search && !self.header && !self.search.in_results
            }
            _ => false,
        }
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
            .chain(std::iter::once(Tab::Search))
            .chain(header_switch(accounts).then_some(Tab::Switch))
            .chain(std::iter::once(Tab::Account))
            .collect()
    }

    /// The open tab has something to select below the bar.
    fn has_content(&self) -> bool {
        match self.tab {
            Tab::Library(_) => self.library().is_some_and(|p| !p.items.items().is_empty()),
            // The keyboard is always there.
            Tab::Search => true,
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
            Tab::Search => self.search_again(),
            _ if self.expired.is_some() => self.sign_in_again(),
            _ if matches!(self.home, Scan::Failed(_) | Scan::Idle) => {
                self.home = Scan::Busy;
                vec![FinEffect::LoadHome]
            }
            _ => vec![],
        }
    }

    /// The page says that the sign-in has expired.
    pub fn is_expired(&self) -> bool {
        self.expired.is_some()
    }

    /// The server does not know the account in use any more. Nothing on the
    /// pages works, so Home says so. The account stays, for its settings.
    pub fn on_expired(&mut self, server: Server) {
        self.stack
            .retain(|s| !matches!(s, Screen::Series { .. } | Screen::Details(_)));
        let landing = self.landing;
        self.restart();
        self.landing = landing;
        self.home = Scan::Failed(EXPIRED.into());
        self.expired = Some(server);
    }

    fn sign_in_again(&mut self) -> Vec<FinEffect> {
        let Some(server) = self.expired.clone() else {
            return vec![];
        };
        self.error = None;
        self.stack.push(quick_connect(&server));
        vec![FinEffect::QuickConnect(server)]
    }

    /// Ask again for what is on screen and did not load.
    pub fn retry(&self) -> Vec<FinEffect> {
        if self.is_expired() {
            return vec![];
        }
        if matches!(self.home, Scan::Failed(_)) {
            return vec![FinEffect::LoadHome];
        }
        let failed = |list: &Scan<Item>| matches!(list, Scan::Failed(_));
        match self.screen() {
            Some(Screen::Browse) => match &self.tab {
                Tab::Library(id) if self.library().is_some_and(|p| failed(&p.items)) => {
                    vec![FinEffect::LoadLibrary(id.clone())]
                }
                Tab::Search if matches!(self.search.results, Scan::Failed(_)) => {
                    self.search_again()
                }
                _ => vec![],
            },
            Some(Screen::Series {
                series,
                seasons,
                season,
                episodes,
                ..
            }) => match seasons.items().get(*season) {
                None if failed(seasons) => vec![FinEffect::LoadSeasons(series.id.clone())],
                Some(at) if failed(episodes) => vec![FinEffect::LoadEpisodes {
                    series: series.id.clone(),
                    season: at.id.clone(),
                }],
                _ => vec![],
            },
            Some(Screen::Details(page)) if matches!(page.titles, Scan::Idle | Scan::Failed(_)) => {
                page.load()
            }
            _ => vec![],
        }
    }

    /// The open results, as the server has them now.
    fn search_again(&self) -> Vec<FinEffect> {
        let text = self.search.asked.clone();
        let effect = (!text.is_empty()).then_some(FinEffect::Search {
            text,
            typing: false,
        });
        effect.into_iter().collect()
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
            _ => self.open_details(item),
        }
    }

    fn open_details(&mut self, item: Item) -> Vec<FinEffect> {
        let mut page = Details {
            button: DetailAction::Play,
            item,
            about: About::default(),
            titles: Scan::Idle,
            in_titles: false,
            col: 0,
        };
        if page.is_collection() {
            page.titles = Scan::Busy;
        }
        page.button = page.actions()[0];
        let effects = page.load();
        self.stack.push(Screen::Details(Box::new(page)));
        effects
    }

    pub fn open_series(&mut self, series: Item) -> Vec<FinEffect> {
        let id = series.id.clone();
        self.stack.push(Screen::Series {
            series: Box::new(series),
            seasons: Scan::Busy,
            season: 0,
            episodes: Scan::Idle,
            area: SeriesArea::Seasons,
            index: 0,
        });
        vec![FinEffect::LoadSeasons(id.clone()), FinEffect::LoadItem(id)]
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
                            // The address stays below, for when it is wrong.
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
                    // The answer comes too late then.
                    *busy = action != Action::Back;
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
                area,
                index,
            } => {
                let ns = seasons.items().len();
                let ne = episodes.items().len();
                if action == Action::Back {
                    return self.back();
                }
                match series_area(*area, seasons) {
                    SeriesArea::Button => {
                        // The seasons do not take the focus from who was here.
                        *area = SeriesArea::Button;
                        match (action, &seasons) {
                            (Action::Down, _) if ns > 0 => *area = SeriesArea::Seasons,
                            // The press that opened the page may have been a
                            // double one.
                            (Action::Ok | Action::OkLong, Scan::Busy) => {}
                            (Action::Ok | Action::OkLong, Scan::Failed(_)) => {
                                *seasons = Scan::Busy;
                                *area = SeriesArea::Seasons;
                                return vec![FinEffect::LoadSeasons(series.id.clone())];
                            }
                            (Action::Ok | Action::OkLong, _) => {
                                let series = series.clone();
                                return self.toggle(&series, Flag::Watched);
                            }
                            _ => {}
                        }
                    }
                    SeriesArea::Seasons => match action {
                        Action::Left if *season > 0 => {
                            *season -= 1;
                            return load_season(series, seasons, *season, episodes, index);
                        }
                        Action::Right if *season + 1 < ns => {
                            *season += 1;
                            return load_season(series, seasons, *season, episodes, index);
                        }
                        Action::Ok | Action::OkLong => {
                            return load_season(series, seasons, *season, episodes, index);
                        }
                        Action::Up => *area = SeriesArea::Button,
                        Action::Down if ne > 0 => *area = SeriesArea::Episodes,
                        _ => {}
                    },
                    SeriesArea::Episodes => match action {
                        Action::Down => *index = (*index + 1).min(ne.saturating_sub(1)),
                        Action::Up if *index == 0 => *area = SeriesArea::Seasons,
                        Action::Up => *index -= 1,
                        Action::Ok if *index < ne => {
                            let it = episodes.items()[*index].clone();
                            return vec![FinEffect::Play {
                                item: Box::new(it),
                                from_start: false,
                            }];
                        }
                        Action::OkLong | Action::Options if *index < ne => {
                            let it = episodes.items()[*index].clone();
                            return self.open_details(it);
                        }
                        _ => {}
                    },
                }
                vec![]
            }
            Screen::Details(page) if page.in_titles => {
                match action {
                    Action::Back => return self.back(),
                    Action::Up => page.in_titles = false,
                    Action::Left => page.col = page.col.saturating_sub(1),
                    Action::Right => page.col = (page.col + 1).min(page.titles.items().len() - 1),
                    Action::Ok => {
                        let item = page.titles.items()[page.col].clone();
                        return self.open_item(item);
                    }
                    Action::OkLong | Action::Options => {
                        let item = page.titles.items()[page.col].clone();
                        return self.open_details(item);
                    }
                    _ => {}
                }
                vec![]
            }
            Screen::Details(page) => {
                let acts = page.actions();
                let focused = page.focused();
                let at = acts.iter().position(|a| *a == focused).unwrap_or(0);
                match action {
                    // The menu button also closes what it opened.
                    Action::Back | Action::Options => return self.back(),
                    Action::Left => page.button = acts[at.saturating_sub(1)],
                    Action::Right => page.button = acts[(at + 1).min(acts.len() - 1)],
                    Action::Down => page.in_titles = !page.titles.items().is_empty(),
                    Action::Ok | Action::OkLong if focused == DetailAction::Retry => {
                        page.titles = Scan::Busy;
                        page.button = DetailAction::Play;
                        return vec![FinEffect::LoadCollection(page.item.id.clone())];
                    }
                    Action::Ok | Action::OkLong
                        if page.is_collection() && focused == DetailAction::Play =>
                    {
                        let play = |film: &Item| FinEffect::Play {
                            item: Box::new(film.clone()),
                            from_start: false,
                        };
                        // Nothing while the films are on their way.
                        return page.next().map(play).into_iter().collect();
                    }
                    Action::Ok | Action::OkLong => {
                        let item = page.item.clone();
                        return match focused {
                            act @ (DetailAction::Play | DetailAction::FromStart) => {
                                vec![FinEffect::Play {
                                    item: Box::new(item),
                                    from_start: act == DetailAction::FromStart,
                                }]
                            }
                            DetailAction::Watched => self.toggle(&item, Flag::Watched),
                            DetailAction::Favorite => self.toggle(&item, Flag::Favorite),
                            DetailAction::Series => {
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
                            DetailAction::Episodes => self.open_series(item),
                            DetailAction::Retry => vec![],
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
        if self.tab == Tab::Search {
            return self.handle_search(action);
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
                    return self.open_details(it);
                }
            }
            Action::Ok => {
                if let Some(it) = self.focused_item() {
                    if it.playable() && rows[self.row].continues() {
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
                return self.open_details(item);
            }
            a => match crate::util::grid_move(page.index, a, GRID_COLS, list.len()) {
                Some(i) => page.index = i,
                None => self.focus_header(),
            },
        }
        vec![]
    }

    /// The keyboard, and the results below it.
    fn handle_search(&mut self, action: Action) -> Vec<FinEffect> {
        let search = &mut self.search;
        if search.in_results {
            let item = search.focused_item().cloned();
            match (action, item) {
                (Action::Back, _) => search.in_results = false,
                (Action::Ok, Some(item)) => return self.open_item(item),
                (Action::OkLong | Action::Options, Some(item)) => return self.open_details(item),
                _ => {
                    search.step(action);
                }
            }
            return vec![];
        }
        let before = search.osk.text().to_string();
        match search.osk.handle(action) {
            OskEvent::Submitted => return search.ask(false),
            OskEvent::Edge(Edge::Down) => search.in_results = !search.results.items().is_empty(),
            OskEvent::Edge(Edge::Up) => self.focus_header(),
            OskEvent::Unhandled if action == Action::Back => self.focus_header(),
            _ if search.osk.text() != before => return search.ask(true),
            _ => {}
        }
        vec![]
    }

    // --------------------------------------------------------- switches

    /// Every item that was loaded, wherever it shows.
    fn each_item(&mut self, mut visit: impl FnMut(&mut Item)) {
        if let Scan::Done(home) = &mut self.home {
            for h in home {
                let latest = h.latest.iter_mut().flat_map(|(_, items)| items);
                h.resume
                    .iter_mut()
                    .chain(&mut h.next_up)
                    .chain(latest)
                    .for_each(&mut visit);
            }
        }
        for page in self.pages.values_mut() {
            page.items.items_mut().iter_mut().for_each(&mut visit);
        }
        for row in self.search.results.items_mut() {
            row.items.iter_mut().for_each(&mut visit);
        }
        for screen in &mut self.stack {
            match screen {
                Screen::Series {
                    series,
                    seasons,
                    episodes,
                    ..
                } => {
                    visit(series);
                    seasons.items_mut().iter_mut().for_each(&mut visit);
                    episodes.items_mut().iter_mut().for_each(&mut visit);
                }
                Screen::Details(page) => {
                    visit(&mut page.item);
                    page.titles.items_mut().iter_mut().for_each(&mut visit);
                }
                _ => {}
            }
        }
    }

    /// Marking a collection marks what is in it, as far as its page is open.
    fn members(&self, id: &str, flag: Flag) -> Vec<String> {
        let pages = self.stack.iter().filter_map(|s| match s {
            Screen::Details(p) if flag == Flag::Watched && p.is_collection() => Some(p),
            _ => None,
        });
        pages
            .filter(|p| p.item.id == id)
            .flat_map(|p| p.titles.items().iter().map(|i| i.id.clone()))
            .collect()
    }

    /// Show a switch on everything it concerns.
    fn show(&mut self, id: &str, flag: Flag, on: bool) {
        let members = self.members(id, flag);
        self.each_item(|item| {
            if concerns(item, id, flag) || members.contains(&item.id) {
                item.set(flag, on);
            }
        });
    }

    /// Show the switches the server does not know about yet, on items it
    /// just sent.
    fn show_changes(&mut self) {
        for change in self.changes.clone() {
            self.show(&change.id, change.flag, change.wanted);
        }
    }

    /// Turn a switch of an item. The screen changes at once.
    fn toggle(&mut self, item: &Item, flag: Flag) -> Vec<FinEffect> {
        let (id, on) = (item.id.clone(), !item.is(flag));
        let known = |c: &&mut Change| c.id == id && c.flag == flag;
        if let Some(change) = self.changes.iter_mut().find(known) {
            // The answer to the last press is still on its way.
            change.wanted = on;
            self.change_home(|f| f.show(&id, flag, on));
            return vec![];
        }
        let mut before = HashMap::new();
        let members = self.members(&id, flag);
        self.each_item(|item| {
            if concerns(item, &id, flag) || members.contains(&item.id) {
                before.insert(item.id.clone(), item.clone());
            }
        });
        let old_focus = (self.row, self.cols.clone());
        self.change_home(|f| f.show(&id, flag, on));
        self.changes.push(Change {
            id: id.clone(),
            flag,
            wanted: on,
            asked: on,
            confirmed: None,
            before,
            focus: [old_focus, (self.row, self.cols.clone())],
        });
        vec![FinEffect::Mark { id, flag, on }]
    }

    /// The server's answer to [`FinEffect::Mark`].
    pub fn on_marked(
        &mut self,
        id: &str,
        flag: Flag,
        result: Result<(), String>,
    ) -> Vec<FinEffect> {
        let known = |c: &Change| c.id == id && c.flag == flag;
        let Some(at) = self.changes.iter().position(known) else {
            return vec![];
        };
        let change = &mut self.changes[at];
        if result.is_ok() {
            change.confirmed = Some(change.asked);
            if change.wanted != change.asked {
                // Pressed again since.
                change.asked = change.wanted;
                return vec![FinEffect::Mark {
                    id: id.into(),
                    flag,
                    on: change.wanted,
                }];
            }
        }
        let change = self.changes.remove(at);
        let mut effects = Vec::new();
        if let Err(e) = result {
            // The card comes back on Home. A page opened from it returns to it,
            // unless the focus has moved since.
            let [before, after] = change.focus;
            let returns = self.stack.len() > 1 && (self.row, &self.cols) == (after.0, &after.1);
            // The first request asked for the opposite of what it was.
            let old = change.confirmed.unwrap_or(!change.asked);
            let old_marks = change.before;
            self.change_home(|f| match change.confirmed {
                Some(on) => f.show(id, flag, on),
                None => f.each_item(|item| {
                    if let Some(old) = old_marks.get(&item.id) {
                        item.copy_mark(flag, old);
                    }
                }),
            });
            if returns {
                (self.row, self.cols) = before;
            }
            self.change_home(Self::show_changes);
            if old != change.wanted {
                effects.push(FinEffect::Toast(format!("Not saved. {e}")));
            }
        }
        // Next up and a series' own state are the server's to say, and answers
        // still on their way may be older than the switch.
        effects.extend(self.after_watching());
        effects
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

    /// Sign-in finished. On success the caller has stored the account.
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
                        // What was typed is fine when the server is not there.
                        if e == WRONG_PASSWORD {
                            osk.clear();
                        }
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
                self.change_home(|f| {
                    f.home = Scan::Done(vec![d]);
                    f.show_changes();
                });
                self.expired = None;
            }
            Err(_) if matches!(self.home, Scan::Done(_)) => {}
            Err(e) => {
                // Asked anew, and this time nobody said that it has expired.
                self.expired = None;
                self.home = Scan::Failed(e);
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
        if self.tab == Tab::Search {
            v.extend(self.search_again());
        }
        for s in &self.stack {
            match s {
                Screen::Series {
                    series,
                    seasons,
                    season,
                    ..
                } => {
                    v.push(FinEffect::LoadItem(series.id.clone()));
                    v.extend(
                        seasons
                            .items()
                            .get(*season)
                            .map(|s| FinEffect::LoadEpisodes {
                                series: series.id.clone(),
                                season: s.id.clone(),
                            }),
                    );
                }
                Screen::Details(page) => {
                    let id = &page.item.id;
                    v.push(FinEffect::LoadItem(id.clone()));
                    if page.is_collection() {
                        v.push(FinEffect::LoadCollection(id.clone()));
                    }
                }
                _ => {}
            }
        }
        v
    }

    /// Everything about one item. Its cards show the new state as well.
    pub fn on_item(&mut self, fresh: &Item, about: &About) {
        self.change_home(|f| {
            f.each_item(|item| {
                if item.id == fresh.id {
                    item.copy_mark(Flag::Watched, fresh);
                    item.copy_mark(Flag::Favorite, fresh);
                }
            });
            for s in &mut f.stack {
                match s {
                    Screen::Series { series, .. } if series.id == fresh.id => {
                        **series = fresh.clone();
                    }
                    Screen::Details(page) if page.item.id == fresh.id => {
                        page.item = fresh.clone();
                        page.about = about.clone();
                    }
                    _ => {}
                }
            }
            f.show_changes();
        });
    }

    /// Titles like the item `id`.
    pub fn on_similar(&mut self, id: &str, list: &[Item]) {
        for s in &mut self.stack {
            if let Screen::Details(page) = s
                && page.item.id == id
                && matches!(page.titles, Scan::Idle)
            {
                page.titles = Scan::Done(list.to_vec());
            }
        }
        self.show_changes();
    }

    /// The titles of a collection. Like [`Fin::on_library`].
    pub fn on_collection(&mut self, id: &str, result: Result<Vec<Item>, String>) {
        for s in &mut self.stack {
            if let Screen::Details(page) = s
                && page.item.id == id
            {
                reload_list(&mut page.titles, &mut page.col, result.clone());
                page.in_titles &= !page.titles.items().is_empty();
            }
        }
        self.show_changes();
    }

    /// What was found for `text`. Too late when something else was typed
    /// since.
    pub fn on_search(&mut self, text: &str, result: Result<Vec<Row>, String>) {
        let search = &mut self.search;
        if search.asked != text {
            return;
        }
        match result {
            Ok(rows) => search.show(rows),
            Err(_) if search.are_shown(text) => {}
            // The older results are for another text.
            Err(e) => {
                search.in_results = false;
                search.results = Scan::Failed(e);
            }
        }
        self.show_changes();
    }

    /// A library's items. When there are some already, the focus stays on its
    /// poster and an error changes nothing.
    pub fn on_library(&mut self, id: &str, result: Result<Vec<Item>, String>) {
        if let Some(page) = self.pages.get_mut(id) {
            reload_list(&mut page.items, &mut page.index, result);
        }
        self.show_changes();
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
        self.show_changes();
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
                area,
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
                if episodes.items().is_empty() && *area == SeriesArea::Episodes {
                    *area = SeriesArea::Seasons;
                }
            }
        }
        self.show_changes();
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
#[path = "fin_test.rs"]
mod tests;
