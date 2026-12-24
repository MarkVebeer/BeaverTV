//! The YouTube section: CatTube's screens inside our app.
//!
//! What is on screen and what a button does is decided in
//! `cattube_core::tube`, which answers with [`Effect`]s. This file carries
//! them out: requests on job threads, sign-in, settings, playback.
//!
//! | File | What it does |
//! |---|---|
//! | `screens` | draws every screen |
//! | `auth`, `api`, `http` | sign-in, lists and actions, requests |
//! | `links` | video links fetched ahead, for a quick start |
//! | `phone` | the phone as a remote (Link with TV code) |
//! | `pictures` | thumbnails and their cache |
//! | `watch`, `extras` | a visit to the player, and its panels |
//! | `rescue` | what to do when a video gets stuck |
//! | `sync` | tells YouTube what was watched |
//! | `tools`, `download` | yt-dlp and Deno |
//! | `prefs` | the settings file |

mod api;
mod auth;
mod download;
mod extras;
mod http;
pub mod links;
mod phone;
mod pictures;
mod prefs;
mod rescue;
mod screens;
#[cfg(test)]
mod stress;
mod sync;
mod tools;
mod watch;

pub use http::tls;

use crate::playback::{self, Exit, Playback};
use crate::section::{Flow, Section as AppSection};
use cattube_core::account::{self, Accounts};
use cattube_core::player::{self, Checkpoint, Codec, RESOLUTIONS, SPEEDS};
use cattube_core::scan::Scan;
use cattube_core::tube::{Ctx, Effect, Screen, SettingRow, Tube};
use cattube_core::watched;
use cattube_core::youtube::{self as ytc, Details, Page, Tile};
use eframe::egui;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tv_input::Action;
use tv_ui::canvas::Canvas;
use tv_ui::images::Images;
use tv_ui::jobs::Jobs;
use tv_ui::theme::Rgb;
use tv_ui::widgets;

/// The control bar over a video.
const OSD: &str = include_str!("../../../../assets/cattube-osd.lua");
/// How long a message stays at the bottom of the screen.
const TOAST: Duration = Duration::from_secs(4);
/// How often a list that failed is asked for again.
const TRY_AGAIN: Duration = Duration::from_secs(20);
/// The row on Home with videos to go on with, and how many it has.
const CONTINUE_TITLE: &str = "Continue watching";
const CONTINUE: usize = 12;
/// How soon the tools are asked for again when they could not be downloaded.
/// The wait doubles each time.
const TOOLS_AGAIN: Duration = Duration::from_secs(30);
const TOOLS_AGAIN_MOST: Duration = Duration::from_secs(60 * 60);
/// Pictures downloaded at the same time.
const PICTURE_JOBS: usize = 12;

/// What the job threads send back. The numbers are the account or search
/// they were started for: an answer that comes too late is dropped.
enum Msg {
    Page(u64, String, Result<Page, String>),
    Refreshed(u64, Result<Page, String>),
    /// YouTube knows about the video that was watched last.
    HistorySent,
    More(u64, String, String, Result<Page, String>),
    Search(u64, String, Result<Page, String>),
    SearchMore(u64, Result<Page, String>),
    Suggestions(String, Vec<String>),
    Details(String, Result<Details, String>),
    Votes(String, Option<(u64, u64)>),
    SignInCode(Result<(String, String), String>),
    SignedIn(Result<(String, String, u64), String>),
    AccountName(String, Option<(String, String)>),
    Done(String),
    /// A background job with nothing to show.
    Quiet,
    Image(String, Option<String>),
    Tools(Result<tools::Ready, String>),
    PlaybackDone(watch::Ended),
    TvCode(Result<String, String>),
    Phone(phone::Ask),
}

pub struct YouTube {
    tube: Tube,
    accounts: Accounts,
    prefs: prefs::Prefs,
    config: PathBuf,
    cache: PathBuf,
    data: PathBuf,
    jobs: Jobs<Msg>,
    playback: Playback,
    /// The screens asked to go back to the home screen.
    leave: bool,
    images: Images,
    /// Picture address → its file, `None` when it could not be fetched.
    pictures: HashMap<String, Option<String>>,
    /// Pictures the last frame wanted but did not have.
    wanted: RefCell<Vec<String>>,
    fetching: HashSet<String>,
    /// When pictures that failed were last given another chance.
    pictures_again: Instant,
    toast: Option<(String, Instant)>,
    /// Bumped to stop waiting for a sign-in code.
    sign_in_wait: Arc<AtomicU64>,
    positions: Vec<(String, f64)>,
    votes: HashMap<String, (u64, u64)>,
    tools: Scan<tools::Ready>,
    /// The tools are not all there: when to try again, and the wait after
    /// that.
    tools_again: Option<Instant>,
    tools_wait: Duration,
    /// The video that starts when yt-dlp is there.
    waiting: Option<Waiting>,
    /// Drawn since the last update.
    on_screen: bool,
    search_generation: u64,
    search_query: String,
    account_generation: u64,
    page_requests: HashSet<(String, String)>,
    home_prefetches: u8,
    /// Where videos were left on another device, when further than here.
    elsewhere: HashMap<String, f64>,
    ahead: links::Ahead,
    /// Online for linked phones, once one was linked.
    phone: Option<phone::Phone>,
    /// The video a phone picked, until the screen is free for it.
    cast: Option<Cast>,
    /// The phone's video that plays now ([`phone::Ask::Play`]).
    cast_playing: Option<u64>,
    tv_code_at: Option<Instant>,
    /// When a failed list was last asked for again.
    tried_again: Instant,
    /// When a newer yt-dlp was last looked for.
    tools_checked: Instant,
}

struct Cast {
    play: u64,
    id: String,
    start: f64,
}

/// What [`YouTube::start`] needs.
struct Waiting {
    tile: Tile,
    start: f64,
    queue: Vec<Tile>,
    autoplay: prefs::Autoplay,
    /// The phone's number for it ([`phone::Ask::Play`]).
    cast: Option<u64>,
}

impl YouTube {
    /// `tint` colours the control bar like the rest of the section.
    pub fn new(ctx: &egui::Context, tint: Rgb) -> Self {
        let config = cattube_core::env::config_dir();
        let data = player::data_home();
        let prefs = prefs::load(&config);
        let accounts = account::load(&config);
        let jobs = Jobs::new(ctx);
        let for_links = data.clone();
        jobs.spawn(move || {
            links::clean(&for_links);
            Msg::Quiet
        });
        let (mut tube, _) = Tube::open(Ctx::default());
        // Forget what that asked for: `reload` asks again, signed in or not.
        tube.pages.clear();
        tube.recent = recent_searches(&data);
        let mut youtube = Self {
            tube,
            accounts,
            prefs,
            cache: cattube_core::env::cache_dir(),
            playback: Playback::new(ctx, player_config(&data, tint)),
            leave: false,
            images: Images::new(),
            pictures: HashMap::new(),
            wanted: RefCell::new(Vec::new()),
            fetching: HashSet::new(),
            pictures_again: Instant::now(),
            toast: None,
            sign_in_wait: Arc::new(AtomicU64::new(0)),
            positions: player::load_positions(&data),
            votes: HashMap::new(),
            tools: Scan::Idle,
            tools_again: None,
            tools_wait: TOOLS_AGAIN,
            waiting: None,
            on_screen: false,
            search_generation: 0,
            search_query: String::new(),
            account_generation: 0,
            page_requests: HashSet::new(),
            home_prefetches: 0,
            elsewhere: HashMap::new(),
            ahead: links::Ahead::default(),
            phone: None,
            cast: None,
            cast_playing: None,
            tv_code_at: None,
            tried_again: Instant::now(),
            tools_checked: Instant::now(),
            config,
            data,
            jobs,
        };
        youtube.get_tools(false);
        // It did not come at the sign-in.
        for account in youtube.accounts.list.iter().filter(|a| a.name.is_empty()) {
            youtube.ask_name(account.refresh_token.clone());
        }
        // Loaded with the app, so the first list is there on opening.
        let c = youtube.ctx();
        for e in youtube.tube.reload(c) {
            youtube.effect(e);
        }
        if phone::is_set_up(&youtube.config) {
            youtube.go_online();
        }
        youtube
    }

