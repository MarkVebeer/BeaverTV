//! The YouTube screens and how to move in them, as a pure state machine:
//! input goes to [`Tube::handle`], which returns [`Effect`]s. The app performs
//! them (requests, playback) and answers with the `on_*` methods. Drawing is
//! in the app's `youtube/screens.rs`.
//!
//! ```text
//! Browse     tabs: Home · Subscriptions · History · Playlists · Channels
//!            · Search, rows of tiles under them (Up from the first row:
//!            the tabs, then the account button = Settings)
//! Page       a channel or a playlist, rows of tiles
//! Search     keyboard and suggestions, then result rows
//! Menu       a video's options: Play, Start over, Go to channel,
//!            Like / Dislike, Subscribe, Watch later
//! SignIn     the code to enter at google.com/device
//! TvCode     the code for the phone's "Link with TV code" (phone remote)
//! Settings   accounts, quality, playback, SponsorBlock
//! ```

use crate::account::SIGNED_OUT;
use crate::input::Action;
use crate::osk::{Edge, Osk, OskEvent};
use crate::scan::Scan;
use crate::settings::{SettingRow, setting_groups, setting_rows};
use crate::youtube::{Details, Kind, Page, Rating, Shelf, Tile, feeds};

/// The tabs, in order. Signed out, only Home (what is popular) and Search
/// work. The others ask to sign in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Home,
    Subscriptions,
    History,
    Playlists,
    Channels,
    Search,
}

impl Section {
    pub const ALL: [Section; 6] = [
        Section::Home,
        Section::Subscriptions,
        Section::History,
        Section::Playlists,
        Section::Channels,
        Section::Search,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Subscriptions => "Subscriptions",
            Self::History => "History",
            Self::Playlists => "Playlists",
            Self::Channels => "Channels",
            Self::Search => "Search",
        }
    }

    pub fn browse_id(self) -> Option<&'static str> {
        match self {
            Self::Home => Some(feeds::HOME),
            Self::Subscriptions => Some(feeds::SUBSCRIPTIONS),
            Self::History => Some(feeds::HISTORY),
            Self::Playlists => Some(feeds::LIBRARY),
            Self::Channels => Some(feeds::CHANNELS),
            Self::Search => None,
        }
    }

    pub fn needs_sign_in(self) -> bool {
        !matches!(self, Self::Home | Self::Search | Self::History)
    }
}

/// What the video menu offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuItem {
    Play,
    StartOver,
    Channel,
    Like,
    Dislike,
    Subscribe,
    WatchLater,
}

impl MenuItem {
    pub fn label(self, subscribed: bool) -> &'static str {
        match self {
            Self::Play => "Play",
            Self::StartOver => "Start over",
            Self::Channel => "Go to channel",
            Self::Like => "Like",
            Self::Dislike => "Dislike",
            Self::Subscribe if subscribed => "Unsubscribe",
            Self::Subscribe => "Subscribe",
            Self::WatchLater => "Save to Watch later",
        }
    }
}

/// The menu's entries for a video (signed in or not; resumable or not).
pub fn menu_items(signed_in: bool, resumable: bool) -> Vec<MenuItem> {
    let mut v = vec![MenuItem::Play];
    if resumable {
        v.push(MenuItem::StartOver);
    }
    v.push(MenuItem::Channel);
    if signed_in {
        v.extend([
            MenuItem::Like,
            MenuItem::Dislike,
            MenuItem::Subscribe,
            MenuItem::WatchLater,
        ]);
    }
    v
}

#[derive(Debug, Clone)]
pub enum Screen {
    Browse,
    /// A channel or playlist (browse id `UC…` / `VL…`).
    Page {
        browse_id: String,
        page: Scan<Page>,
        row: usize,
        cols: Vec<usize>,
    },
    Search {
        osk: Box<Osk>,
        suggestions: Vec<String>,
        /// Focus in the suggestion list (`None`: the keyboard).
        suggestion: Option<usize>,
        /// The results as they are shown ([`search_layout`]).
        results: Scan<Page>,
        /// Every result so far, in YouTube's order (more are added as
        /// you scroll down), and the token for the next ones.
        found: Vec<Tile>,
        more: Option<String>,
        /// More results are on their way.
        loading_more: bool,
        /// Results have focus (the keyboard is put away).
        in_results: bool,
        row: usize,
        cols: Vec<usize>,
    },
    Menu {
        tile: Tile,
        details: Scan<Details>,
        index: usize,
    },
    SignIn {
        code: Scan<(String, String)>,
    },
    /// The 12-digit code (shown "123 456 789 012").
    TvCode {
        code: Scan<String>,
    },
    Settings {
        /// The focused row (in `setting_rows`); its group is the one shown.
        index: usize,
        /// Focus is on the list of groups (else on the group's rows).
        groups: bool,
        /// The account in the focused row asks if it should really sign out.
        asks: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Load(String),
    /// Get other recommendations for Home. Answer with `on_refreshed`.
    Refresh,
    /// More rows of a page.
    LoadMore {
        browse_id: String,
        token: String,
    },
    Search(String),
    /// The next results of the search on screen.
    SearchMore(String),
    Suggest(String),
    Details(String),
    Play {
        tile: Box<Tile>,
        from_start: bool,
    },
    SignInStart,
    SignInStop,
    /// Fetch a code for the phone's "Link with TV code".
    TvCode,
    SwitchAccount(usize),
    SignOut(usize),
    Rate(String, Rating),
    Subscribe {
        channel_id: String,
        on: bool,
    },
    WatchLater(String),
    /// A setting row changed by `delta` (−1, +1; OK = +1).
    Setting(SettingRow, i32),
    Close,
    Toast(String),
}

/// What the app knows that the screens need.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ctx {
    pub signed_in: bool,
    pub accounts: usize,
    pub sponsorblock: bool,
}

