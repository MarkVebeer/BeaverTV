//! YouTube's lists, search and actions, as the signed-in account or without
//! one. The formats are in `cattube_core::youtube`.

use super::auth::{bearer, token};
use super::http::{As, STRANGE, fetch_many, request, request_as};
use super::now;
use crate::lists;
use cattube_core::youtube::{self as yt, Details, Page, Rating};
use cattube_core::{community, mpv, subs, sync};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

/// A refreshed Home has at least this many videos that were not there before,
/// if YouTube gives as many within `REFRESH_PAGES` answers.
const FRESH: usize = 24;
const REFRESH_PAGES: usize = 3;
/// The name of [`home`]'s answer among the kept ones.
const KEPT: &str = "home";

pub fn page(ctx: &str, browse_id: &str, refresh: Option<&str>) -> Result<Page, String> {
    if browse_id == yt::feeds::HOME && refresh.is_none() {
        return explore(ctx);
    }
    yt::parse_page(&browse(ctx, browse_id, refresh)?).ok_or_else(|| STRANGE.into())
}

fn browse(ctx: &str, browse_id: &str, refresh: Option<&str>) -> Result<String, String> {
    let t = token(refresh)?;
    let body = yt::browse_body(ctx, browse_id).ok_or("That can't be opened")?;
    request(&yt::endpoint_url("browse"), Some(&body), t.as_deref())
}

/// Home of the signed-in account `owner`. The answer is kept in `cache` for
/// [`last_home`].
pub fn home(ctx: &str, refresh: &str, cache: &Path, owner: &str) -> Result<Page, String> {
    let reply = browse(ctx, yt::feeds::HOME, Some(refresh))?;
    let home = parse_home(&reply).ok_or(STRANGE)?;
    // Not known yet right after the sign-in.
    if !owner.is_empty() {
        lists::keep(cache, owner, &[(KEPT.to_string(), reply)].into());
    }
    Ok(home)
}

/// What [`home`] showed the last time.
pub fn last_home(cache: &Path, owner: &str) -> Option<Page> {
    if owner.is_empty() {
        return None;
    }
    let mut home = parse_home(lists::kept(cache, owner)?.get(KEPT)?)?;
    // More of it would not fit to the new one, which is on its way.
    home.continuation = None;
    (!home.shelves.is_empty()).then_some(home)
}

fn parse_home(reply: &str) -> Option<Page> {
    let mut home = yt::parse_page(reply)?;
    yt::tidy_home(&mut home);
    Some(home)
}

/// Home anew, with the videos in `seen` behind the others. YouTube decides
/// what it recommends, and often repeats itself: then more is fetched.
pub fn refreshed_home(
    ctx: &str,
    refresh: Option<&str>,
    seen: &HashSet<String>,
) -> Result<Page, String> {
    let mut home = page(ctx, yt::feeds::HOME, refresh)?;
    yt::tidy_home(&mut home);
    for _ in 1..REFRESH_PAGES {
        let fresh = home
            .tiles()
            .iter()
            .filter(|t| !seen.contains(&t.id))
            .count();
        let Some(token) = home.continuation.clone().filter(|_| fresh < FRESH) else {
            break;
        };
        // The list so far is good enough when this fails.
        let Ok(mut next) = more(ctx, &token, refresh) else {
            break;
        };
        yt::tidy_home(&mut next);
        home.shelves.append(&mut next.shelves);
        home.continuation = next.continuation;
    }
    if home.shelves.is_empty() {
        return Err(STRANGE.into());
    }
    yt::fresh_first(&mut home, seen);
    Ok(home)
}

/// See [`sync::signature_timestamp`]. Asked for once a day: the script is
/// large.
pub fn player_timestamp() -> Result<u32, String> {
    static KNOWN: Mutex<Option<(u32, u64)>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((stamp, since)) = *known
        && now().saturating_sub(since) < 24 * 60 * 60
    {
        return Ok(stamp);
    }
    let changed = || "YouTube's player has changed".to_string();
    let page = request(sync::PLAYER_PAGE, None, None)?;
    let script = request(&sync::player_script(&page).ok_or_else(changed)?, None, None)?;
    let stamp = sync::signature_timestamp(&script).ok_or_else(changed)?;
    *known = Some((stamp, now()));
    Ok(stamp)
}