    fn ctx(&self) -> Ctx {
        Ctx {
            signed_in: self.accounts.active().is_some(),
            accounts: self.accounts.list.len(),
            sponsorblock: self.prefs.sponsorblock,
            playing: false,
        }
    }

    fn yt_ctx(&self) -> String {
        ytc::context("en", &self.prefs.region)
    }

    fn refresh(&self) -> Option<String> {
        self.accounts.active().map(|a| a.refresh_token.clone())
    }

    fn toast(&mut self, text: &str) {
        self.toast = Some((text.to_string(), Instant::now() + TOAST));
    }

    /// Whose sign-in this is.
    fn ask_name(&self, refresh: String) {
        let ctx = self.yt_ctx();
        self.jobs.spawn(move || {
            let name = auth::account_name(&ctx, &refresh);
            Msg::AccountName(refresh, name)
        });
    }

    fn save_accounts(&mut self) {
        if let Err(e) = account::save(&self.config, &self.accounts) {
            self.toast(&format!("Could not save the account ({e})"));
        }
    }

    fn save_prefs(&mut self) {
        if let Err(e) = prefs::save(&self.config, &self.prefs) {
            self.toast(&format!("Could not save the settings ({e})"));
        }
    }

    fn resume_at(&self, id: &str) -> Option<f64> {
        if let Some(place) = self.elsewhere.get(id) {
            return Some(*place);
        }
        self.positions
            .iter()
            .find(|(x, _)| x == id)
            .map(|(_, s)| *s)
    }