#[derive(Debug, Clone)]
pub struct Tube {
    pub stack: Vec<Screen>,
    pub section: Section,
    /// Each tab's page (by browse id).
    pub pages: std::collections::HashMap<String, Scan<Page>>,
    /// Browse focus: row and each row's column; or the tab bar.
    pub row: usize,
    pub cols: Vec<usize>,
    pub header: bool,
    /// Which pill has focus in the header: a tab, or `ALL.len()` = account.
    pub header_index: usize,
    /// The top bar's focus is on Home's Refresh button, left of the tabs.
    pub on_refresh: bool,
    /// New recommendations are on their way.
    pub refreshing: bool,
    pub error: Option<String>,
    /// What was searched lately, newest first: shown in Search while the
    /// box is empty.
    pub recent: Vec<String>,
}

/// How many recent searches are kept.
pub const RECENT_SEARCHES: usize = 20;

impl Tube {
    /// A search was made: it goes to the top of the recent ones.
    pub fn remember_search(&mut self, q: &str) {
        let q = q.trim();
        if q.is_empty() {
            return;
        }
        self.recent.retain(|r| !r.eq_ignore_ascii_case(q));
        self.recent.insert(0, q.to_string());
        self.recent.truncate(RECENT_SEARCHES);
    }

    pub fn open(ctx: Ctx) -> (Self, Vec<Effect>) {
        let mut t = Tube {
            stack: vec![Screen::Browse],
            section: Section::Home,
            pages: Default::default(),
            row: 0,
            cols: Vec::new(),
            header: false,
            header_index: 0,
            on_refresh: false,
            refreshing: false,
            error: None,
            recent: Vec::new(),
        };
        // Signed out, Home is nearly empty on YouTube's TV app: start in
        // Search's place on Home with its results instead.
        let eff = t.select(Section::Home, ctx);
        (t, eff)
    }

    pub fn screen(&self) -> Option<&Screen> {
        self.stack.last()
    }

    /// Typing goes to a keyboard.
    pub fn text_mode(&self) -> bool {
        matches!(
            self.stack.last(),
            Some(Screen::Search {
                in_results: false,
                suggestion: None,
                ..
            })
        )
    }

    /// The keyboard on the screen, while it has the focus.
    pub fn keyboard(&mut self) -> Option<&mut Osk> {
        if self.header || !self.text_mode() {
            return None;
        }
        match self.stack.last_mut() {
            Some(Screen::Search { osk, .. }) => Some(osk),
            _ => None,
        }
    }

    /// The page the Browse screen shows.
    pub fn current(&self) -> Option<&Scan<Page>> {
        self.section.browse_id().and_then(|b| self.pages.get(b))
    }

    fn select(&mut self, s: Section, ctx: Ctx) -> Vec<Effect> {
        self.section = s;
        self.row = 0;
        self.cols.clear();
        self.error = None;
        if s == Section::Search {
            // The keyboard has focus, not the top bar.
            self.header = false;
            self.stack.push(search_screen());
            if let Some(Screen::Search { suggestions, .. }) = self.stack.last_mut() {
                *suggestions = self.recent.clone();
            }
            return vec![];
        }
        if s.needs_sign_in() && !ctx.signed_in {
            self.header = true;
            return vec![];
        }
        let id = s.browse_id().unwrap_or_default().to_string();
        match self.pages.get(&id) {
            // Watching elsewhere changes it. What is there shows meanwhile.
            Some(Scan::Done(_)) if s == Section::History => vec![Effect::Load(id)],
            Some(Scan::Done(_)) | Some(Scan::Busy) => vec![],
            _ => {
                self.pages.insert(id.clone(), Scan::Busy);
                vec![Effect::Load(id)]
            }
        }
    }

    /// Reload the current tab (after signing in or out, after playback).
    pub fn reload(&mut self, ctx: Ctx) -> Vec<Effect> {
        if let Some(id) = self.section.browse_id() {
            self.pages.remove(id);
        }
        let s = self.section;
        if s == Section::Search {
            return vec![];
        }
        self.select(s, ctx)
    }

    /// Forget every tab (the account changed).
    pub fn reset(&mut self, ctx: Ctx) -> Vec<Effect> {
        self.refreshing = false;
        self.pages.clear();
        self.stack.truncate(1);
        let s = self.section;
        self.select(
            if s == Section::Search {
                Section::Home
            } else {
                s
            },
            ctx,
        )
    }

    /// The Browse tab on screen has rows of videos.
    fn has_rows(&self) -> bool {
        self.current()
            .and_then(|p| p.items().first())
            .is_some_and(|p| !p.shelves.is_empty())
    }

