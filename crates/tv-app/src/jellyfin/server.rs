//! Requests to the Jellyfin server. They block, so they run on background
//! threads. The API itself (addresses, bodies, answers) is in
//! `catfyn_core::jellyfin`; this file sends them and collects the results.
//! From Catfyn (MIT, see `crates/catfyn-core/LICENSE`).

use super::http::{self, Ask, Failure};
use crate::lists::{self, Answers};
use catfyn_core::fin::{self, HomeData, Row};
use catfyn_core::jellyfin::{self as jf, About, Account, Flag, Item, Quick, Report, Server};
use catfyn_core::quality::{self, Quality, Source};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Rows on the home page hold this many titles.
const ROW_ITEMS: usize = 16;
/// Search results of one kind.
const FOUND: usize = 30;
/// "Latest in …" rows, one per library.
const LATEST_ROWS: usize = 5;
/// How often to ask whether the Quick Connect code is approved.
const QUICK_POLL: Duration = Duration::from_secs(3);
pub const CODE_EXPIRED: &str = "The code has expired";
const NOT_JELLYFIN: &str = "There is no Jellyfin at this address";

/// An answer, or why there is none.
pub type Reply<T> = Result<T, Failure>;

/// A request before there is an account.
fn anonymous(device: &str, url: &str, ask: Ask) -> Reply<String> {
    http::request(url, ask, &jf::headers(device, None))
        .map(text)
        .map_err(|e| match e.status {
            // Every Jellyfin has the pages that are asked for here.
            Some(404) => Failure::says(404, NOT_JELLYFIN),
            _ => e,
        })
}

/// A request with the account's token.
fn call(device: &str, a: &Account, url: &str, ask: Ask) -> Reply<String> {
    http::request(url, ask, &jf::headers(device, Some(&a.token))).map(text)
}

/// Only a sign-in that is no longer good gets 401 for the user's own pages.
/// For others the user may lack a permission.
fn own_page(device: &str, a: &Account, url: &str) -> Reply<String> {
    call(device, a, url, Ask::Get).map_err(|e| match e.status {
        Some(401) => Failure::says(401, fin::EXPIRED),
        _ => e,
    })
}

fn text(body: Vec<u8>) -> String {
    String::from_utf8_lossy(&body).into_owned()
}

/// Whether the server is there and still knows the user.
pub fn signed_in(device: &str, a: &Account) -> Reply<()> {
    own_page(device, a, &jf::user_url(a)).map(|_| ())
}

/// Items of a list request, marked with the server they came from.
fn items(device: &str, a: &Account, url: &str) -> Reply<Vec<Item>> {
    listed(a, &call(device, a, url, Ask::Get)?)
}

fn listed(a: &Account, body: &str) -> Reply<Vec<Item>> {
    // Another program can answer in the server's place.
    let mut list = jf::parse_items(body)
        .map_err(|_| Failure::says(200, "The answer was not from a Jellyfin server"))?;
    for item in &mut list {
        item.server = a.server.clone();
    }
    Ok(list)
}

pub fn login(device: &str, server: &Server, user: &str, password: &str) -> Reply<Account> {
    let body = jf::login_body(user, password);
    let url = jf::login_url(&server.address);
    let reply = anonymous(device, &url, Ask::Post(&body)).map_err(|e| match e.status {
        Some(401) => Failure::says(401, fin::WRONG_PASSWORD),
        _ => e,
    })?;
    account(server, &reply)
}

/// The account in the server's answer to a sign-in.
fn account(server: &Server, reply: &str) -> Reply<Account> {
    let (user_id, user_name, token) =
        jf::parse_login(reply).ok_or_else(|| Failure::says(200, NOT_JELLYFIN))?;
    Ok(Account {
        server: server.address.clone(),
        server_name: server.name.clone(),
        user_id,
        user_name,
        token,
        ..Account::default()
    })
}

/// The server forgets this sign-in.
pub fn sign_out(device: &str, a: &Account) -> Reply<()> {
    call(device, a, &jf::logout_url(a), Ask::Post("")).map(|_| ())
}

/// Get a Quick Connect code. `None`: this server has it turned off.
pub fn quick_start(device: &str, server: &Server) -> Reply<Option<Quick>> {
    let enabled = jf::quick_enabled_url(&server.address);
    match anonymous(device, &enabled, Ask::Get)?.trim() {
        "true" => {}
        "false" => return Ok(None),
        _ => return Err(Failure::says(200, NOT_JELLYFIN)),
    }
    let start = jf::quick_start_url(&server.address);
    let reply = anonymous(device, &start, Ask::Post(""))?;
    jf::parse_quick(&reply)
        .map(Some)
        .ok_or_else(|| Failure::says(200, "The server gave no code"))
}

