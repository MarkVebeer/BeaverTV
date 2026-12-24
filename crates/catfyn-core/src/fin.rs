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
//! Browse    the tab bar (Home, each library, Search, the account button)
//!           above the open tab's page. Home: Continue watching · Next up ·
//!           Libraries · Latest in <library>… A library: a poster grid.
//!           Search: an on-screen keyboard above rows of results. Up from the
//!           first row and Back go to the bar; Back there closes Catfyn
//! Series    watched switch · seasons row · episode list
//! Details   buttons (Resume / Play from start, watched, favorite, Go to
//!           series) · cast · More like this. A collection: Play (the next
//!           film of it), watched, favorite · its titles
//! Settings  accounts (OK = options: use, incognito, sign out), Add
//!           account, next-episode autoplay and countdown
//! ```

use crate::input::Action;
#[cfg(test)]
use crate::jellyfin::Account;
use crate::jellyfin::{About, Accounts, Backend, Flag, Item, Kind, Server};
use crate::osk::{Edge, Osk, OskEvent};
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

impl Row {
    /// Continue watching and Next up: landscape stills, and OK plays.
    pub fn continues(&self) -> bool {
        self.title == CONTINUE || self.title == NEXT_UP
    }
}

const CONTINUE: &str = "Continue watching";
const NEXT_UP: &str = "Next up";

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
    /// What is part way through. A switch on an item's page also ends that,
    /// before the server's new list is here.
    fn half_watched(&self) -> Vec<Item> {
        let begun = |i: &&Item| i.position > 0.0 || i.played_pct.is_some_and(|p| p > 0.0);
        let list: Vec<Item> = self.resume.iter().filter(begun).cloned().collect();
        one_per_series(&list)
    }

    /// Next up, without what was marked as watched since.
    fn unwatched_next(&self) -> Vec<Item> {
        let list = self.next_up.iter().filter(|i| !i.played);
        list.cloned().collect()
    }

    pub fn rows(&self) -> Vec<Row> {
        let mut v = Vec::new();
        for (title, items) in [
            (CONTINUE, self.half_watched()),
            (NEXT_UP, self.unwatched_next()),
        ] {
            if !items.is_empty() {
                v.push(Row {
                    title: title.into(),
                    items,
                    libraries: false,
                });
            }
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
        let mut v = self.half_watched();
        for i in self.unwatched_next() {
            if !v.iter().any(|x| x.id == i.id || same_series(x, &i)) {
                v.push(i);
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
        series: Box<Item>,
        seasons: Scan<Item>,
        season: usize,
        episodes: Scan<Item>,
        /// See [`series_area`].
        area: SeriesArea,
        index: usize,
    },
    Details(Box<Details>),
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

/// The search page. It stays while other tabs are open.
#[derive(Debug, Clone)]
pub struct Search {
    pub osk: Box<Osk>,
    /// What the server was asked for. Empty: nothing to look for yet.
    pub asked: String,
    /// One row for each kind of title. Older results stay until the next ones
    /// are here.
    pub results: Scan<Row>,
    /// What the results are for.
    shown: String,
    /// The results have focus, not the keyboard.
    pub in_results: bool,
    pub row: usize,
    pub cols: Vec<usize>,
}

/// Typing fewer letters than this finds too much.
const SEARCH_FROM: usize = 2;

impl Search {
    fn new() -> Self {
        Self {
            osk: Box::new(Osk::new(false, "Search")),
            asked: String::new(),
            results: Scan::Idle,
            shown: String::new(),
            in_results: false,
            row: 0,
            cols: Vec::new(),
        }
    }

    /// Column with focus in a row of results.
    pub fn col(&self, row: usize) -> usize {
        self.cols.get(row).copied().unwrap_or(0)
    }

    pub fn focused_item(&self) -> Option<&Item> {
        let row = self.results.items().get(self.row)?;
        row.items
            .get(self.col(self.row))
            .filter(|_| self.in_results)
    }

    fn are_shown(&self, text: &str) -> bool {
        self.shown == text && matches!(self.results, Scan::Done(_))
    }

    /// Look for what is typed, unless its results are here already.
    fn ask(&mut self, typing: bool) -> Vec<FinEffect> {
        let text = self.osk.text().trim().to_string();
        if text.is_empty() || (typing && text.chars().count() < SEARCH_FROM) {
            self.asked.clear();
            self.results = Scan::Idle;
            return vec![];
        }
        if typing && self.asked == text {
            return vec![];
        }
        if self.are_shown(&text) && !self.results.items().is_empty() {
            self.in_results = true;
            return vec![];
        }
        self.asked = text.clone();
        if !matches!(self.results, Scan::Done(_)) {
            self.results = Scan::Busy;
        }
        vec![FinEffect::Search { text, typing }]
    }

    /// Move the focus in the results. False when the action is not a move.
    fn step(&mut self, action: Action) -> bool {
        let rows = self.results.items();
        let last = rows
            .get(self.row)
            .map_or(0, |r| r.items.len().saturating_sub(1));
        let col = self.col(self.row);
        let col = match action {
            Action::Up if self.row == 0 => {
                self.in_results = false;
                return true;
            }
            Action::Up => {
                self.row -= 1;
                return true;
            }
            Action::Down => {
                self.row = (self.row + 1).min(rows.len().saturating_sub(1));
                return true;
            }
            Action::Left => col.saturating_sub(1),
            Action::Right => (col + 1).min(last),
            _ => return false,
        };
        self.cols.resize(rows.len(), 0);
        self.cols[self.row] = col;
        true
    }

    /// New results. The same ones again keep the focus on its poster.
    fn show(&mut self, new: Vec<Row>) {
        self.in_results &= !new.is_empty();
        if !self.are_shown(&self.asked) {
            self.shown = self.asked.clone();
            self.row = 0;
            self.cols.clear();
            self.results = Scan::Done(new);
            return;
        }
        let old = self.results.items();
        let title = old.get(self.row).map(|r| &r.title);
        let row = new.iter().position(|r| Some(&r.title) == title);
        let cols = new
            .iter()
            .map(|r| {
                let Some(i) = old.iter().position(|o| o.title == r.title) else {
                    return 0;
                };
                let id = old[i].items.get(self.col(i)).map(|x| &x.id);
                let same = r.items.iter().position(|x| Some(&x.id) == id);
                same.unwrap_or(self.col(i))
                    .min(r.items.len().saturating_sub(1))
            })
            .collect();
        self.row = row.unwrap_or(0);
        self.cols = cols;
        self.results = Scan::Done(new);
    }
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

/// The page of one title. It shows at once with what the card knew; the rest
/// follows from the server.
#[derive(Debug, Clone)]
pub struct Details {
    pub item: Item,
    pub button: DetailAction,
    pub about: About,
    /// The posters at the bottom: "More like this", or what is in a
    /// collection.
    pub titles: Scan<Item>,
    /// That row has the focus, not the buttons.
    pub in_titles: bool,
    pub col: usize,
}

impl Details {
    /// The button with focus. Another one may have gone with new data.
    pub fn focused(&self) -> DetailAction {
        let actions = self.actions();
        if actions.contains(&self.button) {
            self.button
        } else {
            actions[0]
        }
    }

    /// Everything that the card did not know.
    fn load(&self) -> Vec<FinEffect> {
        let (item, id) = (&self.item, self.item.id.clone());
        let titles = if self.is_collection() {
            FinEffect::LoadCollection(id.clone())
        } else {
            // An episode has nothing like it, its series does.
            let of = match item.kind() {
                Kind::Episode | Kind::Season if !item.series_id.is_empty() => &item.series_id,
                _ => &item.id,
            };
            let of = of.clone();
            FinEffect::LoadSimilar { id: id.clone(), of }
        };
        vec![FinEffect::LoadItem(id), titles]
    }

    pub fn is_collection(&self) -> bool {
        self.item.kind() == Kind::Collection
    }

    /// The buttons. A collection can play as soon as its films are here. The
    /// button is there before, so that the focus does not start on a switch.
    pub fn actions(&self) -> Vec<DetailAction> {
        let mut v = detail_actions(&self.item);
        if self.is_collection() {
            match &self.titles {
                Scan::Failed(_) => v.insert(0, DetailAction::Retry),
                Scan::Done(_) if self.next().is_none() => {}
                _ => v.insert(0, DetailAction::Play),
            }
        }
        v
    }

    pub fn label(&self, action: DetailAction) -> &'static str {
        match self.next() {
            Some(film) if action == DetailAction::Play => action.label(film),
            _ => action.label(&self.item),
        }
    }

    /// What Play starts in a collection: the first film not watched yet, or
    /// the first one when all of them are.
    fn next(&self) -> Option<&Item> {
        let films = || {
            let titles = self.titles.items().iter();
            titles.filter(|i| self.is_collection() && i.playable())
        };
        films().find(|i| !i.played).or_else(|| films().next())
    }
}

/// A button on a title's page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailAction {
    /// Goes on where it stopped.
    Play,
    FromStart,
    Watched,
    Favorite,
    Series,
    Episodes,
    /// A collection's titles did not load.
    Retry,
}

impl DetailAction {
    pub fn label(self, item: &Item) -> &'static str {
        match self {
            Self::Play if resumes(item) => "Resume",
            Self::Play => "Play",
            Self::FromStart => "Play from start",
            Self::Watched if item.played => "Mark as unwatched",
            Self::Watched => "Mark as watched",
            Self::Favorite if item.favorite => "Remove from favorites",
            Self::Favorite => "Favorite",
            Self::Series => "Go to series",
            Self::Episodes => "Episodes",
            Self::Retry => "Try again",
        }
    }
}

/// Far enough in to go on from there.
fn resumes(item: &Item) -> bool {
    item.position > 5.0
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

/// Details buttons for an item.
pub fn detail_actions(item: &Item) -> Vec<DetailAction> {
    let mut v = Vec::new();
    if item.playable() {
        v.push(DetailAction::Play);
        if resumes(item) {
            v.push(DetailAction::FromStart);
        }
    }
    if item.kind() == Kind::Series {
        v.push(DetailAction::Episodes);
    }
    v.extend([DetailAction::Watched, DetailAction::Favorite]);
    if matches!(item.kind(), Kind::Episode | Kind::Season) && !item.series_id.is_empty() {
        v.push(DetailAction::Series);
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
    /// Open Catfyn: Browse when an account exists, else Connect (and look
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
            Err(e) => self.home = Scan::Failed(e),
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

    /// Something half watched.
    fn begun(id: &str, kind: &str) -> Item {
        Item {
            position: 600.0,
            runtime: Some(1200.0),
            ..item(id, kind)
        }
    }

    /// What the page of `id` asks for when it opens.
    fn page_loads(id: &str, of: &str) -> Vec<FinEffect> {
        vec![
            FinEffect::LoadItem(id.into()),
            FinEffect::LoadSimilar {
                id: id.into(),
                of: of.into(),
            },
        ]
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
            assert_eq!(f.handle(open, &a), page_loads("f1", "f1"));
            assert!(matches!(f.stack.last(), Some(Screen::Details(page)) if page.item.id == "f1"));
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
        for want in [
            lib("films"),
            lib("shows"),
            Tab::Search,
            Tab::Account,
            Tab::Account,
        ] {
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
        assert!(matches!(f.screen(), Some(Screen::Details(page)) if page.item.id == "f2"));
        f.handle(Back, &a);
        assert_eq!((f.library().unwrap().index, f.header), (2, false));
        // The settings return to their button.
        press(&mut f, &a, &[Up, Right, Right, Right, Ok]);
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
        press(&mut f, &a, &[Right, Right]);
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
        press(&mut f, &a, &[Up, Right, Right, Right, Ok]);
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
        let typed = |f: &Fin| match f.screen() {
            Some(Screen::SignIn { osk, busy, .. }) => (osk.text().to_string(), *busy),
            _ => panic!("not signing in"),
        };
        // Back gives up waiting. What was typed stays, also when the server is
        // off, until it is wrong.
        f.handle(Back, &none);
        assert_eq!(typed(&f), ("pw".into(), false));
        submit(&mut f, &none);
        assert!(f.on_login(Err("Can't reach".into())).is_empty());
        assert_eq!(typed(&f), ("pw".into(), false));
        submit(&mut f, &none);
        assert!(f.on_login(Err(WRONG_PASSWORD.into())).is_empty());
        assert!(f.error.is_some() && typed(&f).0.is_empty());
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
        // A mistake in it needs no typing from the start.
        f.on_quick_code(Err("Can't reach".into()));
        f.handle(Back, &none);
        assert!(matches!(f.screen(), Some(Screen::Address { osk, .. }) if osk.text() == "nas"));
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
        // No rows: the bar has focus. After Home, the (no) libraries and Search
        // comes the switch, then the account button.
        assert_eq!((f.header, &f.header_tab), (true, &Tab::Home));
        assert_eq!(
            press(&mut f, &a, &[Right, Right, Ok]),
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
        assert_eq!(
            f.handle(Ok, &a),
            vec![
                FinEffect::LoadSeasons("s1".into()),
                FinEffect::LoadItem("s1".into())
            ]
        );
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
            resume: vec![begun("m1", "Movie"), begun("m2", "Movie")],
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
        let labels =
            |i: &Item| -> Vec<&str> { detail_actions(i).into_iter().map(|a| a.label(i)).collect() };
        let mut m = item("m", "Movie");
        assert_eq!(labels(&m), ["Play", "Mark as watched", "Favorite"]);
        m.position = 600.0;
        m.played = true;
        m.favorite = true;
        assert_eq!(
            labels(&m),
            [
                "Resume",
                "Play from start",
                "Mark as unwatched",
                "Remove from favorites"
            ]
        );
        let mut e = item("e", "Episode");
        e.series_id = "s".into();
        assert_eq!(
            labels(&e),
            ["Play", "Mark as watched", "Favorite", "Go to series"]
        );
        assert_eq!(
            labels(&item("s", "Series")),
            ["Episodes", "Mark as watched", "Favorite"]
        );
    }

    fn page(f: &Fin) -> &Details {
        match f.screen() {
            Some(Screen::Details(page)) => page,
            other => panic!("no title page: {other:?}"),
        }
    }

    fn mark(id: &str, flag: Flag, on: bool) -> FinEffect {
        FinEffect::Mark {
            id: id.into(),
            flag,
            on,
        }
    }

    /// The page of the half-watched film "half", opened from Home's Continue
    /// watching (half, other). The focus is on the watched switch. "half" is
    /// in the open library as well.
    fn on_a_page() -> (Fin, Accounts) {
        let (mut f, a) = in_films();
        f.on_library("films", Result::Ok(vec![begun("half", "Movie")]));
        f.on_home(Result::Ok(HomeData {
            resume: vec![begun("half", "Movie"), begun("other", "Movie")],
            ..home_data()
        }));
        press(&mut f, &a, &[Up, Left, Ok, Up]);
        assert_eq!(f.focused_item().unwrap().id, "half");
        assert_eq!(f.handle(Options, &a), page_loads("half", "half"));
        press(&mut f, &a, &[Right, Right]);
        assert_eq!(page(&f).focused(), DetailAction::Watched);
        (f, a)
    }

    fn continue_ids(f: &Fin) -> Vec<String> {
        let row = f.rows().into_iter().find(|r| r.title == CONTINUE);
        row.map_or(Vec::new(), |r| r.items.into_iter().map(|i| i.id).collect())
    }

    #[test]
    fn a_watched_switch_shows_everywhere_at_once() {
        let (mut f, a) = on_a_page();
        assert_eq!(f.handle(Ok, &a), [mark("half", Flag::Watched, true)]);
        assert!(page(&f).item.played);
        // Resume is gone, the focus stays on the switch.
        assert_eq!(page(&f).focused(), DetailAction::Watched);
        assert_eq!(
            detail_actions(&page(&f).item)[0].label(&page(&f).item),
            "Play"
        );
        assert_eq!(continue_ids(&f), ["other"]);
        let film = &f.pages["films"].items.items()[0];
        assert!(film.played && film.progress().is_none());
        // Old news, asked for before: the switch stays.
        f.on_item(&begun("half", "Movie"), &About::default());
        f.on_library("films", Result::Ok(vec![begun("half", "Movie")]));
        assert!(page(&f).item.played);
        assert!(f.pages["films"].items.items()[0].played);
        // Confirmed: the rest loads again.
        let again = f.on_marked("half", Flag::Watched, Result::Ok(()));
        assert_eq!(
            again,
            [FinEffect::LoadHome, FinEffect::LoadItem("half".into())]
        );
        // Its card is gone from the row, the next one has the focus.
        f.handle(Back, &a);
        assert_eq!(f.focused_item().unwrap().id, "other");
        // From now on the server's word counts.
        f.on_library("films", Result::Ok(vec![begun("half", "Movie")]));
        assert!(!f.pages["films"].items.items()[0].played);
    }

    #[test]
    fn a_switch_that_fails_goes_back() {
        let (mut f, a) = on_a_page();
        f.handle(Ok, &a);
        let effects = f.on_marked("half", Flag::Watched, Err("No network".into()));
        assert_eq!(effects[0], FinEffect::Toast("Not saved. No network".into()));
        assert!(!page(&f).item.played);
        assert_eq!(page(&f).item.position, 600.0);
        assert_eq!(f.pages["films"].items.items()[0].position, 600.0);
        assert_eq!(continue_ids(&f), ["half", "other"]);
        // Back to the card it was opened from.
        f.handle(Back, &a);
        assert_eq!(f.focused_item().unwrap().id, "half");
        // The same for a favorite.
        f.handle(Options, &a);
        press(&mut f, &a, &[Right, Right, Right, Ok]);
        assert!(page(&f).item.favorite);
        f.on_marked("half", Flag::Favorite, Err("No network".into()));
        assert!(!page(&f).item.favorite);
        assert_eq!(page(&f).item.position, 600.0);
    }

    #[test]
    fn quick_presses_end_on_the_last_one() {
        let (mut f, a) = on_a_page();
        assert_eq!(f.handle(Ok, &a), [mark("half", Flag::Watched, true)]);
        // Two more while the first is on its way: nothing to add.
        assert!(press(&mut f, &a, &[Ok, Ok]).is_empty());
        assert!(page(&f).item.played);
        // And a third one: that is asked for after the first.
        assert!(f.handle(Ok, &a).is_empty());
        assert!(!page(&f).item.played);
        assert_eq!(
            f.on_marked("half", Flag::Watched, Result::Ok(())),
            [mark("half", Flag::Watched, false)]
        );
        assert!(!page(&f).item.played);
        // It fails: what the server said yes to counts.
        let effects = f.on_marked("half", Flag::Watched, Err("No network".into()));
        assert!(matches!(&effects[0], FinEffect::Toast(_)));
        assert!(page(&f).item.played);
        // Pressed back before the first one failed: as it was, all is well.
        let (mut f, a) = on_a_page();
        press(&mut f, &a, &[Ok, Ok]);
        let effects = f.on_marked("half", Flag::Watched, Err("No network".into()));
        assert_eq!(effects[0], FinEffect::LoadHome);
        assert_eq!(page(&f).item.position, 600.0);
        // Watched and favorite do not wait for each other.
        assert_eq!(
            press(&mut f, &a, &[Ok, Right, Ok]),
            [
                mark("half", Flag::Watched, true),
                mark("half", Flag::Favorite, true)
            ]
        );
        // One that fails leaves the other alone.
        f.on_marked("half", Flag::Favorite, Result::Ok(()));
        f.on_marked("half", Flag::Watched, Err("No network".into()));
        assert!(page(&f).item.favorite && !page(&f).item.played);
    }

    #[test]
    fn another_accounts_switch_is_forgotten() {
        let (mut f, a) = on_a_page();
        f.handle(Ok, &a);
        f.on_login(Result::Ok(()));
        assert!(
            f.on_marked("half", Flag::Watched, Err("No network".into()))
                .is_empty()
        );
    }

    #[test]
    fn a_page_fills_in_and_keeps_its_button() {
        let (mut f, a) = on_a_page();
        let about = About {
            genres: vec!["Drama".into()],
            ..About::default()
        };
        // Watched on another device by now.
        let fresh = Item {
            played: true,
            overview: "New".into(),
            ..item("half", "Movie")
        };
        f.on_item(&fresh, &about);
        assert_eq!(page(&f).about, about);
        assert_eq!(page(&f).item.overview, "New");
        assert_eq!(page(&f).focused(), DetailAction::Watched);
        // An answer for another page changes nothing here.
        f.on_item(&item("n1", "Movie"), &About::default());
        assert_eq!(page(&f).about, about);
        // The first button is still a press or two away, and no further.
        press(&mut f, &a, &[Left, Left, Left]);
        assert_eq!(page(&f).focused(), DetailAction::Play);
    }

    #[test]
    fn similar_titles_open_and_return() {
        let (mut f, a) = on_a_page();
        // Nothing there yet: the buttons keep the focus.
        f.handle(Down, &a);
        assert!(!page(&f).in_titles);
        f.on_similar("other", &movies(&["x"]));
        assert!(page(&f).titles.items().is_empty());
        f.on_similar("half", &[item("a", "Movie"), item("b", "Series")]);
        press(&mut f, &a, &[Down, Right, Right]);
        assert_eq!((page(&f).in_titles, page(&f).col), (true, 1));
        f.handle(Left, &a);
        assert_eq!(f.handle(Ok, &a), page_loads("a", "a"));
        assert!(!page(&f).in_titles);
        // Watched there: its poster here shows it.
        press(&mut f, &a, &[Right, Ok, Back]);
        assert!(page(&f).titles.items()[0].played);
        assert_eq!((page(&f).in_titles, page(&f).col), (true, 0));
        // A series opens its seasons.
        press(&mut f, &a, &[Right, Ok]);
        assert!(matches!(f.screen(), Some(Screen::Series { series, .. }) if series.id == "b"));
        f.handle(Back, &a);
        assert_eq!((page(&f).in_titles, page(&f).col), (true, 1));
        // Up: the button it came from.
        f.handle(Up, &a);
        assert_eq!(page(&f).focused(), DetailAction::Watched);
        // An episode asks for titles like its series.
        let mut e = item("e", "Episode");
        e.series_id = "s".into();
        assert_eq!(f.open_details(e), page_loads("e", "s"));
    }

    fn episode(id: &str) -> Item {
        Item {
            series_id: "s".into(),
            ..begun(id, "Episode")
        }
    }

    #[test]
    fn a_series_has_a_watched_switch_above_its_seasons() {
        let (mut f, a) = at_home();
        f.open_series(item("s", "Series"));
        let area = |f: &Fin| match f.screen() {
            Some(Screen::Series { area, seasons, .. }) => series_area(*area, seasons),
            _ => panic!("no series"),
        };
        // It loads: the button shows the focus, but a double OK on the card
        // that led here does not mark a whole series.
        assert_eq!(area(&f), SeriesArea::Button);
        f.on_seasons("s", Err("No network".into()));
        assert_eq!(area(&f), SeriesArea::Button);
        assert_eq!(f.handle(Ok, &a), [FinEffect::LoadSeasons("s".into())]);
        f.on_seasons("s", Result::Ok(vec![item("s1", "Season")]));
        assert_eq!(area(&f), SeriesArea::Seasons);
        f.on_episodes("s1", Result::Ok(vec![episode("e1"), episode("e2")]));
        // Up from the episodes, one press at a time.
        press(&mut f, &a, &[Down, Down]);
        assert_eq!(area(&f), SeriesArea::Episodes);
        for want in [
            SeriesArea::Episodes,
            SeriesArea::Seasons,
            SeriesArea::Button,
            SeriesArea::Button,
        ] {
            f.handle(Up, &a);
            assert_eq!(area(&f), want);
        }
        assert_eq!(f.handle(Ok, &a), [mark("s", Flag::Watched, true)]);
        let played = |f: &Fin| match f.screen() {
            Some(Screen::Series {
                series, episodes, ..
            }) => (series.played, episodes.items().iter().all(|e| e.played)),
            _ => panic!("no series"),
        };
        assert_eq!(played(&f), (true, true));
        assert_eq!(
            f.on_marked("s", Flag::Watched, Result::Ok(())),
            [
                FinEffect::LoadHome,
                FinEffect::LoadItem("s".into()),
                FinEffect::LoadEpisodes {
                    series: "s".into(),
                    season: "s1".into()
                }
            ]
        );
        // And one that fails.
        f.handle(Ok, &a);
        assert_eq!(played(&f), (false, false));
        f.on_marked("s", Flag::Watched, Err("No network".into()));
        assert_eq!(played(&f), (true, true));
        f.handle(Down, &a);
        assert_eq!(area(&f), SeriesArea::Seasons);
    }

    #[test]
    fn ok_does_not_mark_a_series_while_it_loads() {
        let (mut f, a) = at_home();
        f.open_series(item("s", "Series"));
        assert!(press(&mut f, &a, &[Ok, Down]).is_empty());
        // Without any seasons the switch is what is left.
        f.on_seasons("s", Result::Ok(vec![]));
        assert_eq!(f.handle(Ok, &a), [mark("s", Flag::Watched, true)]);
        assert!(f.handle(Back, &a).is_empty());
        assert_eq!(f.focused_item().unwrap().id, "n1");
    }

    #[test]
    fn only_continue_watching_and_next_up_play_right_away() {
        let (mut f, a) = at_home();
        // Without them, "Latest in films" is the second row.
        f.on_home(Result::Ok(HomeData {
            next_up: vec![],
            ..home_data()
        }));
        f.handle(Down, &a);
        assert_eq!(f.handle(Ok, &a), page_loads("m1", "m1"));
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
        press(&mut f, &a, &[Right, Right, Ok]);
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
        press(&mut f, &a, &[Right, Right, Ok]);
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
        assert_eq!((f.header, &f.header_tab), (true, &Tab::Search));
    }

    #[test]
    fn an_expired_sign_in_is_renewed_on_the_same_server() {
        let (mut f, a) = at_home();
        let den = Server {
            id: String::new(),
            name: "Den".into(),
            address: "http://10.0.0.5:8096".into(),
        };
        f.open_details(item("m1", "Movie"));
        f.on_expired(den.clone());
        assert!(matches!(f.stack.as_slice(), [Screen::Browse]));
        assert!(matches!(&f.home, Scan::Failed(e) if e == EXPIRED) && f.header);
        // Asking again and again would only look like an attack.
        assert!(f.retry().is_empty());
        for _ in 0..2 {
            assert_eq!(f.handle(Ok, &a), vec![FinEffect::QuickConnect(den.clone())]);
            f.handle(Back, &a);
            assert!(matches!(f.stack.as_slice(), [Screen::Browse]));
        }
        f.handle(Ok, &a);
        assert_eq!(f.on_login(Result::Ok(())), vec![FinEffect::LoadHome]);
        assert!(!f.is_expired());
    }

    #[test]
    fn what_did_not_load_is_asked_for_again() {
        let (mut f, _) = in_films();
        assert!(f.retry().is_empty());
        f.pages.values_mut().next().unwrap().items = Scan::Failed("off".into());
        assert!(matches!(f.retry()[..], [FinEffect::LoadLibrary(_)]));
        f.open_series(item("s1", "Series"));
        assert!(f.retry().is_empty());
        f.on_seasons("s1", Err("off".into()));
        assert_eq!(f.retry(), vec![FinEffect::LoadSeasons("s1".into())]);
        f.on_seasons("s1", Result::Ok(vec![item("se1", "Season")]));
        f.on_episodes("se1", Err("off".into()));
        assert!(
            matches!(&f.retry()[..], [FinEffect::LoadEpisodes { season, .. }] if season == "se1")
        );
        // A page that opened with what the card knew gets the rest later.
        let eff = f.open_details(item("m1", "Movie"));
        assert_eq!(f.retry(), eff);
        f.on_similar("m1", &[]);
        assert!(f.retry().is_empty());
    }

    #[test]
    fn home_continue_items_merge() {
        let d = HomeData {
            resume: vec![begun("a", "Movie")],
            next_up: vec![item("a", "Movie"), item("b", "Episode")],
            ..Default::default()
        };
        let ids: Vec<String> = d.continue_items().into_iter().map(|i| i.id).collect();
        assert_eq!(ids, ["a", "b"]);
        // One entry per series: the most recent episode stays, the other
        // half-watched ones of the same show go; Next up's episode of that
        // show is a duplicate too.
        let ep = |id: &str, series: &str| {
            let mut e = begun(id, "Episode");
            e.series_id = series.into();
            e
        };
        let d = HomeData {
            resume: vec![
                ep("s1e3", "show1"),
                begun("film", "Movie"),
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
        let item = |id: &str| begun(id, "Movie");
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

    /// A collection opened from the films: c1 and c3 watched, a series last.
    fn on_a_collection() -> (Fin, Accounts) {
        let (mut f, a) = in_films();
        let mut films = movies(&["f0"]);
        films.push(item("box", "BoxSet"));
        f.on_library("films", Result::Ok(films));
        assert_eq!(
            press(&mut f, &a, &[Right, Ok]),
            [
                FinEffect::LoadItem("box".into()),
                FinEffect::LoadCollection("box".into())
            ]
        );
        (f, a)
    }

    fn in_the_box() -> Vec<Item> {
        let mut list = movies(&["c1", "c2", "c3"]);
        list[0].played = true;
        list[2].played = true;
        list.push(item("s", "Series"));
        list
    }

    fn plays(effects: &[FinEffect]) -> &str {
        match effects {
            [
                FinEffect::Play {
                    item,
                    from_start: false,
                },
            ] => &item.id,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_collection_plays_its_next_film() {
        let (mut f, a) = on_a_collection();
        // Before its films are here: no switch under a second press.
        assert_eq!(page(&f).focused(), DetailAction::Play);
        assert!(f.handle(Ok, &a).is_empty());
        f.on_collection("box", Result::Ok(in_the_box()));
        assert_eq!(plays(&f.handle(Ok, &a)), "c2");
        // The label is about that film.
        let mut list = in_the_box();
        list[1].position = 600.0;
        f.on_collection("box", Result::Ok(list.clone()));
        assert_eq!(page(&f).label(DetailAction::Play), "Resume");
        // All watched: from the first one.
        list.iter_mut().for_each(|i| i.set(Flag::Watched, true));
        f.on_collection("box", Result::Ok(list));
        assert_eq!(plays(&f.handle(Ok, &a)), "c1");
        // Only series: nothing to play.
        f.on_collection("box", Result::Ok(vec![item("s", "Series")]));
        assert_eq!(page(&f).actions()[0], DetailAction::Watched);
    }

    #[test]
    fn a_collections_titles_open_and_return() {
        let (mut f, a) = on_a_collection();
        f.on_collection("box", Result::Ok(in_the_box()));
        assert_eq!(
            press(&mut f, &a, &[Down, Right, Ok]),
            page_loads("c2", "c2")
        );
        f.handle(Back, &a);
        assert_eq!((page(&f).in_titles, page(&f).col), (true, 1));
        // Watching reloads it, and the focus stays on its poster.
        assert!(
            f.after_watching()
                .contains(&FinEffect::LoadCollection("box".into()))
        );
        f.on_collection("box", Result::Ok(in_the_box()[1..].to_vec()));
        assert_eq!((page(&f).in_titles, page(&f).col), (true, 0));
        press(&mut f, &a, &[Right, Right, Ok]);
        assert!(matches!(f.screen(), Some(Screen::Series { series, .. }) if series.id == "s"));
        press(&mut f, &a, &[Back, Back]);
        assert_eq!((f.library().unwrap().index, f.header), (1, false));
    }

    #[test]
    fn a_collection_that_does_not_load_can_be_tried_again() {
        let (mut f, a) = on_a_collection();
        f.on_collection("box", Err("Can't reach the server".into()));
        assert_eq!(page(&f).focused(), DetailAction::Retry);
        assert_eq!(f.handle(Ok, &a), [FinEffect::LoadCollection("box".into())]);
        assert_eq!(page(&f).focused(), DetailAction::Play);
    }

    #[test]
    fn marking_a_collection_marks_its_films() {
        let (mut f, a) = on_a_collection();
        f.on_collection("box", Result::Ok(in_the_box()));
        let played = |f: &Fin| {
            let titles = page(f).titles.items().iter();
            titles.map(|i| i.played).collect::<Vec<_>>()
        };
        assert_eq!(
            press(&mut f, &a, &[Right, Ok]),
            [mark("box", Flag::Watched, true)]
        );
        assert!(page(&f).item.played);
        assert_eq!(played(&f), [true; 4]);
        f.on_marked("box", Flag::Watched, Err("No connection".into()));
        assert!(!page(&f).item.played);
        assert_eq!(played(&f), [true, false, true, false]);
        // A favorite collection says nothing about its films.
        press(&mut f, &a, &[Right, Ok]);
        assert!(page(&f).item.favorite && !page(&f).titles.items()[0].favorite);
    }

    fn found(rows: &[(&str, &[&str])]) -> Vec<Row> {
        rows.iter()
            .map(|(title, ids)| Row {
                title: (*title).into(),
                items: movies(ids),
                libraries: false,
            })
            .collect()
    }

    fn search(text: &str, typing: bool) -> FinEffect {
        FinEffect::Search {
            text: text.into(),
            typing,
        }
    }

    /// The search page with "ab" typed, from `at_home`.
    fn in_search() -> (Fin, Accounts) {
        let (mut f, a) = at_home();
        assert!(press(&mut f, &a, &[Up, Right, Right, Right, Ok]).is_empty());
        assert!(f.tab == Tab::Search && f.text_mode());
        assert_eq!(type_text(&mut f, &a, "ab"), [search("ab", true)]);
        (f, a)
    }

    /// Down until the keyboard is left.
    fn to_results(f: &mut Fin, a: &Accounts) {
        for _ in 0..8 {
            if !f.search.in_results {
                f.handle(Down, a);
            }
        }
    }

    #[test]
    fn search_shows_only_the_answer_to_what_is_typed() {
        let (mut f, a) = in_search();
        assert!(matches!(f.search.results, Scan::Busy));
        assert_eq!(type_text(&mut f, &a, "c"), [search("abc", true)]);
        f.on_search("ab", Result::Ok(found(&[("Films", &["old"])])));
        assert!(f.search.results.items().is_empty(), "an answer too late");
        f.on_search("abc", Result::Ok(found(&[("Films", &["x", "y"])])));
        assert_eq!(f.search.results.items().len(), 1);
        // Too short to look for.
        assert!(press(&mut f, &a, &[Erase, Erase]).len() == 1);
        assert!(matches!(f.search.results, Scan::Idle));
        assert!(
            f.after_watching()
                .iter()
                .all(|e| !matches!(e, FinEffect::Search { .. }))
        );
    }

    #[test]
    fn search_results_open_and_return() {
        let (mut f, a) = in_search();
        // Nothing to go to yet: the keyboard keeps the focus.
        to_results(&mut f, &a);
        assert!(!f.search.in_results && !f.header);
        let rows = found(&[("Films", &["x", "y"]), ("Episodes", &["e"])]);
        f.on_search("ab", Result::Ok(rows.clone()));
        to_results(&mut f, &a);
        assert!(f.search.in_results && !f.text_mode());
        assert_eq!(press(&mut f, &a, &[Right, Right, Ok]), page_loads("y", "y"));
        f.handle(Back, &a);
        assert_eq!(f.search.focused_item().unwrap().id, "y");
        // The same results again, or an error, change nothing.
        assert!(f.after_watching().contains(&search("ab", false)));
        f.on_search("ab", Result::Ok(rows));
        f.on_search("ab", Err("No connection".into()));
        assert_eq!(f.search.focused_item().unwrap().id, "y");
        press(&mut f, &a, &[Down, Down]);
        assert_eq!(f.search.focused_item().unwrap().id, "e");
        press(&mut f, &a, &[Up]);
        assert_eq!(f.search.focused_item().unwrap().id, "y");
        // Back: the keyboard, the bar, out. The text stays.
        press(&mut f, &a, &[Back]);
        assert!(!f.search.in_results && !f.header);
        press(&mut f, &a, &[Back]);
        assert_eq!((f.header, &f.header_tab), (true, &Tab::Search));
        press(&mut f, &a, &[Left, Ok, Up, Right, Ok]);
        assert_eq!(f.search.osk.text(), "ab");
        press(&mut f, &a, &[Back]);
        assert_eq!(f.handle(Back, &a), [FinEffect::Close]);
    }

    #[test]
    fn new_results_start_at_the_first_one() {
        let (mut f, a) = in_search();
        f.on_search("ab", Result::Ok(found(&[("Films", &["x", "y"])])));
        to_results(&mut f, &a);
        press(&mut f, &a, &[Right, Back]);
        type_text(&mut f, &a, "c");
        f.on_search("abc", Result::Ok(found(&[("Films", &["w", "y"])])));
        to_results(&mut f, &a);
        assert_eq!(f.search.focused_item().unwrap().id, "w");
        // A failed search says so.
        press(&mut f, &a, &[Back]);
        type_text(&mut f, &a, "d");
        f.on_search("abcd", Err("No connection".into()));
        assert!(matches!(f.search.results, Scan::Failed(_)));
    }
}