    /// Focus on the current tab's pill in the top bar.
    fn focus_header(&mut self) {
        self.header = true;
        self.on_refresh = false;
        self.header_index = Section::ALL
            .iter()
            .position(|s| *s == self.section)
            .unwrap_or(0);
    }

    fn back(&mut self) -> Vec<Effect> {
        if self.stack.len() > 1 {
            let leaving_sign_in = matches!(self.stack.last(), Some(Screen::SignIn { .. }));
            self.stack.pop();
            self.error = None;
            if matches!(self.stack.last(), Some(Screen::Browse)) && self.section == Section::Search
            {
                self.section = Section::Home;
            }
            return if leaving_sign_in {
                vec![Effect::SignInStop]
            } else {
                vec![]
            };
        }
        if self.header {
            return vec![Effect::Close];
        }
        // Back on a row: up to the tabs first, then out.
        self.focus_header();
        vec![]
    }

    /// Open a tile: videos play, channels and playlists open their page.
    fn open_tile(&mut self, tile: Tile) -> Vec<Effect> {
        if tile.playable() {
            return vec![Effect::Play {
                tile: Box::new(tile),
                from_start: false,
            }];
        }
        match tile.browse_id() {
            Some(id) => self.open_page(id),
            None => vec![],
        }
    }

    pub fn open_page(&mut self, browse_id: String) -> Vec<Effect> {
        self.stack.push(Screen::Page {
            browse_id: browse_id.clone(),
            page: Scan::Busy,
            row: 0,
            cols: Vec::new(),
        });
        vec![Effect::Load(browse_id)]
    }

    /// Only a video has a menu. A channel or playlist opens.
    fn open_menu(&mut self, tile: Tile) -> Vec<Effect> {
        if !tile.playable() {
            return self.open_tile(tile);
        }
        let id = tile.id.clone();
        self.stack.push(Screen::Menu {
            tile,
            details: Scan::Busy,
            index: 0,
        });
        vec![Effect::Details(id)]
    }

    pub fn sign_in(&mut self) -> Vec<Effect> {
        self.error = None;
        self.stack.push(Screen::SignIn { code: Scan::Busy });
        vec![Effect::SignInStart]
    }

