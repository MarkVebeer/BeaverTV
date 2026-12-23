//! Requests to the Jellyfin server. They block, so they run on background
//! threads. The API itself (addresses, bodies, answers) is in
//! `catfyn_core::jellyfin`; this file sends them and collects the results.
//! From Catfyn (MIT, see `crates/catfyn-core/LICENSE`).

use super::http::{self, Ask};
use catfyn_core::fin::{HomeData, Row};
use catfyn_core::jellyfin::{self as jf, About, Account, Flag, Item, Quick, Report, Server};
use catfyn_core::quality::{self, Quality, Source};
use std::path::Path;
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
const EXPIRED: &str = "The code has expired";

/// A request before there is an account.
fn anonymous(device: &str, url: &str, ask: Ask) -> Result<String, String> {
    http::request(url, ask, &jf::headers(device, None)).map(text)
}

/// A request with the account's token.
fn call(device: &str, a: &Account, url: &str, ask: Ask) -> Result<String, String> {
    http::request(url, ask, &jf::headers(device, Some(&a.token)))
        .map(text)
        .map_err(|e| {
            if e == jf::friendly_error("401") {
                // Here it is the saved sign-in, not something just typed.
                "This sign-in has expired. Add the account again in the settings".into()
            } else {
                e
            }
        })
}

fn text(body: Vec<u8>) -> String {
    String::from_utf8_lossy(&body).into_owned()
}

/// Items of a list request, marked with the server they came from.
fn items(device: &str, a: &Account, url: &str) -> Result<Vec<Item>, String> {
    let body = call(device, a, url, Ask::Get)?;
    let mut list = jf::parse_items(&body).map_err(|e| e.to_string())?;
    for item in &mut list {
        item.server = a.server.clone();
    }
    Ok(list)
}

pub fn login(device: &str, server: &Server, user: &str, password: &str) -> Result<Account, String> {
    let body = jf::login_body(user, password);
    let reply = anonymous(device, &jf::login_url(&server.address), Ask::Post(&body))?;
    account(server, &reply)
}

/// The account in the server's answer to a sign-in.
fn account(server: &Server, reply: &str) -> Result<Account, String> {
    let (user_id, user_name, token) =
        jf::parse_login(reply).ok_or("The server did not accept that")?;
    Ok(Account {
        server: server.address.clone(),
        server_name: server.name.clone(),
        user_id,
        user_name,
        token,
        ..Account::default()
    })
}

/// Get a Quick Connect code. `None`: this server has it turned off.
pub fn quick_start(device: &str, server: &Server) -> Result<Option<Quick>, String> {
    let enabled = jf::quick_enabled_url(&server.address);
    if anonymous(device, &enabled, Ask::Get)?.trim() != "true" {
        return Ok(None);
    }
    let start = jf::quick_start_url(&server.address);
    let reply = anonymous(device, &start, Ask::Post(""))?;
    jf::parse_quick(&reply)
        .map(Some)
        .ok_or_else(|| "The server gave no code".into())
}

/// Wait until the user approves the code, then sign in. `None`: `stop` was
/// set before that.
pub fn quick_finish(
    device: &str,
    server: &Server,
    quick: &Quick,
    stop: &AtomicBool,
) -> Option<Result<Account, String>> {
    let started = Instant::now();
    loop {
        std::thread::sleep(QUICK_POLL);
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        match quick_approved(device, server, &quick.secret) {
            Ok(true) => return Some(quick_login(device, server, &quick.secret)),
            Ok(false) => {}
            // The server forgets a code that has expired.
            Err(e) if e == jf::friendly_error("404") => return Some(Err(EXPIRED.into())),
            // The network may come back while the code is still good.
            Err(_) => {}
        }
        if started.elapsed() > jf::QUICK_LIFETIME {
            return Some(Err(EXPIRED.into()));
        }
    }
}

fn quick_approved(device: &str, server: &Server, secret: &str) -> Result<bool, String> {
    let url = jf::quick_state_url(&server.address);
    let url = format!("{url}?{}", jf::quick_query(secret));
    let reply = anonymous(device, &url, Ask::Get)?;
    Ok(jf::parse_quick(&reply).is_some_and(|q| q.approved))
}

fn quick_login(device: &str, server: &Server, secret: &str) -> Result<Account, String> {
    let body = jf::quick_login_body(secret);
    let url = jf::quick_login_url(&server.address);
    let reply = anonymous(device, &url, Ask::Post(&body))?;
    account(server, &reply)
}