/// Wait until the user approves the code, then sign in. `None`: `stop` was
/// set before that.
pub fn quick_finish(
    device: &str,
    server: &Server,
    quick: &Quick,
    stop: &AtomicBool,
) -> Option<Reply<Account>> {
    let started = Instant::now();
    loop {
        std::thread::sleep(QUICK_POLL);
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let secret = &quick.secret;
        let account = match quick_approved(device, server, secret) {
            Ok(true) => quick_login(device, server, secret).map(Some),
            Ok(false) => Ok(None),
            Err(e) => Err(e),
        };
        match account {
            Ok(Some(account)) => return Some(Ok(account)),
            Ok(None) => {}
            Err(e) => match e.status {
                // The server forgets a code that has expired.
                Some(404) => return Some(Err(Failure::says(404, CODE_EXPIRED))),
                Some(status @ 400..500) => {
                    let text = "The server did not accept the code";
                    return Some(Err(Failure::says(status, text)));
                }
                // The server may come back while the code is still good.
                _ => {}
            },
        }
        if started.elapsed() > jf::QUICK_LIFETIME {
            return Some(Err(Failure::says(404, CODE_EXPIRED)));
        }
    }
}

fn quick_approved(device: &str, server: &Server, secret: &str) -> Reply<bool> {
    let url = jf::quick_state_url(&server.address);
    let url = format!("{url}?{}", jf::quick_query(secret));
    let reply = anonymous(device, &url, Ask::Get)?;
    Ok(jf::parse_quick(&reply).is_some_and(|q| q.approved))
}

fn quick_login(device: &str, server: &Server, secret: &str) -> Reply<Account> {
    let body = jf::quick_login_body(secret);
    let url = jf::quick_login_url(&server.address);
    let reply = anonymous(device, &url, Ask::Post(&body))?;
    account(server, &reply)
}

// ------------------------------------------------------------------ browse

/// Everything the first screen shows. The answers are kept in `cache` for
/// [`last_home`], unless the account is incognito.
pub fn home(device: &str, a: &Account, cache: &Path) -> Reply<HomeData> {
    let answers = Mutex::new(Answers::new());
    let home = home_from(a, &|url| {
        let body = own_page(device, a, url)?;
        let mut answers = answers.lock().unwrap_or_else(|e| e.into_inner());
        answers.insert(url.into(), body.clone());
        Ok(body)
    })?;
    if !a.incognito {
        let answers = answers.into_inner().unwrap_or_else(|e| e.into_inner());
        lists::keep(cache, &owner(a), &answers);
    }
    Ok(home)
}

/// What [`home`] showed the last time.
pub fn last_home(a: &Account, cache: &Path) -> Option<HomeData> {
    let answers = lists::kept(cache, &owner(a)).filter(|_| !a.incognito)?;
    let answer = |url: &str| {
        let missing = || Failure::says(404, "not kept");
        answers.get(url).cloned().ok_or_else(missing)
    };
    home_from(a, &answer).ok()
}

fn owner(a: &Account) -> String {
    format!("{} {}", a.user_id, a.server)
}

/// A row that the server cannot make, or not in time, is left empty. Without
/// any row the server is gone, and there is no answer at all.
fn home_from(a: &Account, ask: &(dyn Fn(&str) -> Reply<String> + Sync)) -> Reply<HomeData> {
    let libraries = jf::video_libraries(listed(a, &ask(&jf::views_url(a))?)?);
    let row = |url: String| {
        move || match ask(&url).and_then(|body| listed(a, &body)) {
            Err(e) if e.status.is_none() => Err(e),
            list => Ok(list.unwrap_or_default()),
        }
    };
    std::thread::scope(|s| {
        let resume = s.spawn(row(jf::resume_url(a, ROW_ITEMS)));
        let next_up = s.spawn(row(jf::next_up_url(a, ROW_ITEMS)));
        let latest: Vec<_> = libraries
            .iter()
            // New collections hold films that are in their own library's row.
            .filter(|l| !l.holds_collections())
            .take(LATEST_ROWS)
            .map(|l| {
                let list = s.spawn(row(jf::latest_url(a, &l.id, ROW_ITEMS)));
                (l.name.clone(), list)
            })
            .collect();
        let ended = |row: std::thread::ScopedJoinHandle<_>| row.join().unwrap_or(Ok(Vec::new()));
        let (resume, next_up) = (ended(resume), ended(next_up));
        let latest: Vec<_> = latest
            .into_iter()
            .map(|(name, list)| (name, ended(list)))
            .collect();
        if next_up.is_err() && latest.iter().all(|(_, list)| list.is_err()) {
            resume.as_ref().map_err(Clone::clone)?;
        }
        Ok(HomeData {
            resume: resume.unwrap_or_default(),
            next_up: next_up.unwrap_or_default(),
            latest: latest
                .into_iter()
                .map(|(name, list)| {
                    let mut list = list.unwrap_or_default();
                    // Photos and the like do not open here.
                    list.retain(|i| i.kind() != jf::Kind::Other);
                    (name, list)
                })
                .collect(),
            libraries: libraries.clone(),
        })
    })
}