    pub fn handle(
        &mut self,
        action: Action,
        ctx: Ctx,
        resumable: &dyn Fn(&str) -> bool,
    ) -> Vec<Effect> {
        // The top bar over Search (Up from the search field).
        if self.header && matches!(self.stack.last(), Some(Screen::Search { .. })) {
            return self.handle_search_header(action, ctx);
        }
        let recent = self.recent.clone();
        let Some(screen) = self.stack.last_mut() else {
            return vec![Effect::Close];
        };
        match screen {
            Screen::Browse => self.handle_browse(action, ctx),
            Screen::Page {
                page,
                row,
                cols,
                browse_id,
            } => {
                let pg = page.items().first().cloned();
                let id = browse_id.clone();
                match action {
                    Action::Back => self.back(),
                    Action::Ok if signed_out(Some(page)) => self.sign_in(),
                    Action::Ok if matches!(page, Scan::Failed(_)) => {
                        *page = Scan::Busy;
                        vec![Effect::Load(id)]
                    }
                    a => {
                        let Some(p) = pg else { return vec![] };
                        match rows_move(&p, row, cols, a) {
                            RowMove::Open(t) => self.open_tile(t),
                            RowMove::Menu(t) => self.open_menu(t),
                            RowMove::More(tok) => vec![Effect::LoadMore {
                                browse_id: id,
                                token: tok,
                            }],
                            RowMove::Up | RowMove::None => vec![],
                        }
                    }
                }
            }
            Screen::Search {
                osk,
                suggestions,
                suggestion,
                results,
                loading_more,
                in_results,
                row,
                cols,
                ..
            } => {
                if *in_results {
                    let Some(p) = results.items().first().cloned() else {
                        *in_results = false;
                        return vec![];
                    };
                    if action == Action::Back {
                        *in_results = false;
                        return vec![];
                    }
                    // Up and down the grid of videos, the column stays.
                    let from = (*row, cols.get(*row).copied().unwrap_or(0));
                    let mv = rows_move(&p, row, cols, action);
                    let grid =
                        |r: usize| p.shelves.get(r).is_some_and(|sh| sh.title != CHANNELS_ROW);
                    if *row != from.0 && grid(*row) && grid(from.0) {
                        let len = p.shelves[*row].tiles.len();
                        cols[*row] = from.1.min(len.saturating_sub(1));
                    }
                    return match mv {
                        RowMove::Open(t) => self.open_tile(t),
                        RowMove::Menu(t) => self.open_menu(t),
                        RowMove::Up => {
                            if let Some(Screen::Search { in_results, .. }) = self.stack.last_mut() {
                                *in_results = false;
                            }
                            vec![]
                        }
                        RowMove::More(t) if !*loading_more => {
                            *loading_more = true;
                            vec![Effect::SearchMore(t)]
                        }
                        RowMove::More(_) | RowMove::None => vec![],
                    };
                }
                if let Some(i) = *suggestion {
                    match action {
                        Action::Up if i == 0 => *suggestion = None,
                        Action::Up => *suggestion = Some(i - 1),
                        Action::Down if i + 1 < suggestions.len().min(SUGGESTIONS) => {
                            *suggestion = Some(i + 1);
                        }
                        Action::Down if !results.items().is_empty() => {
                            *suggestion = None;
                            *in_results = true;
                        }
                        Action::Left | Action::Back => *suggestion = None,
                        Action::Ok | Action::OkLong => {
                            let Some(q) = suggestions.get(i).cloned() else {
                                return vec![];
                            };
                            osk.set_text(&q);
                            *suggestion = None;
                            *results = Scan::Busy;
                            *row = 0;
                            cols.clear();
                            *loading_more = false;
                            return vec![Effect::Search(q)];
                        }
                        _ => {}
                    }
                    return vec![];
                }
                let before = osk.text().to_string();
                let edge = osk.handle(action);
                // Up from the search field: the top bar.
                if edge == OskEvent::Edge(Edge::Up) {
                    self.header = true;
                    self.header_index = search_tab();
                    return vec![];
                }
                // Right off the keyboard: the suggestions; Down off it:
                // the results.
                match edge {
                    OskEvent::Edge(Edge::Right) if !suggestions.is_empty() => {
                        *suggestion = Some(0);
                        return vec![];
                    }
                    OskEvent::Edge(Edge::Down) if !results.items().is_empty() => {
                        *in_results = true;
                        return vec![];
                    }
                    _ => {}
                }
                match edge {
                    OskEvent::Submitted => {
                        let q = osk.text().trim().to_string();
                        if q.is_empty() {
                            return vec![];
                        }
                        *results = Scan::Busy;
                        *row = 0;
                        cols.clear();
                        *loading_more = false;
                        vec![Effect::Search(q)]
                    }
                    OskEvent::Unhandled if action == Action::Back => self.back(),
                    _ => {
                        let now = osk.text().to_string();
                        if now != before && now.trim().len() >= 2 {
                            vec![Effect::Suggest(now)]
                        } else {
                            if now.trim().is_empty() {
                                *suggestions = recent;
                            } else if now.trim().len() < 2 {
                                suggestions.clear();
                            }
                            vec![]
                        }
                    }
                }
            }
            Screen::Menu {
                tile,
                details,
                index,
            } => {
                let subscribed = details.items().first().is_some_and(|d| d.subscribed);
                let items = menu_items(ctx.signed_in, resumable(&tile.id));
                match action {
                    // The menu button also closes what it opened.
                    Action::Back | Action::Options => self.back(),
                    Action::Up => {
                        *index = index.saturating_sub(1);
                        vec![]
                    }
                    Action::Down => {
                        *index = (*index + 1).min(items.len().saturating_sub(1));
                        vec![]
                    }
                    Action::Ok | Action::OkLong => {
                        let tile = tile.clone();
                        let channel = details
                            .items()
                            .first()
                            .map(|d| d.channel_id.clone())
                            .filter(|c| !c.is_empty())
                            .unwrap_or_else(|| tile.channel_id.clone());
                        let item = items.get(*index).copied();
                        self.stack.pop();
                        match item {
                            Some(MenuItem::Play) => vec![Effect::Play {
                                tile: Box::new(tile),
                                from_start: false,
                            }],
                            Some(MenuItem::StartOver) => vec![Effect::Play {
                                tile: Box::new(tile),
                                from_start: true,
                            }],
                            Some(MenuItem::Channel) if !channel.is_empty() => {
                                self.open_page(channel)
                            }
                            Some(MenuItem::Channel) => {
                                vec![Effect::Toast("No channel for this one".into())]
                            }
                            Some(MenuItem::Like) => vec![Effect::Rate(tile.id, Rating::Like)],
                            Some(MenuItem::Dislike) => vec![Effect::Rate(tile.id, Rating::Dislike)],
                            Some(MenuItem::Subscribe) if !channel.is_empty() => {
                                vec![Effect::Subscribe {
                                    channel_id: channel,
                                    on: !subscribed,
                                }]
                            }
                            Some(MenuItem::WatchLater) => vec![Effect::WatchLater(tile.id)],
                            _ => vec![],
                        }
                    }
                    _ => vec![],
                }
            }
            Screen::TvCode { code } => match action {
                Action::Back => self.back(),
                Action::Ok => {
                    *code = Scan::Busy;
                    vec![Effect::TvCode]
                }
                _ => vec![],
            },
            Screen::SignIn { code } => match action {
                Action::Back => self.back(),
                Action::Ok if matches!(code, Scan::Failed(_)) => {
                    *code = Scan::Busy;
                    self.error = None;
                    vec![Effect::SignInStop, Effect::SignInStart]
                }
                _ => vec![],
            },
            Screen::Settings {
                index,
                groups,
                asks,
            } => {
                let rows = setting_rows(ctx.accounts, ctx.sponsorblock);
                let row = rows.get(*index).copied();
                let all = setting_groups(&rows);
                let gi = all.iter().position(|(_, r)| r.contains(index)).unwrap_or(0);
                let range = all.get(gi).map_or(0..0, |(_, r)| r.clone());
                if *groups {
                    // The groups: Up / Down pick one (its first row),
                    // Right or OK go into it, Back leaves Settings.
                    match action {
                        Action::Up if gi > 0 => *index = all[gi - 1].1.start,
                        Action::Down if gi + 1 < all.len() => *index = all[gi + 1].1.start,
                        Action::Right | Action::Ok => *groups = false,
                        Action::Back => return self.back(),
                        _ => {}
                    }
                    return vec![];
                }
                if std::mem::take(asks) {
                    // Any other button keeps the account.
                    return match (action, row) {
                        (Action::Ok, Some(SettingRow::Account(i))) => {
                            *index = index.saturating_sub(1);
                            vec![Effect::SignOut(i)]
                        }
                        _ => vec![],
                    };
                }
                // Back, or Left on a row that has no value to change: the
                // groups again.
                let to_groups = matches!(
                    (action, row),
                    (Action::Back, _)
                        | (
                            Action::Left,
                            Some(SettingRow::Account(_))
                                | Some(SettingRow::AddAccount)
                                | Some(SettingRow::LinkPhone)
                                | Some(SettingRow::UpdateYtDlp)
                                | Some(SettingRow::Hdr)
                                | Some(SettingRow::Subtitles)
                                | Some(SettingRow::SyncHistory)
                                | Some(SettingRow::SponsorBlock)
                                | Some(SettingRow::Category(_))
                                | None,
                        )
                );
                if to_groups {
                    *groups = true;
                    return vec![];
                }
                match (action, row) {
                    (Action::Up, _) => {
                        if *index > range.start {
                            *index -= 1;
                        }
                        vec![]
                    }
                    (Action::Down, _) => {
                        if *index + 1 < range.end {
                            *index += 1;
                        }
                        vec![]
                    }
                    (Action::Ok, Some(SettingRow::Account(i))) => {
                        let eff = vec![Effect::SwitchAccount(i)];
                        self.stack.truncate(1);
                        eff
                    }
                    (Action::OkLong | Action::Options, Some(SettingRow::Account(_))) => {
                        *asks = true;
                        vec![]
                    }
                    (Action::Ok, Some(SettingRow::AddAccount)) => self.sign_in(),
                    (Action::Ok, Some(SettingRow::LinkPhone)) => {
                        self.stack.push(Screen::TvCode { code: Scan::Busy });
                        vec![Effect::TvCode]
                    }
                    (Action::Ok | Action::Right, Some(r)) => vec![Effect::Setting(r, 1)],
                    (Action::Left, Some(r)) => vec![Effect::Setting(r, -1)],
                    _ => vec![],
                }
            }
        }
    }