/// Where to report that the account watches this video.
pub fn tracking(ctx: &str, id: &str, refresh: &str) -> Result<sync::Tracking, String> {
    let t = bearer(refresh)?;
    let body = sync::player_body(ctx, id, player_timestamp()?).ok_or("not a video")?;
    let reply = request(&yt::endpoint_url("player"), Some(&body), Some(&t))?;
    sync::parse_tracking(&reply).ok_or_else(|| "YouTube gave no address for reports".into())
}

/// A page of a video's comments: the first (`token` empty) or the next.
pub fn comments(
    ctx: &str,
    id: &str,
    token_: &str,
    refresh: Option<&str>,
) -> Result<yt::Comments, String> {
    let t = token(refresh)?;
    let first;
    // A video without comments has no token for them.
    let token_ = if token_.is_empty() {
        let body = yt::next_body(ctx, id).ok_or("not a video")?;
        let reply = request(&yt::endpoint_url("next"), Some(&body), t.as_deref())?;
        let Some(token) = yt::comments_token(&reply) else {
            return Ok(yt::Comments::default());
        };
        first = token;
        first.as_str()
    } else {
        token_
    };
    let body = yt::continuation_body(ctx, token_).ok_or("bad continuation")?;
    let reply = request(&yt::endpoint_url("next"), Some(&body), t.as_deref())?;
    yt::parse_comments(&reply).ok_or_else(|| STRANGE.into())
}

/// A live video's chat token (None: not live, or no chat).
pub fn live_chat_token(id: &str, region: &str) -> Option<String> {
    let ctx = yt::web_context("en", region);
    let body = yt::next_body(&ctx, id)?;
    let reply = request_as(&yt::endpoint_url("next"), Some(&body), None, As::Web).ok()?;
    yt::live_chat_token(&reply)
}

/// The chat messages since `token` (and the next token).
pub fn live_chat(token_: &str, region: &str) -> Result<yt::Chat, String> {
    let ctx = yt::web_context("en", region);
    let body = yt::continuation_body(&ctx, token_).ok_or("bad continuation")?;
    let reply = request_as(
        &yt::endpoint_url("live_chat/get_live_chat"),
        Some(&body),
        None,
        As::Web,
    )?;
    yt::parse_live_chat(&reply).ok_or_else(|| "The chat has ended".into())
}

/// Subscriptions as a row per channel you follow, the newest first
/// (`cattube_core::subs`).
pub fn subscriptions(ctx: &str, refresh: Option<&str>) -> Result<Page, String> {
    let (channels, uploads) = subscription_feeds(ctx, refresh)?;
    Ok(subs::rows(&channels, &uploads))
}

/// The channels you follow, and each one's newest uploads from its public
/// feed (fetched a dozen at a time).
pub fn subscription_feeds(
    ctx: &str,
    refresh: Option<&str>,
) -> Result<(Vec<yt::Tile>, Vec<Vec<subs::Upload>>), String> {
    let mut list = page(ctx, yt::feeds::CHANNELS, refresh)?;
    let mut channels: Vec<yt::Tile> = Vec::new();
    for _ in 0..20 {
        for t in list.tiles() {
            if t.kind == yt::Kind::Channel
                && subs::feed_url(&t.id).is_some()
                && !channels.iter().any(|c| c.id == t.id)
            {
                channels.push(t);
            }
        }
        let Some(c) = list.continuation.clone() else {
            break;
        };
        list = more(ctx, &c, refresh)?;
    }
    let now = now() as i64;
    let urls: Vec<String> = channels
        .iter()
        .filter_map(|c| subs::feed_url(&c.id))
        .collect();
    let uploads: Vec<Vec<subs::Upload>> = fetch_many(&urls)
        .iter()
        .map(|xml| subs::parse_feed(xml, now))
        .collect();
    if !channels.is_empty() && uploads.iter().all(Vec::is_empty) {
        return Err(STRANGE.into());
    }
    Ok((channels, uploads))
}