    fn effect(&mut self, e: Effect) {
        let yctx = self.yt_ctx();
        let refresh = self.refresh();
        let generation = self.account_generation;
        match e {
            Effect::Load(id) if id == ytc::feeds::HISTORY && !self.syncs() => {
                self.history_of_this_pc();
            }
            Effect::Refresh => {
                let seen: HashSet<String> = self
                    .tube
                    .pages
                    .get(ytc::feeds::HOME)
                    .and_then(|p| p.items().first())
                    .map(|p| p.tiles().into_iter().map(|t| t.id).collect())
                    .unwrap_or_default();
                self.jobs.spawn(move || {
                    let r = api::refreshed_home(&yctx, refresh.as_deref(), &seen);
                    Msg::Refreshed(generation, r)
                })
            }
            Effect::Load(id) if id == ytc::feeds::SUBSCRIPTIONS && refresh.is_some() => {
                if !self.page_requests.insert((id.clone(), String::new())) {
                    return;
                }
                self.jobs.spawn(move || {
                    let r = api::subscriptions(&yctx, refresh.as_deref());
                    Msg::Page(generation, id, r)
                })
            }
            Effect::Load(id) => {
                if !self.page_requests.insert((id.clone(), String::new())) {
                    return;
                }
                if id == ytc::feeds::HOME {
                    self.home_prefetches = 0;
                }
                self.jobs.spawn(move || {
                    let mut r = api::page(&yctx, &id, refresh.as_deref());
                    if id == ytc::feeds::HOME
                        && let Ok(p) = r.as_mut()
                    {
                        ytc::tidy_home(p);
                    }
                    Msg::Page(generation, id, r)
                })
            }
            Effect::LoadMore { browse_id, token } => {
                if !self
                    .page_requests
                    .insert((browse_id.clone(), token.clone()))
                {
                    return;
                }
                self.jobs.spawn(move || {
                    let mut r = api::more(&yctx, &token, refresh.as_deref());
                    if browse_id == ytc::feeds::HOME
                        && let Ok(p) = r.as_mut()
                    {
                        ytc::tidy_home(p);
                    }
                    Msg::More(generation, browse_id, token, r)
                })
            }
            Effect::Search(q) => {
                // Kept on this TV for next time (Search shows them first).
                self.tube.remember_search(&q);
                let list: String = self
                    .tube
                    .recent
                    .iter()
                    .map(|r| r.chars().filter(|c| !c.is_control()).collect::<String>() + "\n")
                    .collect();
                let _ = std::fs::create_dir_all(&self.data);
                let _ = std::fs::write(self.data.join("searches.txt"), list);
                self.search_generation += 1;
                self.search_query = q.clone();
                let generation = self.search_generation;
                self.jobs.spawn(move || {
                    let result = api::search(&yctx, &q, refresh.as_deref());
                    Msg::Search(generation, q, result)
                })
            }
            Effect::SearchMore(t) => {
                let generation = self.search_generation;
                self.jobs.spawn(move || {
                    Msg::SearchMore(generation, api::search_more(&yctx, &t, refresh.as_deref()))
                })
            }
            Effect::Suggest(q) => self.jobs.spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                let s = api::suggestions(&q);
                Msg::Suggestions(q, s)
            }),
            Effect::Details(id) => {
                let id2 = id.clone();
                self.jobs
                    .spawn(move || Msg::Votes(id2.clone(), api::votes(&id2)));
                self.jobs.spawn(move || {
                    let r = api::details(&yctx, &id, refresh.as_deref());
                    Msg::Details(id, r)
                })
            }
            Effect::Play { tile, from_start } => {
                // The rest of a playlist plays after it.
                let queue = self.queue_after(&tile);
                self.play(*tile, from_start, queue);
            }
            Effect::SignInStart => {
                let generation = self.sign_in_wait.fetch_add(1, Ordering::SeqCst) + 1;
                let wait = self.sign_in_wait.clone();
                let device = self.accounts.device_id.clone();
                let (tx, rctx) = self.jobs.sender();
                std::thread::spawn(move || {
                    let send = |m: Msg| {
                        let _ = tx.send(m);
                        rctx.request_repaint();
                    };
                    let keep = || wait.load(Ordering::SeqCst) == generation;
                    let code = auth::sign_in_code(&device);
                    // A newer code must not be covered by this one.
                    if !keep() {
                        return;
                    }
                    let code = match code {
                        Ok(c) => c,
                        Err(e) => return send(Msg::SignInCode(Err(e))),
                    };
                    let url = code
                        .url
                        .trim_start_matches("https://")
                        .trim_start_matches("www.")
                        .to_string();
                    send(Msg::SignInCode(Ok((code.user_code.clone(), url))));
                    let r = auth::sign_in_wait(&code, &keep);
                    if keep() {
                        send(Msg::SignedIn(r));
                    }
                });
            }
            Effect::SignInStop => {
                self.sign_in_wait.fetch_add(1, Ordering::SeqCst);
            }
            Effect::SwitchAccount(i) => {
                if i < self.accounts.list.len() {
                    self.accounts.active = i;
                    self.reset_requests();
                    self.save_accounts();
                    let c = self.ctx();
                    for e in self.tube.reset(c) {
                        self.effect(e);
                    }
                }
            }
            Effect::SignOut(i) => {
                // Cancelled at Google as well, in the background.
                if let Some(refresh) = self.accounts.list.get(i).map(|a| a.refresh_token.clone()) {
                    self.jobs.spawn(move || {
                        if !auth::revoke(&refresh) {
                            tv_platform::log!("Google did not confirm the sign-out");
                        }
                        Msg::Quiet
                    });
                }
                self.accounts.remove(i);
                self.reset_requests();
                self.save_accounts();
                self.toast("Signed out");
                let c = self.ctx();
                for e in self.tube.reset(c) {
                    self.effect(e);
                }
            }
            Effect::Rate(id, r) => {
                if let Some(rt) = refresh {
                    self.jobs.spawn(move || {
                        Msg::Done(match api::rate(&yctx, &id, r, &rt) {
                            Ok(()) => match r {
                                ytc::Rating::Like => "Liked".into(),
                                ytc::Rating::Dislike => "Disliked".into(),
                                ytc::Rating::None => "Rating removed".into(),
                            },
                            Err(e) => e,
                        })
                    });
                }
            }
            Effect::Subscribe { channel_id, on } => {
                if let Some(rt) = refresh {
                    self.jobs.spawn(move || {
                        Msg::Done(match api::subscribe(&yctx, &channel_id, on, &rt) {
                            Ok(()) if on => "Subscribed".into(),
                            Ok(()) => "Unsubscribed".into(),
                            Err(e) => e,
                        })
                    });
                }
            }
            Effect::WatchLater(id) => {
                if let Some(rt) = refresh {
                    self.jobs.spawn(move || {
                        Msg::Done(match api::watch_later(&yctx, &id, &rt) {
                            Ok(()) => "Saved to Watch later".into(),
                            Err(e) => e,
                        })
                    });
                }
            }
            Effect::Setting(row, d) => self.setting(row, d),
            Effect::Close => self.leave = true,
            Effect::Toast(t) => self.toast(&t),
            // The phone remote and the video behind the lists are CatosTV's.
            Effect::TvCode => {
                self.go_online();
                self.tv_code_at = Some(Instant::now());
                let config = self.config.clone();
                self.jobs.spawn(move || Msg::TvCode(phone::code(&config)));
            }
            Effect::ShowPlayer => {}
        }
    }

    /// The tiles after `tile` in the row it was picked from (a playlist
    /// plays on in order).
    fn queue_after(&self, tile: &Tile) -> Vec<Tile> {
        let page = match self.tube.screen() {
            Some(Screen::Page { page, .. }) => page.items().first().cloned(),
            Some(Screen::Search { results, .. }) => results.items().first().cloned(),
            _ => self.tube.current().and_then(|p| p.items().first().cloned()),
        };
        let Some(p) = page else { return Vec::new() };
        // Only a playlist plays on by itself; other rows leave it to
        // YouTube's own "up next".
        let playlist = matches!(self.tube.screen(), Some(Screen::Page { browse_id, .. }) if browse_id.starts_with("VL"));
        if !playlist {
            return Vec::new();
        }
        p.shelves
            .iter()
            .find(|s| s.tiles.iter().any(|t| t.id == tile.id))
            .map(|s| {
                s.tiles
                    .iter()
                    .skip_while(|t| t.id != tile.id)
                    .skip(1)
                    .filter(|t| t.playable())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    fn setting(&mut self, row: SettingRow, d: i32) {
        match row {
            SettingRow::Quality => {
                self.prefs.max_height = prefs::cycle(&RESOLUTIONS, self.prefs.max_height, -d)
            }
            SettingRow::Codec => self.prefs.codec = prefs::cycle(&Codec::ALL, self.prefs.codec, d),
            SettingRow::Hdr => self.prefs.hdr = !self.prefs.hdr,
            SettingRow::Speed => self.prefs.speed = prefs::cycle(&SPEEDS, self.prefs.speed, d),
            SettingRow::Subtitles => self.prefs.subs_on = !self.prefs.subs_on,
            SettingRow::Buffer => {
                self.prefs.buffer = prefs::cycle(&player::BUFFERS, self.prefs.buffer, d)
            }
            SettingRow::SubtitleLanguage => {
                let languages = ["en", "hu", "de", "fr", "es"];
                let cur = languages
                    .iter()
                    .copied()
                    .find(|v| *v == self.prefs.sub_lang)
                    .unwrap_or("en");
                self.prefs.sub_lang = prefs::cycle(&languages, cur, d).to_string();
            }
            SettingRow::Region => {
                let cur = player::REGIONS
                    .iter()
                    .copied()
                    .find(|r| *r == self.prefs.region)
                    .unwrap_or("US");
                self.prefs.region = prefs::cycle(&player::REGIONS, cur, d).to_string();
                self.reset_requests();
                // The lists are for the old country: load them again, but
                // stay on this row.
                let at = match self.tube.screen() {
                    Some(Screen::Settings { index, .. }) => *index,
                    _ => 0,
                };
                let c = self.ctx();
                let effects = self.tube.reset(c);
                self.tube.stack.push(Screen::Settings {
                    index: at,
                    groups: false,
                });
                for e in effects {
                    self.effect(e);
                }
            }
            SettingRow::Autoplay => {
                self.prefs.autoplay = prefs::cycle(&prefs::Autoplay::ALL, self.prefs.autoplay, d)
            }
            SettingRow::SyncHistory => {
                self.prefs.sync_history = !self.prefs.sync_history;
                // The other list next time.
                self.tube.pages.remove(ytc::feeds::HISTORY);
                self.elsewhere.clear();
            }
            SettingRow::SponsorBlock => self.prefs.sponsorblock = !self.prefs.sponsorblock,
            SettingRow::SkipMode => self.prefs.skip = self.prefs.skip.other(),
            SettingRow::Category(i) => {
                let key = cattube_core::community::CATEGORIES[i].0.to_string();
                if self.prefs.skips(&key) {
                    self.prefs.sb_categories.retain(|c| *c != key);
                } else {
                    self.prefs.sb_categories.push(key);
                }
            }
            SettingRow::UpdateYtDlp => {
                self.get_tools(true);
                return;
            }
            SettingRow::Account(_)
            | SettingRow::AddAccount
            | SettingRow::Language
            | SettingRow::LinkPhone => return,
        }
        self.save_prefs();
    }

    /// History is the account's, not only this PC's.
    fn syncs(&self) -> bool {
        self.prefs.sync_history && self.accounts.active().is_some()
    }

    fn history_of_this_pc(&mut self) {
        self.positions = player::load_positions(&self.data);
        let mut list = self.watched();
        for tile in &mut list {
            if let Some(point) = player::checkpoint(&self.data, &tile.id) {
                show_progress(tile, point);
            }
        }
        self.tube
            .replace_page(ytc::feeds::HISTORY, Ok(watched::page(&list)));
    }

    /// Remember where the videos in a new list were left on other devices.
    fn learn_places(&mut self, tiles: &[Tile]) {
        if !self.syncs() {
            return;
        }
        for tile in tiles {
            let here = player::checkpoint(&self.data, &tile.id);
            match place_elsewhere(tile, here) {
                Some(place) => self.elsewhere.insert(tile.id.clone(), place),
                None => self.elsewhere.remove(&tile.id),
            };
        }
    }

    fn unfinished(&self) -> Vec<Tile> {
        let place = |tile: Tile| {
            let point = player::checkpoint(&self.data, &tile.id)?;
            Some((tile, point))
        };
        unfinished(self.watched().into_iter().filter_map(place))
    }

    fn watched(&self) -> Vec<Tile> {
        std::fs::read_to_string(self.data.join("watched.conf"))
            .map(|t| watched::parse(&t))
            .unwrap_or_default()
    }

    /// Get yt-dlp and Deno, or newer ones. One look at a time.
    fn get_tools(&mut self, look: bool) {
        if matches!(self.tools, Scan::Busy) {
            return;
        }
        self.tools = Scan::Busy;
        self.tools_again = None;
        self.tools_checked = Instant::now();
        let data = self.data.clone();
        self.jobs
            .spawn(move || Msg::Tools(tools::ensure(&data, look)));
    }

    fn tools_came(&mut self, r: Result<tools::Ready, String>) {
        if r.as_ref().is_ok_and(|ready| ready.whole) {
            self.tools_wait = TOOLS_AGAIN;
        } else {
            self.tools_again = Some(Instant::now() + self.tools_wait);
            self.tools_wait = (self.tools_wait * 2).min(TOOLS_AGAIN_MOST);
        }
        self.tools = match r {
            Ok(ready) => Scan::Done(vec![ready]),
            Err(e) => Scan::Failed(e),
        };
    }

    /// Look after the tools, and start the video that waits for them.
    fn tend_tools(&mut self, ctx: &egui::Context) {
        if let Some(at) = self.tools_again {
            let left = at.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.get_tools(false);
            } else {
                ctx.request_repaint_after(left);
            }
        }
        // The app may run for weeks. yt-dlp must not be in use then.
        if !self.playback.active() && self.tools_checked.elapsed() > player::UPDATE_EVERY {
            self.get_tools(false);
        }
        // Not when the viewer has gone home in the meantime.
        if !std::mem::take(&mut self.on_screen) {
            self.stop_waiting();
        }
        if player::yt_dlp_path(&self.data).is_file()
            && let Some(w) = self.waiting.take()
        {
            self.start(w.tile, w.start, w.queue, w.autoplay);
            self.cast_started(w.cast);
        }
    }

    fn stop_waiting(&mut self) {
        if let Some(play) = self.waiting.take().and_then(|w| w.cast)
            && let Some(phone) = &self.phone
        {
            phone.ended(play, false);
        }
    }

    /// Wait for yt-dlp before this video.
    fn wait_for_tools(&mut self, waiting: Waiting) {
        self.stop_waiting();
        self.waiting = Some(waiting);
        self.on_screen = true;
        self.get_tools(false);
    }

    fn play(&mut self, tile: Tile, from_start: bool, queue: Vec<Tile>) {
        self.positions = player::load_positions(&self.data);
        // A video that was watched to its end starts over.
        let finished = player::checkpoint(&self.data, &tile.id).is_some_and(|p| p.finished);
        let start = if from_start || finished {
            0.0
        } else {
            self.resume_at(&tile.id).unwrap_or(0.0)
        };
        let autoplay = self.prefs.autoplay;
        if player::yt_dlp_path(&self.data).is_file() {
            self.start(tile, start, queue, autoplay);
        } else {
            self.wait_for_tools(Waiting {
                tile,
                start,
                queue,
                autoplay,
                cast: None,
            });
        }
    }

    /// Open the player.
    fn start(&mut self, tile: Tile, start: f64, queue: Vec<Tile>, autoplay: prefs::Autoplay) {
        let history_of = self.refresh().filter(|_| self.syncs()).map(|refresh| {
            let (tx, ctx) = self.jobs.sender();
            // Threads of the player share it.
            let tx = std::sync::Mutex::new(tx);
            sync::Account {
                ctx: self.yt_ctx(),
                refresh,
                data: self.data.clone(),
                sent: Arc::new(move || {
                    let tx = tx.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = tx.send(Msg::HistorySent);
                    ctx.request_repaint();
                }),
            }
        });
        let mut session = watch::Session {
            first: tile,
            start,
            queue,
            ctx: self.yt_ctx(),
            refresh: self.refresh(),
            history_of,
            cache: self.cache.clone(),
            data: self.data.clone(),
            autoplay,
            sponsorblock: self
                .prefs
                .sponsorblock
                .then(|| self.prefs.sb_categories.clone()),
            skip: self.prefs.skip,
            crashes: 0,
            max_height: self.prefs.max_height,
            codec: self.prefs.codec,
            hdr: self.prefs.hdr,
            speed: self.prefs.speed,
            subs_on: self.prefs.subs_on,
            sub_lang: self.prefs.sub_lang.clone(),
            buffer_mib: self.prefs.buffer,
            region: self.prefs.region.clone(),
        };
        let (done, ctx) = self.jobs.sender();
        self.playback.run(move |player| {
            let (exit, ended) = watch::watch(player, &mut session);
            save_positions(&session.data, &ended.positions);
            if exit == Exit::Again {
                return exit;
            }
            let _ = done.send(Msg::PlaybackDone(ended));
            ctx.request_repaint();
            exit
        });
    }

    fn message(&mut self, msg: Msg) {
        let c = self.ctx();
        match msg {
            Msg::Page(generation, id, r) => {
                if generation == self.account_generation {
                    self.page_requests.remove(&(id.clone(), String::new()));
                    if let Ok(page) = &r {
                        self.learn_places(&page.tiles());
                    }
                    if id == ytc::feeds::HISTORY && self.syncs() {
                        self.history_came(r);
                        return;
                    }
                    let r = r.map(|mut page| {
                        if id == ytc::feeds::HOME {
                            set_continue_row(&mut page, self.unfinished());
                        }
                        page
                    });
                    self.tube.replace_page(&id, r);
                    if id == ytc::feeds::HOME {
                        self.prefetch_home();
                        self.prefetch_subscriptions();
                    }
                }
            }
            Msg::Refreshed(generation, r) => {
                if generation != self.account_generation {
                    return;
                }
                match r {
                    Ok(mut page) => {
                        self.learn_places(&page.tiles());
                        let unfinished = self.unfinished();
                        let kept = usize::from(!unfinished.is_empty());
                        set_continue_row(&mut page, unfinished);
                        self.home_prefetches = 0;
                        self.tube.on_refreshed(page, kept);
                        self.prefetch_home();
                    }
                    Err(e) => {
                        self.tube.refreshing = false;
                        self.toast(&e);
                    }
                }
            }
            Msg::HistorySent => {
                if self.tube.pages.contains_key(ytc::feeds::HISTORY) {
                    self.effect(Effect::Load(ytc::feeds::HISTORY.into()));
                }
            }
            Msg::More(generation, id, tok, r) => {
                if generation == self.account_generation {
                    self.page_requests.remove(&(id.clone(), tok.clone()));
                    match r {
                        Ok(p) => {
                            self.learn_places(&p.tiles());
                            let p = if id == ytc::feeds::HISTORY {
                                watched::in_rows(p)
                            } else {
                                p
                            };
                            self.tube.on_more(&id, &tok, p);
                            if id == ytc::feeds::HOME {
                                self.prefetch_home();
                            }
                        }
                        Err(e) => self.toast(&e),
                    }
                }
            }
            Msg::Search(generation, query, r) => {
                if search_matches(&self.tube, self.search_generation, generation, &query) {
                    self.tube.on_search(r);
                }
            }
            Msg::SearchMore(generation, r) => {
                if search_matches(
                    &self.tube,
                    self.search_generation,
                    generation,
                    &self.search_query,
                ) {
                    self.tube.on_search_more(r);
                }
            }
            Msg::Suggestions(q, s) => self.tube.on_suggestions(&q, s),
            Msg::Details(id, r) => self.tube.on_details(&id, r),
            Msg::Votes(id, v) => {
                if let Some(v) = v {
                    self.votes.insert(id, v);
                }
            }
            Msg::SignInCode(r) => self.tube.on_sign_in_code(r),
            Msg::SignedIn(r) => match r {
                Ok((refresh, access, expires_at)) => {
                    auth::remember_token(&refresh, &access, expires_at);
                    self.accounts.add(account::Account {
                        refresh_token: refresh.clone(),
                        ..account::Account::default()
                    });
                    self.reset_requests();
                    self.save_accounts();
                    self.toast("Signed in");
                    self.ask_name(refresh);
                    let c = self.ctx();
                    for e in self.tube.on_signed_in(Ok(()), c) {
                        self.effect(e);
                    }
                }
                Err(e) => {
                    for e in self.tube.on_signed_in(Err(e), c) {
                        self.effect(e);
                    }
                }
            },
            Msg::AccountName(refresh, n) => {
                if let Some((name, photo)) = n {
                    self.accounts.name(&refresh, name, photo);
                    self.save_accounts();
                }
            }
            Msg::Done(t) => self.toast(&t),
            Msg::Quiet => {}
            Msg::Image(url, path) => {
                self.fetching.remove(&url);
                self.pictures.insert(url, path);
            }
            Msg::Tools(r) => self.tools_came(r),
            Msg::PlaybackDone(ended) => {
                self.played(&ended);
                if let (Some(play), Some(phone)) = (self.cast_playing.take(), &self.phone) {
                    phone.ended(play, ended.finished);
                }
            }
            Msg::TvCode(r) => {
                if let (Ok(_), Some(phone)) = (&r, &self.phone) {
                    phone.try_now();
                }
                self.tube.on_tv_code(r);
            }
            Msg::Phone(ask) => self.phone_asks(ask),
        }
    }

    /// Be a screen that linked phones can play on.
    fn go_online(&mut self) {
        if self.phone.is_none() {
            let (tx, ctx) = self.jobs.sender();
            let ask = move |ask| {
                let _ = tx.send(Msg::Phone(ask));
                ctx.request_repaint();
            };
            let mpv = Box::new(self.playback.now_playing());
            self.phone = Some(phone::start(self.config.clone(), mpv, ask));
        }
    }

    fn phone_asks(&mut self, ask: phone::Ask) {
        match ask {
            phone::Ask::Play { play, id, start } => {
                self.cast = Some(Cast { play, id, start });
                // One screen: what plays makes room.
                if self.playback.active() {
                    self.playback.leave();
                }
            }
            phone::Ask::Stop => {
                self.cast = None;
                self.waiting.take_if(|w| w.cast.is_some());
                if self.cast_playing.is_some() {
                    self.playback.leave();
                }
            }
            phone::Ask::Say(text) => self.toast(&text),
        }
    }

    /// Play what the phone picked.
    fn play_cast(&mut self) {
        let Some(cast) = self.cast.take() else {
            return;
        };
        let tile = Tile {
            thumb: ytc::video_thumb(&cast.id),
            id: cast.id,
            ..Tile::default()
        };
        // The phone's queue decides what comes next.
        let autoplay = prefs::Autoplay::Off;
        if player::yt_dlp_path(&self.data).is_file() {
            self.start(tile, cast.start, Vec::new(), autoplay);
            self.cast_started(Some(cast.play));
        } else {
            self.wait_for_tools(Waiting {
                tile,
                start: cast.start,
                queue: Vec::new(),
                autoplay,
                cast: Some(cast.play),
            });
        }
    }

    fn cast_started(&mut self, play: Option<u64>) {
        if let (Some(play), Some(phone)) = (play, &self.phone) {
            self.cast_playing = Some(play);
            phone.started(play);
        }
    }

    fn played(&mut self, ended: &watch::Ended) {
        self.positions = player::load_positions(&self.data);
        for (id, ..) in &ended.positions {
            self.elsewhere.remove(id);
        }
        // What was picked in the player is kept for the next video.
        let before = self.prefs.clone();
        if let Some(height) = ended.quality.filter(|h| RESOLUTIONS.contains(h)) {
            self.prefs.max_height = height;
        }
        if let Some(subtitles) = &ended.subtitles {
            self.prefs.subs_on = subtitles.on;
            self.prefs.sub_lang.clone_from(&subtitles.lang);
        }
        if let Some(speed) = ended.speed
            && SPEEDS.iter().any(|x| (x - speed).abs() < 1e-6)
        {
            self.prefs.speed = speed;
        }
        if self.prefs != before {
            self.save_prefs();
        }
        // This PC's history is up to date at once. The account's loads again
        // when YouTube knows ([`Msg::HistorySent`]).
        if !self.syncs() && self.tube.pages.contains_key(ytc::feeds::HISTORY) {
            self.effect(Effect::Load(ytc::feeds::HISTORY.into()));
        }
        let home = ytc::feeds::HOME;
        if let Some(page) = self.tube.pages.get(home).and_then(|p| p.items().first()) {
            let mut page = page.clone();
            set_continue_row(&mut page, self.unfinished());
            self.tube.replace_page(home, Ok(page));
        }
    }

    fn reset_requests(&mut self) {
        self.account_generation += 1;
        self.search_generation += 1;
        self.page_requests.clear();
        self.home_prefetches = 0;
        self.elsewhere.clear();
        self.tube.refreshing = false;
    }

    /// The account's history. Without it, what was watched here.
    fn history_came(&mut self, r: Result<Page, String>) {
        let id = ytc::feeds::HISTORY;
        match r {
            Ok(page) => {
                let page = watched::in_rows(page);
                let old = self.tube.pages.get(id).and_then(|p| p.items().first());
                let page = match old {
                    Some(old) => watched::renewed(page, old),
                    None => page,
                };
                self.tube.replace_page(id, Ok(page));
            }
            Err(e) => {
                self.toast(&e);
                if !matches!(self.tube.pages.get(id), Some(Scan::Done(_))) {
                    self.history_of_this_pc();
                }
            }
        }
    }

    /// Show the first recommendations immediately, then fill out a short
    /// Home page without making the user wait at its last row.
    fn prefetch_home(&mut self) {
        if self.accounts.active().is_none() || self.home_prefetches >= 2 {
            return;
        }
        let Some(page) = self
            .tube
            .pages
            .get(ytc::feeds::HOME)
            .and_then(|p| p.items().first())
        else {
            return;
        };
        if page.shelves.len() >= 8 && page.tiles().len() >= 48 {
            return;
        }
        if let Some(token) = page.continuation.clone() {
            self.home_prefetches += 1;
            self.effect(Effect::LoadMore {
                browse_id: ytc::feeds::HOME.into(),
                token,
            });
        }
    }

    /// The slowest list: one request per channel. Ready before it is opened.
    fn prefetch_subscriptions(&mut self) {
        let id = ytc::feeds::SUBSCRIPTIONS;
        if self.accounts.active().is_some() && !self.tube.pages.contains_key(id) {
            self.tube.pages.insert(id.into(), Scan::Busy);
            self.effect(Effect::Load(id.into()));
        }
    }

    fn fetch_pictures(&mut self) {
        // The internet may have been away. Only what is on screen loads again.
        if self.pictures_again.elapsed() > TRY_AGAIN {
            self.pictures_again = Instant::now();
            self.pictures.retain(|_, file| file.is_some());
        }
        let wanted = std::mem::take(&mut *self.wanted.borrow_mut());
        for url in wanted {
            if self.pictures.contains_key(&url)
                || self.fetching.contains(&url)
                || self.fetching.len() >= PICTURE_JOBS
            {
                continue;
            }
            self.fetching.insert(url.clone());
            let cache = self.cache.clone();
            self.jobs.spawn(move || {
                let path = pictures::fetch_image(&cache, &url);
                Msg::Image(url, path)
            });
        }
    }

    /// Get the selected video's link before it is opened.
    fn fetch_ahead(&mut self) -> Option<Duration> {
        let tile = self.tube.focused()?;
        let ready = player::yt_dlp_path(&self.data).is_file();
        if !ready || tile.kind == ytc::Kind::Live || !tile.playable() {
            return None;
        }
        let format = player::format_string(self.prefs.max_height, self.prefs.codec, self.prefs.hdr);
        self.ahead
            .rest_on(links::Link::new(&self.data, &tile.id, &format), &self.data)
    }

    /// The network may be back. The message stays until a list comes.
    fn try_again(&mut self, ctx: &egui::Context) {
        let failed = |page: Option<&Scan<Page>>| {
            // Asking again does not bring a sign-in back.
            matches!(page, Some(Scan::Failed(e)) if e != account::SIGNED_OUT)
        };
        let id = match self.tube.screen() {
            Some(Screen::Page {
                browse_id, page, ..
            }) if failed(Some(page)) => browse_id.clone(),
            _ if failed(self.tube.current()) => {
                self.tube.section.browse_id().unwrap_or_default().into()
            }
            _ => return,
        };
        let left = TRY_AGAIN.saturating_sub(self.tried_again.elapsed());
        if left.is_zero() {
            self.tried_again = Instant::now();
            self.effect(Effect::Load(id));
        }
        ctx.request_repaint_after(left.max(Duration::from_secs(1)));
    }

    fn loading(&self) -> bool {
        matches!(self.tube.current(), Some(Scan::Busy))
            || self.tube.refreshing
            || matches!(self.tools, Scan::Busy)
            || matches!(
                self.tube.screen(),
                Some(
                    Screen::Page {
                        page: Scan::Busy,
                        ..
                    } | Screen::Search {
                        results: Scan::Busy,
                        ..
                    } | Screen::SignIn { .. }
                        | Screen::Menu {
                            details: Scan::Busy,
                            ..
                        }
                )
            )
    }
}

impl AppSection for YouTube {
    fn open(&mut self, _ctx: &egui::Context) {
        self.play_cast();
    }

    fn refuse(&mut self) {
        if let (Some(cast), Some(phone)) = (self.cast.take(), &self.phone) {
            phone.ended(cast.play, false);
        }
    }

    fn handle(&mut self, _ctx: &egui::Context, action: Action) -> Flow {
        if self.playback.active() {
            self.playback.key(action);
            return Flow::Stay;
        }
        if self.waiting.is_some() {
            match action {
                Action::Back => self.stop_waiting(),
                Action::Ok => self.get_tools(false),
                _ => {}
            }
            return Flow::Stay;
        }
        let c = self.ctx();
        let (positions, elsewhere) = (&self.positions, &self.elsewhere);
        let resumable =
            |id: &str| elsewhere.contains_key(id) || positions.iter().any(|(x, _)| x == id);
        for e in self.tube.handle(action, c, &resumable) {
            self.effect(e);
        }
        if std::mem::take(&mut self.leave) {
            Flow::Leave
        } else {
            Flow::Stay
        }
    }

    fn update(&mut self, ctx: &egui::Context) -> Flow {
        for msg in self.jobs.drain() {
            self.message(msg);
        }
        self.fetch_pictures();
        self.try_again(ctx);
        self.tend_tools(ctx);
        if !self.playback.active()
            && let Some(wait) = self.fetch_ahead()
        {
            ctx.request_repaint_after(wait);
        }
        match self.playback.finished() {
            Some(Exit::Home) if self.cast.is_none() => return Flow::Leave,
            Some(Exit::Failed(e)) => self.toast(&e),
            Some(Exit::Back | Exit::Home | Exit::Again) | None => {}
        }
        if let (
            Some(at),
            Some(Screen::TvCode {
                code: Scan::Done(_),
            }),
        ) = (self.tv_code_at, self.tube.screen())
        {
            let left = phone::CODE_LIFE.saturating_sub(at.elapsed());
            if left.is_zero() {
                self.effect(Effect::TvCode);
            } else {
                ctx.request_repaint_after(left);
            }
        }
        if self.cast.is_some() && !self.playback.active() {
            return Flow::Show;
        }
        Flow::Stay
    }

    fn draw(&mut self, c: &Canvas, now: f64) {
        self.on_screen = true;
        let pics = screens::Pics {
            images: &self.images,
            cache: &self.pictures,
            wanted: &self.wanted,
        };
        let view = screens::View {
            tube: &self.tube,
            accounts: &self.accounts,
            prefs: &self.prefs,
            pics: &pics,
            positions: &self.positions,
            votes: &self.votes,
            tools: &self.tools,
            step: tools::step(),
            toast: self.toast.is_some(),
            now,
        };
        match &self.waiting {
            Some(w) => screens::draw_waiting(c, &view, &w.tile),
            None => screens::draw(c, &view),
        }
        if let Some((text, until)) = &self.toast {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.toast = None;
            } else {
                widgets::toast(c, text, (left.as_secs_f32() / 0.3).min(1.0));
            }
        }
        if !self.wanted.borrow().is_empty() || self.toast.is_some() || self.loading() {
            c.ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn text_mode(&self) -> bool {
        !self.playback.active() && self.waiting.is_none() && self.tube.text_mode()
    }

    fn playing(&self) -> bool {
        self.playback.active()
    }
}

impl Drop for YouTube {
    fn drop(&mut self) {
        self.sign_in_wait.fetch_add(1, Ordering::SeqCst);
    }
}

fn player_config(data: &Path, tint: Rgb) -> tv_player::Config {
    let extra_args = match playback::script("cattube-osd.lua", OSD) {
        Ok(script) => watch::mpv_args(data, &script, tint),
        Err(e) => {
            tv_platform::log!("no control bar ({e})");
            Vec::new()
        }
    };
    tv_player::Config {
        extra_args,
        ..Default::default()
    }
}

/// How far a video was watched, on its tile.
fn show_progress(tile: &mut Tile, point: Checkpoint) {
    if point.finished {
        tile.progress = Some(1.0);
        tile.meta = "Watched".into();
    } else {
        tile.progress = point
            .duration
            .map(|d| (point.position / d).clamp(0.0, 1.0) as f32);
        tile.meta = format!("Resume at {}", player::position_clock(point.position));
    }
    if tile.badge.is_empty()
        && let Some(d) = point.duration
    {
        tile.badge = player::position_clock(d);
    }
}

/// Where YouTube says a video was left, when that is further than `here`.
/// Some videos only have the share that was watched. It is rounded, and never
/// under a tenth, so a place here that is close to it is the better one.
fn place_elsewhere(tile: &Tile, here: Option<Checkpoint>) -> Option<f64> {
    let share = f64::from(tile.progress?);
    let length = tile.seconds()?;
    let place = match tile.left_at {
        Some(place) => place,
        None if share > 0.101 => share * length,
        None => return None,
    };
    let nearly = here.is_some_and(|p| p.finished || p.position + length * 0.02 >= place);
    (tile.kind == ytc::Kind::Video && share < 0.95 && place >= 5.0 && !nearly).then_some(place)
}

/// The videos to go on with, newest first: watched for a while, and not
/// nearly to the end. `watched` gives every video with its place.
fn unfinished(watched: impl Iterator<Item = (Tile, Checkpoint)>) -> Vec<Tile> {
    watched
        .filter(|(tile, point)| {
            tile.kind == ytc::Kind::Video
                && !point.finished
                && point.position >= 30.0
                && point.duration.is_some_and(|d| point.position < d * 0.95)
        })
        .map(|(mut tile, point)| {
            show_progress(&mut tile, point);
            tile
        })
        .take(CONTINUE)
        .collect()
}

/// Put `tiles` in the first row of Home, in place of the one that is there.
fn set_continue_row(page: &mut Page, tiles: Vec<Tile>) {
    page.shelves.retain(|s| s.title != CONTINUE_TITLE);
    if !tiles.is_empty() {
        page.shelves.insert(
            0,
            ytc::Shelf {
                title: CONTINUE_TITLE.into(),
                tiles,
                ..ytc::Shelf::default()
            },
        );
    }
}

/// Unix time in seconds.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// What was searched lately, newest first.
fn recent_searches(data: &Path) -> Vec<String> {
    std::fs::read_to_string(data.join("searches.txt"))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(cattube_core::tube::RECENT_SEARCHES)
        .map(str::to_string)
        .collect()
}

fn search_matches(tube: &Tube, current: u64, received: u64, query: &str) -> bool {
    current == received
        && matches!(tube.screen(), Some(Screen::Search { osk, .. }) if osk.text().trim() == query.trim())
}

/// Add where videos stopped to `positions.conf`.
fn save_positions(data: &std::path::Path, ended: &[(String, f64, Option<f64>)]) {
    if ended.is_empty() {
        return;
    }
    let path = data.join("positions.conf");
    let mut list = std::fs::read_to_string(&path)
        .map(|t| player::parse_positions(&t))
        .unwrap_or_default();
    for (id, pos, _) in ended {
        player::remember(&mut list, id, *pos);
    }
    let _ = std::fs::create_dir_all(data);
    let _ = cattube_core::util::write_private(&path, &player::positions_text(&list));
}

#[cfg(test)]
mod tests {
    use super::*;
    use cattube_core::tube::Section;

    #[test]
    fn unfinished_videos_come_first_on_home() {
        let seen = |id: &str, position, finished| {
            let tile = Tile {
                id: id.into(),
                ..Tile::default()
            };
            let point = Checkpoint {
                position,
                duration: Some(600.0),
                finished,
            };
            (tile, point)
        };
        let list = [
            seen("going", 300.0, false),
            seen("just opened", 5.0, false),
            seen("nearly over", 590.0, false),
            seen("over", 300.0, true),
        ];
        let tiles = unfinished(list.into_iter());
        assert_eq!(tiles.len(), 1);
        assert_eq!(tiles[0].meta, "Resume at 5:00");
        assert_eq!((tiles[0].progress, &*tiles[0].badge), (Some(0.5), "10:00"));
        let mut page = Page {
            shelves: vec![ytc::Shelf::default()],
            ..Page::default()
        };
        set_continue_row(&mut page, tiles.clone());
        set_continue_row(&mut page, tiles);
        assert_eq!(page.shelves.len(), 2);
        assert_eq!(page.shelves[0].title, CONTINUE_TITLE);
        set_continue_row(&mut page, Vec::new());
        assert_eq!(page.shelves.len(), 1);
    }

    #[test]
    fn a_video_goes_on_from_the_other_device_when_that_is_further() {
        let tile = Tile {
            progress: Some(0.5),
            badge: "10:00".into(),
            ..Tile::default()
        };
        let here = |position, finished| {
            Some(Checkpoint {
                position,
                duration: Some(600.0),
                finished,
            })
        };
        assert_eq!(place_elsewhere(&tile, None), Some(300.0));
        assert_eq!(place_elsewhere(&tile, here(60.0, false)), Some(300.0));
        // The exact place here beats the rounded one.
        assert_eq!(place_elsewhere(&tile, here(292.0, false)), None);
        assert_eq!(place_elsewhere(&tile, here(500.0, false)), None);
        assert_eq!(place_elsewhere(&tile, here(600.0, true)), None);
        let start = Tile {
            progress: Some(0.1),
            ..tile.clone()
        };
        assert_eq!(place_elsewhere(&start, None), None);
        let exact = Tile {
            left_at: Some(12.0),
            ..start
        };
        assert_eq!(place_elsewhere(&exact, None), Some(12.0));
        let seen = Tile {
            progress: Some(1.0),
            ..tile
        };
        assert_eq!(place_elsewhere(&seen, None), None);
    }

    #[test]
    fn search_replies_follow_the_current_query_and_request() {
        let (mut tube, _) = Tube::open(Ctx::default());
        tube.header = true;
        tube.header_index = Section::ALL
            .iter()
            .position(|s| *s == Section::Search)
            .unwrap();
        tube.handle(Action::Ok, Ctx::default(), &|_| false);
        if let Some(Screen::Search { osk, .. }) = tube.stack.last_mut() {
            osk.set_text("new query");
        }
        assert!(search_matches(&tube, 2, 2, "new query"));
        assert!(!search_matches(&tube, 2, 1, "new query"));
        assert!(!search_matches(&tube, 2, 2, "old query"));
        tube.stack.pop();
        assert!(!search_matches(&tube, 2, 2, "new query"));
    }
}

/// Against the real YouTube: `cargo test -p tv-app live -- --ignored`.
/// Nothing is signed in and the user's own files are not touched.
#[cfg(test)]
mod live {
    use super::*;

    fn data() -> PathBuf {
        std::env::temp_dir().join("tv-youtube-live")
    }

    #[test]
    #[ignore = "needs the internet"]
    fn sign_in_gives_a_code() {
        let code = auth::sign_in_code("0123456789abcdef0123456789abcdef").unwrap();
        assert!(!code.user_code.is_empty() && code.url.contains("google.com"));
    }

    #[test]
    #[ignore = "needs the internet, downloads yt-dlp"]
    fn yt_dlp_is_unpacked_and_kept() {
        let first = Instant::now();
        println!(
            "{:?} in {:?}",
            tools::ensure(&data(), false).unwrap(),
            first.elapsed()
        );
        assert!(player::yt_dlp_dir(&data()).join("yt-dlp.exe").is_file());
        let kept = std::fs::read_to_string(data().join("yt-dlp.version")).unwrap();
        assert!(!kept.is_empty(), "the newest version is not known");
        let again = Instant::now();
        println!(
            "{:?} in {:?}",
            tools::ensure(&data(), true).unwrap(),
            again.elapsed()
        );
        assert!(
            again.elapsed() < Duration::from_secs(10),
            "downloaded twice"
        );
    }

    #[test]
    #[ignore = "needs the internet"]
    fn a_phone_gets_a_code() {
        let config = data().join("phone");
        let code = phone::code(&config).unwrap();
        assert_eq!(code.replace(' ', "").len(), 12);
        // The kept screen gets a new code.
        assert!(phone::is_set_up(&config));
        assert_ne!(phone::code(&config).unwrap(), code);
        let (tx, asks) = std::sync::mpsc::channel();
        let _phone = phone::start(config, Box::new(|| None), move |ask| {
            let _ = tx.send(ask);
        });
        // Online and nobody there: nothing is asked for.
        assert!(asks.recv_timeout(Duration::from_secs(5)).is_err());
    }

    #[test]
    #[ignore = "needs the internet"]
    fn lists_search_and_pictures() {
        let ctx = ytc::context("en", "HU");
        let home = api::page(&ctx, ytc::feeds::HOME, None).unwrap();
        assert!(home.tiles().iter().any(Tile::playable));
        let found = api::search(&ctx, "árvíztűrő tükörfúrógép", None).unwrap();
        let tile = found.tiles().into_iter().find(Tile::playable).unwrap();
        api::details(&ctx, &tile.id, None).unwrap();
        assert!(!api::suggestions("cica").is_empty());
        let blurred = format!("{}#blur", tile.thumb);
        let picture = pictures::fetch_image(&data().join("cache"), &blurred).unwrap();
        assert!(tv_ui::images::decode_png(&picture).is_some());
    }

    /// Opens a small window with sound.
    #[test]
    #[ignore = "needs the internet and mpv"]
    fn a_video_plays_and_back_leaves_it() {
        println!("{:?}", tools::ensure(&data(), false).unwrap());
        let mut config = player_config(&data(), (239, 68, 68));
        config.fullscreen = false;
        config
            .extra_args
            .extend(["--geometry=640x360".into(), "--volume=10".into()]);
        let mut player = tv_player::Player::new(config);
        player.start().unwrap();
        let client = player.client().unwrap().clone();
        let prefs = prefs::Prefs::default();
        let mut session = watch::Session {
            first: Tile {
                id: "aqz-KE-bpKQ".into(),
                title: "Big Buck Bunny".into(),
                ..Tile::default()
            },
            start: 30.0,
            queue: Vec::new(),
            ctx: ytc::context("en", "HU"),
            refresh: None,
            history_of: None,
            cache: data().join("cache"),
            data: data(),
            autoplay: prefs.autoplay,
            sponsorblock: Some(prefs.sb_categories),
            skip: prefs.skip,
            crashes: 0,
            max_height: 720,
            codec: prefs.codec,
            hdr: false,
            speed: 1.0,
            subs_on: false,
            sub_lang: prefs.sub_lang,
            buffer_mib: prefs.buffer,
            region: prefs.region,
        };
        let started = Instant::now();
        let viewer = std::thread::spawn(move || {
            let place = || {
                client
                    .get_property("time-pos")
                    .ok()
                    .and_then(|p| p.as_f64())
            };
            while place().is_none_or(|p| p < 33.0) && started.elapsed() < Duration::from_secs(60) {
                std::thread::sleep(Duration::from_millis(100));
            }
            println!("3 s played after {:?}", started.elapsed());
            // Back, as the remote sends it.
            let key = |k: &str| client.command(&["keypress".into(), k.into()]).unwrap();
            key("ESC");
        });
        let (exit, ended) = watch::watch(&mut player, &mut session);
        viewer.join().unwrap();
        assert_eq!(exit, Exit::Back);
        assert!(ended.positions[0].1 >= 33.0, "{ended:?}");
        assert!(player::checkpoint(&data(), "aqz-KE-bpKQ").is_some());
    }
}

/// Writes into the watch history of the account signed in on this PC, so it
/// is not one of the `live` tests: `cargo test -p tv-app with_account
/// -- --ignored --nocapture`.
#[cfg(test)]
mod with_account {
    use super::*;

    /// Big Buck Bunny "plays" for 45 seconds, and is left there.
    #[test]
    #[ignore = "needs a signed-in account, writes into its watch history"]
    fn the_account_history_gets_a_video_and_its_place() {
        const ID: &str = "aqz-KE-bpKQ";
        const START: f64 = 90.0;
        let accounts = account::load(&cattube_core::env::config_dir());
        let refresh = &accounts.active().expect("signed in").refresh_token;
        let ctx = ytc::context("en", "HU");
        let place = || {
            let page = api::page(&ctx, ytc::feeds::HISTORY, Some(refresh)).unwrap();
            let tile = page.tiles().into_iter().find(|t| t.id == ID);
            println!("{:?}", tile.as_ref().map(|t| (t.left_at, t.progress)));
            tile.and_then(|t| t.left_at).unwrap_or(0.0)
        };
        let (tx, sent) = std::sync::mpsc::sync_channel(1);
        let data = std::env::temp_dir().join("tv-youtube-history");
        std::fs::create_dir_all(&data).unwrap();
        let account = sync::Account {
            ctx: ctx.clone(),
            refresh: refresh.clone(),
            data: data.clone(),
            sent: Arc::new(move || {
                let _ = tx.send(());
            }),
        };
        let began = Instant::now();
        let mut report = sync::Reporter::start(&account, ID, START);
        while began.elapsed() < Duration::from_secs(45) {
            std::thread::sleep(Duration::from_millis(250));
            report.at(START + began.elapsed().as_secs_f64(), Some(635.0));
        }
        std::thread::sleep(Duration::from_secs(5));
        // While it plays: the place of the last regular report.
        assert!((place() - (START + 40.0)).abs() < 5.0);
        drop(report);
        sent.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(!data.join("unsent.conf").exists());
        std::thread::sleep(Duration::from_secs(5));
        assert!((place() - (START + 45.0)).abs() < 2.0);
    }

    #[test]
    #[ignore = "needs a signed-in account"]
    fn home_refreshes_with_other_videos_first() {
        let accounts = account::load(&cattube_core::env::config_dir());
        let refresh = accounts.active().map(|a| a.refresh_token.as_str());
        let ctx = ytc::context("en", "HU");
        let ids = |p: &Page| -> HashSet<String> { p.tiles().into_iter().map(|t| t.id).collect() };
        let seen = ids(&api::refreshed_home(&ctx, refresh, &HashSet::new()).unwrap());
        let began = Instant::now();
        let new = api::refreshed_home(&ctx, refresh, &seen).unwrap();
        let all = ids(&new);
        println!(
            "{} videos, then {} of which {} are new, in {:?}",
            seen.len(),
            all.len(),
            all.difference(&seen).count(),
            began.elapsed()
        );
        assert!(new.shelves[0].tiles.iter().any(|t| !seen.contains(&t.id)));
    }
}