    /// The top bar while Search is open: Left / Right along it, Down (or
    /// Back) back to the search, OK on another tab leaves Search for it.
    fn handle_search_header(&mut self, action: Action, ctx: Ctx) -> Vec<Effect> {
        let n_tabs = Section::ALL.len();
        match action {
            Action::Left => self.header_index = self.header_index.saturating_sub(1),
            Action::Right => self.header_index = (self.header_index + 1).min(n_tabs),
            Action::Down | Action::Back => self.header = false,
            Action::Ok | Action::OkLong => {
                if self.header_index == search_tab() {
                    self.header = false;
                    return vec![];
                }
                // Leave Search; the Browse screen's top bar takes the OK.
                self.stack.pop();
                self.section = Section::Home;
                return self.handle_browse(Action::Ok, ctx);
            }
            _ => {}
        }
        vec![]
    }

    fn handle_browse(&mut self, action: Action, ctx: Ctx) -> Vec<Effect> {
        let n_tabs = Section::ALL.len();
        if self.header {
            // The list may have gone while its button had focus.
            self.on_refresh &= self.can_refresh();
            match action {
                Action::Right if self.on_refresh => self.on_refresh = false,
                Action::Left if self.header_index == 0 => self.on_refresh = self.can_refresh(),
                Action::Ok | Action::OkLong if self.on_refresh => {
                    if std::mem::replace(&mut self.refreshing, true) {
                        return vec![];
                    }
                    return vec![Effect::Refresh];
                }
                Action::Left => self.header_index = self.header_index.saturating_sub(1),
                Action::Right => self.header_index = (self.header_index + 1).min(n_tabs),
                Action::Down => {
                    if self.has_rows() {
                        self.header = false;
                    }
                }
                Action::Ok | Action::OkLong => {
                    if self.header_index == n_tabs {
                        self.stack.push(Screen::Settings {
                            index: 0,
                            groups: true,
                            asks: false,
                        });
                        return vec![];
                    }
                    let s = Section::ALL[self.header_index];
                    let again = s == self.section && signed_out(self.current());
                    if again || (s.needs_sign_in() && !ctx.signed_in) {
                        self.section = s;
                        return self.sign_in();
                    }
                    let eff = self.select(s, ctx);
                    if s != Section::Search {
                        self.header = !self
                            .current()
                            .and_then(|p| p.items().first())
                            .is_some_and(|p| !p.shelves.is_empty());
                    }
                    return eff;
                }
                Action::Back => return self.back(),
                _ => {}
            }
            return vec![];
        }
        let Some(page) = self.current().and_then(|p| p.items().first()).cloned() else {
            match action {
                Action::Up | Action::Back => self.header = true,
                Action::Ok if signed_out(self.current()) => return self.sign_in(),
                Action::Ok if matches!(self.current(), Some(Scan::Failed(_))) => {
                    return self.reload(ctx);
                }
                _ => {}
            }
            return vec![];
        };
        if action == Action::Back {
            return self.back();
        }
        let id = self.section.browse_id().unwrap_or_default().to_string();
        let (mut row, mut cols) = (self.row, std::mem::take(&mut self.cols));
        let m = rows_move(&page, &mut row, &mut cols, action);
        self.row = row;
        self.cols = cols;
        match m {
            RowMove::Up => {
                self.focus_header();
                vec![]
            }
            RowMove::Open(t) => self.open_tile(t),
            RowMove::Menu(t) => self.open_menu(t),
            RowMove::More(tok) => vec![Effect::LoadMore {
                browse_id: id,
                token: tok,
            }],
            RowMove::None => vec![],
        }
    }