/// Home, signed out: YouTube's topic channels, fetched side by side.
fn explore(ctx: &str) -> Result<Page, String> {
    let handles: Vec<_> = yt::feeds::TOPICS
        .iter()
        .map(|(name, id)| {
            let (ctx, id) = (ctx.to_string(), id.to_string());
            (*name, std::thread::spawn(move || page(&ctx, &id, None)))
        })
        .collect();
    let mut topics = Vec::new();
    let mut error = None;
    for (name, h) in handles {
        match h.join() {
            Ok(Ok(p)) => topics.push((name, p)),
            Ok(Err(e)) => error = Some(e),
            Err(_) => {}
        }
    }
    let p = yt::explore(topics, 2);
    match (p.shelves.is_empty(), error) {
        (true, Some(e)) => Err(e),
        _ => Ok(p),
    }
}

pub fn more(ctx: &str, token_: &str, refresh: Option<&str>) -> Result<Page, String> {
    let t = token(refresh)?;
    let body = yt::continuation_body(ctx, token_).ok_or("bad continuation")?;
    let reply = request(&yt::endpoint_url("browse"), Some(&body), t.as_deref())?;
    yt::parse_page(&reply).ok_or_else(|| STRANGE.into())
}

/// The next results of a search (its continuation).
pub fn search_more(ctx: &str, token_: &str, refresh: Option<&str>) -> Result<Page, String> {
    let t = token(refresh)?;
    let body = yt::continuation_body(ctx, token_).ok_or("bad continuation")?;
    let reply = request(&yt::endpoint_url("search"), Some(&body), t.as_deref())?;
    yt::parse_page(&reply).ok_or_else(|| STRANGE.into())
}

pub fn search(ctx: &str, q: &str, refresh: Option<&str>) -> Result<Page, String> {
    let t = token(refresh)?;
    let reply = request(
        &yt::endpoint_url("search"),
        Some(&yt::search_body(ctx, q)),
        t.as_deref(),
    )?;
    yt::parse_page(&reply).ok_or_else(|| STRANGE.into())
}

pub fn suggestions(q: &str) -> Vec<String> {
    request(&yt::suggest_url(q), None, None)
        .map(|b| yt::parse_suggestions(&b))
        .unwrap_or_default()
}

pub fn details(ctx: &str, id: &str, refresh: Option<&str>) -> Result<Details, String> {
    let t = token(refresh)?;
    let body = yt::next_body(ctx, id).ok_or("not a video")?;
    let reply = request(&yt::endpoint_url("next"), Some(&body), t.as_deref())?;
    yt::parse_details(&reply).ok_or_else(|| STRANGE.into())
}

pub fn rate(ctx: &str, id: &str, r: Rating, refresh: &str) -> Result<(), String> {
    let t = bearer(refresh)?;
    let (url, body) = yt::rate(ctx, id, r).ok_or("not a video")?;
    request(&url, Some(&body), Some(&t)).map(|_| ())
}

pub fn subscribe(ctx: &str, channel: &str, on: bool, refresh: &str) -> Result<(), String> {
    let t = bearer(refresh)?;
    let (url, body) = yt::subscribe(ctx, channel, on).ok_or("not a channel")?;
    request(&url, Some(&body), Some(&t)).map(|_| ())
}

pub fn watch_later(ctx: &str, id: &str, refresh: &str) -> Result<(), String> {
    let t = bearer(refresh)?;
    let body = format!(
        "{{\"context\":{ctx},\"playlistId\":\"WL\",\"actions\":[{{\"addedVideoId\":{},\"action\":\"ACTION_ADD_VIDEO\"}}]}}",
        mpv::json_string(id)
    );
    request(
        &yt::endpoint_url("browse/edit_playlist"),
        Some(&body),
        Some(&t),
    )
    .map(|_| ())
}

/// Like and dislike counts (Return YouTube Dislike).
pub fn votes(id: &str) -> Option<(u64, u64)> {
    request(&community::votes_url(id), None, None)
        .ok()
        .and_then(|b| community::parse_votes(&b))
}