/// Every title of a library, asked for in parts.
pub fn library(device: &str, a: &Account, lib: &Item) -> Reply<Vec<Item>> {
    let mut all: Vec<Item> = Vec::new();
    loop {
        let url = if lib.holds_collections() {
            jf::collections_url(a, all.len())
        } else {
            jf::library_url(a, &lib.id, all.len())
        };
        let part = items(device, a, &url)?;
        let last = part.len() < jf::LIST_PART;
        // A server that starts over again would never end.
        let again = part.first().map(|i| &i.id) == all.first().map(|i| &i.id);
        if again && !all.is_empty() {
            return Ok(all);
        }
        all.extend(part);
        if last {
            return Ok(all);
        }
    }
}

/// What is in a collection.
pub fn collection(device: &str, a: &Account, id: &str) -> Reply<Vec<Item>> {
    items(device, a, &jf::collection_url(a, id))
}

/// Titles with `text` in their name, a row for each kind that has some.
pub fn search(device: &str, a: &Account, text: &str) -> Reply<Vec<Row>> {
    const KINDS: [(&str, &str); 4] = [
        ("Films", "Movie,Video,MusicVideo"),
        ("Series", "Series"),
        ("Collections", "BoxSet"),
        ("Episodes", "Episode"),
    ];
    std::thread::scope(|s| {
        let rows = KINDS.map(|(title, types)| {
            let url = jf::search_url(a, text, types, FOUND);
            (title, s.spawn(move || items(device, a, &url)))
        });
        let mut found = Vec::new();
        for (title, answer) in rows {
            let items = answer.join().unwrap_or(Ok(Vec::new()))?;
            if !items.is_empty() {
                found.push(Row {
                    title: title.into(),
                    items,
                    libraries: false,
                });
            }
        }
        Ok(found)
    })
}

pub fn seasons(device: &str, a: &Account, series: &str) -> Reply<Vec<Item>> {
    items(device, a, &jf::seasons_url(a, series))
}

pub fn episodes(device: &str, a: &Account, series: &str, season: &str) -> Reply<Vec<Item>> {
    items(device, a, &jf::episodes_url(a, series, season))
}

/// One item with the user's own data (position, watched), and who made it.
pub fn item(device: &str, a: &Account, id: &str) -> Reply<(Item, About)> {
    let body = call(device, a, &jf::item_url(a, id), Ask::Get)?;
    let mut item = jf::parse_single_item(&body)
        .ok_or_else(|| Failure::says(200, "The server did not describe this title"))?;
    item.server = a.server.clone();
    Ok((item, jf::parse_about(&body)))
}

/// Titles like this one.
pub fn similar(device: &str, a: &Account, id: &str) -> Reply<Vec<Item>> {
    items(device, a, &jf::similar_url(a, id, ROW_ITEMS))
}

/// Set or take away a mark (watched, favorite).
pub fn mark(device: &str, a: &Account, item: &str, flag: Flag, on: bool) -> Reply<()> {
    let url = jf::mark_url(a, item, flag);
    let ask = if on { Ask::Post("") } else { Ask::Delete };
    call(device, a, &url, ask).map(|_| ())
}

/// What came of asking for a picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picture {
    /// The path of its file.
    Here(String),
    /// The server has none.
    Missing,
    /// The server did not answer. It can later.
    Later,
}

/// Download a picture into the cache. Pictures need no sign-in.
pub fn fetch_image(cache: &Path, url: &str) -> Picture {
    let path = jf::image_cache_path(cache, url);
    if !crate::cache::cached(&path) {
        if !catfyn_core::mpv::is_playable_url(url) {
            return Picture::Missing;
        }
        let picture = match http::request(url, Ask::Get, &[]) {
            // A server can send its own file instead of what was asked for.
            Ok(body) if body.starts_with(b"\xff\xd8\xff") || body.starts_with(b"\x89PNG") => body,
            Err(e) if e.status.is_none_or(|s| s >= 500) => return Picture::Later,
            _ => return Picture::Missing,
        };
        if let Err(e) = keep(&path, &picture) {
            tv_platform::log!("could not keep a picture: {e}");
            return Picture::Later;
        }
    }
    Picture::Here(path.to_string_lossy().into_owned())
}