    /// The tile with focus on the current screen.
    pub fn focused(&self) -> Option<Tile> {
        match self.stack.last()? {
            Screen::Browse if !self.header => {
                let p = self.current()?.items().first()?;
                tile_at(p, self.row, &self.cols)
            }
            Screen::Page {
                page, row, cols, ..
            } => tile_at(page.items().first()?, *row, cols),
            Screen::Search {
                results,
                in_results: true,
                row,
                cols,
                ..
            } => tile_at(results.items().first()?, *row, cols),
            Screen::Menu { tile, .. } => Some(tile.clone()),
            _ => None,
        }
    }

    // ------------------------------------------------------------ results

    /// A page (a tab's, or a channel's / playlist's) arrived.
    pub fn on_page(&mut self, browse_id: &str, result: Result<Page, String>) {
        let scan = match result {
            Ok(p) => Scan::Done(vec![p]),
            Err(e) => Scan::Failed(e),
        };
        for s in &mut self.stack {
            if let Screen::Page {
                browse_id: b, page, ..
            } = s
                && b == browse_id
            {
                *page = scan.clone();
            }
        }
        if Section::ALL
            .iter()
            .any(|s| s.browse_id() == Some(browse_id))
        {
            let empty = scan.items().first().is_none_or(|p| p.shelves.is_empty());
            self.pages.insert(browse_id.to_string(), scan);
            if self.section.browse_id() == Some(browse_id) && empty {
                self.header = true;
            }
        }
    }

    /// Background refreshes keep the selected video in place.
    pub fn replace_page(&mut self, browse_id: &str, result: Result<Page, String>) {
        let active = self.section.browse_id() == Some(browse_id);
        let selected = active
            .then(|| {
                let page = self.current()?.items().first()?;
                let title = page.shelves.get(self.row)?.title.clone();
                Some((title, tile_at(page, self.row, &self.cols)?.id))
            })
            .flatten();
        self.on_page(browse_id, result);
        if active && let Some(page) = self.current().and_then(|p| p.items().first()) {
            // A video can be in several rows. The same row counts first, then
            // the nearest.
            let found = selected.and_then(|(title, id)| {
                let all = page.shelves.iter().enumerate();
                all.filter_map(|(row, s)| {
                    let col = s.tiles.iter().position(|t| t.id == id)?;
                    Some((s.title != title, row.abs_diff(self.row), (row, col)))
                })
                .min()
                .map(|(.., at)| at)
            });
            let row = found
                .map_or(self.row, |(r, _)| r)
                .min(page.shelves.len().saturating_sub(1));
            let col = found
                .map_or(self.cols.get(row).copied().unwrap_or(0), |(_, c)| c)
                .min(
                    page.shelves
                        .get(row)
                        .map_or(0, |s| s.tiles.len().saturating_sub(1)),
                );
            self.row = row;
            if self.cols.len() <= row {
                self.cols.resize(row + 1, 0);
            }
            self.cols[row] = col;
        }
    }

    /// Home shows a list that can be swapped for a new one.
    pub fn can_refresh(&self) -> bool {
        self.section == Section::Home
            && matches!(self.screen(), Some(Screen::Browse))
            && matches!(self.current(), Some(Scan::Done(p)) if p.iter().any(|p| !p.shelves.is_empty()))
    }

    /// What the Refresh button asked for. The first new video gets the focus,
    /// unless the viewer has moved on. `kept`: rows at the top that are not
    /// recommendations.
    pub fn on_refreshed(&mut self, page: Page, kept: usize) {
        self.refreshing = false;
        let waiting = self.header && self.on_refresh && self.can_refresh();
        self.replace_page(feeds::HOME, Ok(page));
        if waiting {
            let rows = self
                .current()
                .and_then(|p| p.items().first())
                .map_or(0, |p| p.shelves.len());
            self.on_refresh = false;
            self.header = rows == 0;
            self.row = kept.min(rows.saturating_sub(1));
            self.cols.clear();
        }
    }