// ------------------------------------------------------------------ browse

/// Everything the first screen shows. A failing optional row is left empty;
/// only an unreachable server is an error.
pub fn home(device: &str, a: &Account) -> Result<HomeData, String> {
    let libraries = jf::video_libraries(items(device, a, &jf::views_url(a))?);
    let row = |url: String| move || items(device, a, &url).unwrap_or_default();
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
        Ok(HomeData {
            resume: resume.join().unwrap_or_default(),
            next_up: next_up.join().unwrap_or_default(),
            latest: latest
                .into_iter()
                .map(|(name, list)| (name, list.join().unwrap_or_default()))
                .collect(),
            libraries: libraries.clone(),
        })
    })
}

pub fn library(device: &str, a: &Account, lib: &Item) -> Result<Vec<Item>, String> {
    let url = if lib.holds_collections() {
        jf::collections_url(a)
    } else {
        jf::library_url(a, &lib.id)
    };
    items(device, a, &url)
}

/// What is in a collection.
pub fn collection(device: &str, a: &Account, id: &str) -> Result<Vec<Item>, String> {
    items(device, a, &jf::collection_url(a, id))
}

/// Titles with `text` in their name, a row for each kind that has some.
pub fn search(device: &str, a: &Account, text: &str) -> Result<Vec<Row>, String> {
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
            let items = answer
                .join()
                .unwrap_or_else(|_| Err("The search did not work".into()))?;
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

pub fn seasons(device: &str, a: &Account, series: &str) -> Result<Vec<Item>, String> {
    items(device, a, &jf::seasons_url(a, series))
}

pub fn episodes(
    device: &str,
    a: &Account,
    series: &str,
    season: &str,
) -> Result<Vec<Item>, String> {
    items(device, a, &jf::episodes_url(a, series, season))
}

/// One item with the user's own data (position, watched), and who made it.
pub fn item(device: &str, a: &Account, id: &str) -> Option<(Item, About)> {
    let body = call(device, a, &jf::item_url(a, id), Ask::Get).ok()?;
    let mut item = jf::parse_single_item(&body)?;
    item.server = a.server.clone();
    Some((item, jf::parse_about(&body)))
}

/// Titles like this one. Nothing on an error: the page is fine without.
pub fn similar(device: &str, a: &Account, id: &str) -> Vec<Item> {
    items(device, a, &jf::similar_url(a, id, ROW_ITEMS)).unwrap_or_default()
}

/// Set or take away a mark (watched, favorite).
pub fn mark(device: &str, a: &Account, item: &str, flag: Flag, on: bool) -> Result<(), String> {
    let url = jf::mark_url(a, item, flag);
    let ask = if on { Ask::Post("") } else { Ask::Delete };
    call(device, a, &url, ask).map(|_| ())
}

/// Download a picture into the cache; returns the PNG's path. Pictures need
/// no sign-in.
pub fn fetch_image(cache: &Path, url: &str) -> Option<String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path = jf::image_cache_path(cache, url);
    if !crate::cache::cached(&path) {
        std::fs::create_dir_all(path.parent()?).ok()?;
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_extension(format!("{}-{n}.part", std::process::id()));
        let loaded = catfyn_core::mpv::is_playable_url(url)
            && http::request(url, Ask::Get, &[]).is_ok_and(|png| std::fs::write(&tmp, png).is_ok())
            && std::fs::rename(&tmp, &path).is_ok();
        if !loaded {
            let _ = std::fs::remove_file(&tmp);
            return None;
        }
    }
    Some(path.to_string_lossy().into_owned())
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
        let trouble = info.as_ref().err().cloned();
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
            item: fresh
                .join()
                .ok()
                .flatten()
                .map_or_else(|| item.clone(), |(fresh, _)| fresh),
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
/// The user's language and subtitle settings on the server.
pub fn play_prefs(device: &str, a: &Account) -> jf::PlayPrefs {
    call(device, a, &jf::user_url(a), Ask::Get)
        .map(|body| jf::parse_play_prefs(&body))
        .unwrap_or_default()
}

/// Every episode of a series, in order.
pub fn series_episodes(device: &str, a: &Account, series: &str) -> Result<Vec<Item>, String> {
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
) {
    let (url, body) = jf::report(a, kind, item, pos, paused, session);
    let _ = call(device, a, &url, Ask::Post(&body));
}

#[cfg(test)]
#[path = "server_test.rs"]
mod tests;