/// Write a file in one step: nobody finds half a picture.
fn keep(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::sync::atomic::AtomicU64;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}-{n}.part", std::process::id()));
    std::fs::write(&tmp, data)
        .and_then(|()| std::fs::rename(&tmp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
}

// ---------------------------------------------------------------- playback

/// What the player needs to open an item.
pub struct Stream {
    /// The item as the server knows it now, with the latest position.
    pub item: Item,
    pub url: String,
    pub subs: Vec<jf::ExternalSub>,
    /// Why the server did not answer, if it did not.
    pub trouble: Option<String>,
    /// The file itself, if the server described it.
    pub source: Option<Source>,
    /// When the server converts the video for us.
    pub conversion: Option<Conversion>,
    /// A smaller video was wanted, and the server has none.
    pub refused: bool,
}

pub struct Conversion {
    /// The server's name for it.
    pub session: String,
    /// The sound that is in it. The others are not.
    pub sound: Option<i64>,
}

/// How the viewer wants it.
#[derive(Debug, Clone, Default)]
pub struct Wish {
    pub quality: Quality,
    /// The language of the sound.
    pub language: Option<String>,
    /// This sound, whatever its language.
    pub sound: Option<i64>,
    /// Dolby sound goes to an amplifier.
    pub amplifier: bool,
}

/// Look an item up for playing. Without an answer it still plays, from what
/// the list said. The server converts it only when it is larger than wished.
pub fn stream(device: &str, a: &Account, item: &Item, wish: &Wish) -> Stream {
    std::thread::scope(|s| {
        let fresh = s.spawn(|| self::item(device, a, &item.id));
        // Subtitle files the server keeps next to the video. The tracks
        // inside the video need nothing.
        let ask = |body: &str| {
            let url = jf::playback_info_url(a, &item.id);
            call(device, a, &url, Ask::Post(body))
        };
        let info = ask(&jf::playback_info_body(a));
        let trouble = info.as_ref().err().map(|e| e.text.clone());
        let info = info.unwrap_or_default();
        let source = quality::parse_source(&info);
        let mut url = jf::stream_url(a, &item.id);
        let mut subs = jf::parse_external_subs(a, &info);
        let mut conversion = None;
        let mut refused = false;
        if let Some(source) = source.as_ref().filter(|s| !wish.quality.fits(s)) {
            let sound = sound(source, wish);
            let body = quality::convert_body(a, source, wish.quality, sound, wish.amplifier);
            let reply = ask(&body).unwrap_or_default();
            if let Some(converted) = quality::parse_converted(a, &reply) {
                url = converted.url;
                // All of them now, also the ones inside the file.
                subs = jf::parse_external_subs(a, &reply);
                for sub in &mut subs {
                    sub.chosen = sub.index.is_some() && sub.index == source.default_subtitle;
                }
                conversion = Some(Conversion {
                    session: converted.session,
                    sound,
                });
            } else {
                tv_platform::log!("the server does not convert {}", item.id);
                refused = true;
            }
        }
        Stream {
            item: match fresh.join() {
                Ok(Ok((fresh, _))) => fresh,
                _ => item.clone(),
            },
            url,
            subs,
            trouble,
            source,
            conversion,
            refused,
        }
    })
}

/// Which sound goes into a converted video.
fn sound(source: &Source, wish: &Wish) -> Option<i64> {
    let picked = wish
        .sound
        .filter(|i| source.sounds.iter().any(|s| s.index == *i));
    let by_language = || Some(source.sound_in(wish.language.as_deref()?)?.index);
    picked.or_else(by_language).or(source.default_sound)
}

/// The server need not go on with a conversion.
pub fn stop_converting(device: &str, a: &Account, session: &str) {
    let url = quality::stop_converting_url(a, device, session);
    let _ = call(device, a, &url, Ask::Delete);
}

/// The user's language and subtitle settings on the server. As the first
/// request of a playback it also tells whether the server is there.
pub fn play_prefs(device: &str, a: &Account) -> Reply<jf::PlayPrefs> {
    match own_page(device, a, &jf::user_url(a)) {
        Err(e) if matches!(e.status, None | Some(401)) => Err(e),
        body => Ok(body
            .map(|body| jf::parse_play_prefs(&body))
            .unwrap_or_default()),
    }
}

/// Every episode of a series, in order.
pub fn series_episodes(device: &str, a: &Account, series: &str) -> Reply<Vec<Item>> {
    items(device, a, &jf::series_episodes_url(a, series))
}

/// The server's markers in a video, for example where the credits start.
pub fn segments(device: &str, a: &Account, item: &str) -> Option<String> {
    call(device, a, &jf::segments_url(a, item), Ask::Get).ok()
}

/// `session` is that of the conversion, or empty.
pub fn report(
    device: &str,
    a: &Account,
    item: &str,
    kind: Report,
    pos: f64,
    paused: bool,
    session: &str,
) -> Reply<()> {
    let (url, body) = jf::report(a, kind, item, pos, paused, session);
    call(device, a, &url, Ask::Post(&body)).map(|_| ())
}

#[cfg(test)]
#[path = "server_test.rs"]
mod tests;