    /// More rows (or a longer row) for a page.
    pub fn on_more(&mut self, browse_id: &str, token: &str, more: Page) {
        let merge = |p: &mut Page| {
            // A row's own continuation grows that row; a page's adds rows.
            if let Some(sh) = p
                .shelves
                .iter_mut()
                .find(|s| s.continuation.as_deref() == Some(token))
            {
                for t in more.tiles() {
                    if !sh.tiles.iter().any(|x| x.id == t.id) {
                        sh.tiles.push(t);
                    }
                }
                sh.continuation = more
                    .continuation
                    .clone()
                    .or_else(|| more.shelves.first().and_then(|s| s.continuation.clone()));
            } else if p.continuation.as_deref() == Some(token) {
                if p.shelves.len() == 1 && more.shelves.iter().all(|s| s.title.is_empty()) {
                    let sh = &mut p.shelves[0];
                    for t in more.tiles() {
                        if !sh.tiles.iter().any(|x| x.id == t.id) {
                            sh.tiles.push(t);
                        }
                    }
                } else {
                    p.shelves.extend(more.shelves.clone());
                }
                p.continuation = more.continuation.clone();
            }
        };
        if let Some(Scan::Done(v)) = self.pages.get_mut(browse_id)
            && let Some(p) = v.first_mut()
        {
            merge(p);
        }
        for s in &mut self.stack {
            if let Screen::Page {
                browse_id: b,
                page: Scan::Done(v),
                ..
            } = s
                && b == browse_id
                && let Some(p) = v.first_mut()
            {
                merge(p);
            }
        }
    }

    /// The search screen, also when a menu or a channel is open over it.
    fn search_mut(&mut self) -> Option<&mut Screen> {
        let mut screens = self.stack.iter_mut().rev();
        screens.find(|s| matches!(s, Screen::Search { .. }))
    }

    /// The results for `query`. They take the focus, unless the viewer types
    /// on.
    pub fn on_search(&mut self, query: &str, result: Result<Page, String>) {
        if let Some(Screen::Search {
            osk,
            suggestion,
            results,
            found,
            more,
            loading_more,
            in_results,
            row,
            cols,
            ..
        }) = self.search_mut()
        {
            let waits = osk.text().trim() == query.trim() && suggestion.is_none();
            *loading_more = false;
            *row = 0;
            cols.clear();
            match result {
                Ok(p) => {
                    let (tiles, next) = search_results(&p);
                    *found = tiles;
                    *more = next;
                    let shown = search_layout(found, more.clone());
                    *in_results = waits && !shown.shelves.is_empty();
                    *results = Scan::Done(vec![shown]);
                }
                Err(e) => {
                    found.clear();
                    *more = None;
                    *results = Scan::Failed(e);
                    *in_results = false;
                }
            }
        }
    }

    /// The next results arrived (scrolling down): added at the end.
    pub fn on_search_more(&mut self, result: Result<Page, String>) {
        if let Some(Screen::Search {
            results,
            found,
            more,
            loading_more,
            ..
        }) = self.search_mut()
        {
            *loading_more = false;
            let Ok(p) = result else {
                return;
            };
            let (tiles, next) = search_results(&p);
            for t in tiles {
                if !found.iter().any(|f| f.id == t.id) {
                    found.push(t);
                }
            }
            *more = next;
            *results = Scan::Done(vec![search_layout(found, more.clone())]);
        }
    }

    pub fn on_suggestions(&mut self, query: &str, list: Vec<String>) {
        if let Some(Screen::Search {
            osk,
            suggestions,
            suggestion,
            ..
        }) = self.stack.last_mut()
            && osk.text() == query
        {
            // The selection may be in there already.
            let last = list.len().min(SUGGESTIONS).checked_sub(1);
            *suggestion = suggestion.and_then(|i| last.map(|last| i.min(last)));
            *suggestions = list;
        }
    }

    pub fn on_details(&mut self, video_id: &str, result: Result<Details, String>) {
        for s in &mut self.stack {
            if let Screen::Menu { tile, details, .. } = s
                && tile.id == video_id
            {
                *details = match &result {
                    Ok(d) => Scan::Done(vec![d.clone()]),
                    Err(e) => Scan::Failed(e.clone()),
                };
            }
        }
    }

    /// The sign-in code to show, or why there is none.
    pub fn on_sign_in_code(&mut self, result: Result<(String, String), String>) {
        if let Some(Screen::SignIn { code }) = self.stack.last_mut() {
            *code = match result {
                Ok(c) => Scan::Done(vec![c]),
                Err(e) => Scan::Failed(e),
            };
        }
    }

    /// The phone code to show (a new one replaces the old).
    pub fn on_tv_code(&mut self, result: Result<String, String>) {
        if let Some(Screen::TvCode { code }) = self.stack.last_mut() {
            *code = match result {
                Ok(c) => Scan::Done(vec![c]),
                Err(e) => Scan::Failed(e),
            };
        }
    }

    /// The rows of the accounts have moved, so a question about one of them is
    /// over.
    pub fn on_accounts_moved(&mut self) {
        if let Some(Screen::Settings { asks, .. }) = self.stack.last_mut() {
            *asks = false;
        }
    }

    /// Signed in (or it failed for good).
    pub fn on_signed_in(&mut self, result: Result<(), String>, ctx: Ctx) -> Vec<Effect> {
        match result {
            Ok(()) => {
                self.stack.truncate(1);
                self.header = false;
                self.reset(ctx)
            }
            Err(e) => {
                self.on_sign_in_code(Err(e));
                vec![]
            }
        }
    }
}

/// The list did not come because the account's sign-in has ended.
fn signed_out(page: Option<&Scan<Page>>) -> bool {
    matches!(page, Some(Scan::Failed(e)) if e == SIGNED_OUT)
}

/// Search's place in the top bar.
fn search_tab() -> usize {
    Section::ALL
        .iter()
        .position(|s| *s == Section::Search)
        .unwrap_or(0)
}

/// The search lists this many suggestions or recent searches.
pub const SUGGESTIONS: usize = 7;
/// Search results show this many videos to a row.
pub const SEARCH_COLS: usize = 4;
/// The title of the channels row above the videos.
pub const CHANNELS_ROW: &str = "Channels";

/// The real results of a search reply, and the token for more: YouTube's
/// own results row only ("Search results for …"); the rows it adds
/// ("People also watched", "Shorts", "For you") and Shorts are left out.
pub fn search_results(p: &Page) -> (Vec<Tile>, Option<String>) {
    let main = p
        .shelves
        .iter()
        .find(|sh| sh.tiles.iter().any(|t| t.kind != Kind::Short))
        .or(p.shelves.first());
    let Some(main) = main else {
        return (Vec::new(), None);
    };
    let tiles = main
        .tiles
        .iter()
        .filter(|t| t.kind != Kind::Short)
        .cloned()
        .collect();
    (tiles, main.continuation.clone().or(p.continuation.clone()))
}

/// Results as rows: the channels first (one row), then the videos and
/// playlists [`SEARCH_COLS`] to a row. `more` is the page's continuation,
/// so scrolling to the last rows asks for the next results.
pub fn search_layout(found: &[Tile], more: Option<String>) -> Page {
    let (channels, videos): (Vec<Tile>, Vec<Tile>) =
        found.iter().cloned().partition(|t| t.kind == Kind::Channel);
    let mut shelves = Vec::new();
    if !channels.is_empty() {
        shelves.push(Shelf {
            title: CHANNELS_ROW.into(),
            tiles: channels,
            ..Shelf::default()
        });
    }
    for (i, chunk) in videos.chunks(SEARCH_COLS).enumerate() {
        shelves.push(Shelf {
            title: if i == 0 {
                "Videos".into()
            } else {
                String::new()
            },
            tiles: chunk.to_vec(),
            ..Shelf::default()
        });
    }
    Page {
        title: String::new(),
        shelves,
        continuation: more,
    }
}

fn search_screen() -> Screen {
    Screen::Search {
        osk: Box::new(Osk::new(false, "Search")),
        suggestions: Vec::new(),
        suggestion: None,
        results: Scan::Idle,
        found: Vec::new(),
        more: None,
        loading_more: false,
        in_results: false,
        row: 0,
        cols: Vec::new(),
    }
}

fn tile_at(p: &Page, row: usize, cols: &[usize]) -> Option<Tile> {
    let r = p.shelves.get(row)?;
    r.tiles.get(cols.get(row).copied().unwrap_or(0)).cloned()
}

enum RowMove {
    None,
    /// Up from the first row.
    Up,
    Open(Tile),
    Menu(Tile),
    /// Near the end of a row (or the last row) with more to fetch.
    More(String),
}

/// Rows of tiles: Up / Down between rows, Left / Right along one, OK opens,
/// holding OK (or Options) opens the menu.
fn rows_move(p: &Page, row: &mut usize, cols: &mut Vec<usize>, a: Action) -> RowMove {
    let n = p.shelves.len();
    if n == 0 {
        return if a == Action::Up {
            RowMove::Up
        } else {
            RowMove::None
        };
    }
    *row = (*row).min(n - 1);
    if cols.len() < n {
        cols.resize(n, 0);
    }
    let len = p.shelves[*row].tiles.len();
    let col = cols[*row].min(len.saturating_sub(1));
    match a {
        Action::Up if *row == 0 => RowMove::Up,
        Action::Up => {
            *row -= 1;
            RowMove::None
        }
        Action::Down if *row + 1 < n => {
            *row += 1;
            // The page's last rows: fetch more rows.
            match (&p.continuation, *row + 2 >= n) {
                (Some(t), true) => RowMove::More(t.clone()),
                _ => RowMove::None,
            }
        }
        Action::Down => p.continuation.clone().map_or(RowMove::None, RowMove::More),
        Action::Left => {
            cols[*row] = col.saturating_sub(1);
            RowMove::None
        }
        Action::Right => {
            cols[*row] = (col + 1).min(len.saturating_sub(1));
            let shelf = &p.shelves[*row];
            match &shelf.continuation {
                Some(t) if cols[*row] + 4 >= len => RowMove::More(t.clone()),
                // One row (a playlist): the page's continuation grows it.
                None if n == 1 && cols[*row] + 4 >= len => {
                    p.continuation.clone().map_or(RowMove::None, RowMove::More)
                }
                _ => RowMove::None,
            }
        }
        Action::Ok => p.shelves[*row]
            .tiles
            .get(col)
            .cloned()
            .map_or(RowMove::None, RowMove::Open),
        Action::OkLong | Action::Options => p.shelves[*row]
            .tiles
            .get(col)
            .cloned()
            .map_or(RowMove::None, RowMove::Menu),
        _ => RowMove::None,
    }
}

#[cfg(test)]
#[path = "tube_test.rs"]
mod tests;
