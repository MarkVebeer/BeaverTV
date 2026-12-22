//! One visit to the player: from the picked video until the viewer comes
//! back. It runs on the player's own thread and follows mpv there: the
//! SponsorBlock skips, what the control bar asks for (quality, comments,
//! chat, related videos), cut-out streams, and what plays next.
//!
//! The control bar is `assets/cattube-osd.lua`. It and this file talk with
//! mpv's script messages, all named `cattube-…`.

use super::extras::{self, CardPicture, Mpv, RelatedRequests};
use super::http::request;
use super::prefs::Autoplay;
use super::{api, links};
use crate::playback::Exit;
use cattube_core::player::{self, Codec};
use cattube_core::youtube::{self as yt, Tile};
use cattube_core::{community, watched};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tv_player::{EndReason, Event, Media, Player};

/// How long playback may wait for data with nothing arriving before the
/// video is loaded again from the same place.
const STALL: Duration = Duration::from_secs(30);
/// How long a jump may take. mpv does not count a jump that hangs as waiting
/// for data, so `STALL` never sees it.
const SEEK_STALL: Duration = Duration::from_secs(8);
/// How often one jump is tried again with a fresh video address.
const SEEK_RELOADS: u32 = 2;
/// How long finding and opening a video may take.
const OPEN: Duration = Duration::from_secs(60);
/// The Up next countdown.
const UP_NEXT: Duration = Duration::from_secs(5);
/// Seconds before the end when the next video's link is fetched.
const NEXT_LINK: f64 = 60.0;
/// How often the position is looked at.
const TICK: Duration = Duration::from_millis(400);

const NOT_LOADED: &str = "Could not load the video. Your place is saved.";

/// Everything a visit needs, copied from the app when it starts.
#[derive(Clone)]
pub struct Session {
    pub first: Tile,
    /// Where the first video starts (seconds).
    pub start: f64,
    /// Videos after this one (a playlist), in order.
    pub queue: Vec<Tile>,
    pub ctx: String,
    pub refresh: Option<String>,
    pub cache: PathBuf,
    pub data: PathBuf,
    pub autoplay: Autoplay,
    pub sponsorblock: Option<Vec<String>>,
    pub max_height: u32,
    pub codec: Codec,
    pub hdr: bool,
    pub speed: f64,
    pub subs_on: bool,
    pub sub_lang: String,
    pub buffer_mib: u32,
    /// For live chat ("US").
    pub region: String,
}

/// What a visit leaves behind for the app.
#[derive(Debug, Default)]
pub struct Ended {
    /// (video, position, duration) for every video that played.
    pub positions: Vec<(String, f64, Option<f64>)>,
    pub speed: Option<f64>,
    /// The last video ran to its end and nothing came after it.
    pub finished: bool,
}

/// The mpv options that hold for the app's whole run. The rest is set per
/// visit in [`prepare`].
pub fn mpv_args(data: &Path, osd_script: &Path, accent: (u8, u8, u8)) -> Vec<String> {
    let quoted = |p: &Path| cattube_core::mpv::option_value(&p.display().to_string());
    let (r, g, b) = accent;
    vec![
        // Keep the last frame up, so the end can be checked and Up next shown.
        "--keep-open=yes".into(),
        "--loop-file=no".into(),
        "--cache=yes".into(),
        // YouTube's video addresses only work a few seconds after they are
        // handed out (yt-dlp's "available_at"); until then they answer 403.
        // Ask again for up to 12 s instead of giving up.
        "--stream-lavf-o=reconnect=1,reconnect_on_http_error=403,reconnect_delay_max=12".into(),
        "--osd-duration=1500".into(),
        "--ytdl=yes".into(),
        format!("--script={}", osd_script.display()),
        format!(
            "--script-opts=ytdl_hook-ytdl_path={},ytdl_hook-try_ytdl_first=yes,cattube_osd-accent={r:02x}{g:02x}{b:02x},cattube_osd-position_dir={}",
            quoted(&links::program(data)),
            quoted(&data.join("positions")),
        ),
    ]
}

/// This visit's settings.
fn prepare(mpv: &Mpv, s: &Session) {
    let buffer = s.buffer_mib.clamp(16, 1024);
    mpv.set("demuxer-max-bytes", &format!("{buffer}MiB"));
    mpv.set(
        "demuxer-max-back-bytes",
        &format!("{}MiB", (buffer / 4).clamp(8, 256)),
    );
    mpv.set(
        "ytdl-format",
        &player::format_string(s.max_height, s.codec, s.hdr),
    );
    mpv.set("speed", &s.speed.clamp(0.25, 4.0).to_string());
    mpv.set("sid", if s.subs_on { "auto" } else { "no" });
    mpv.set("slang", &s.sub_lang);
    mpv.command(&[
        "change-list",
        "script-opts",
        "append",
        &format!("cattube_osd-auto_sub={}", s.sub_lang),
    ]);
    mpv.set_map("ytdl-raw-options", links::options(&s.data));
    // The window opens at once, with the spinner, while yt-dlp works.
    mpv.set("force-window", "immediate");
}

/// Plays until the viewer leaves or nothing is left to play.
pub fn watch(player: &mut Player, s: &Session) -> (Exit, Ended) {
    let mut ended = Ended::default();
    let _ = std::fs::create_dir_all(s.data.join("positions"));
    let exit = follow(player, s, &mut ended).unwrap_or_else(Exit::Failed);
    if let Ok(client) = player.client() {
        // Playback stops the video next, and then the window closes.
        Mpv(client.clone()).set("force-window", "no");
    }
    (exit, ended)
}

/// Why the opening video did not come up.
enum NotOpen {
    Left(Exit),
    Failed(String),
}

/// Loads a video and gives its id.
fn load(player: &mut Player, tile: &Tile, start: f64) -> Result<u64, String> {
    let title: String = tile
        .title
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect();
    let options = tv_player::PlayOptions {
        start,
        // Without one, the video's own title from yt-dlp shows.
        title: (!title.trim().is_empty()).then_some(title),
        ..Default::default()
    };
    player
        .play(Media::Url(&tile.watch_url()), &options)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "mpv is not installed".to_string(),
            _ => NOT_LOADED.to_string(),
        })
}

fn wait_open(player: &Player, id: u64) -> Result<(), NotOpen> {
    let deadline = Instant::now() + OPEN;
    while Instant::now() < deadline {
        match player.wait_event(TICK) {
            Some(Event::Loaded { id: i }) if i == id => return Ok(()),
            Some(Event::Back) => return Err(NotOpen::Left(Exit::Back)),
            Some(Event::Home) => return Err(NotOpen::Left(Exit::Home)),
            Some(Event::Ended {
                id: i,
                reason: EndReason::Failed(_),
                ..
            }) if i == id => return Err(NotOpen::Failed(NOT_LOADED.into())),
            Some(Event::Exited) => {
                return Err(NotOpen::Failed("The player closed by itself.".into()));
            }
            _ => {}
        }
    }
    Err(NotOpen::Failed(
        "The player took too long to start the video.".into(),
    ))
}

/// Loads a video again after it failed, with new stream addresses.
fn reload(player: &mut Player, s: &Session, tile: &Tile, start: f64) -> Result<u64, String> {
    links::forget(&s.data, &tile.id);
    load(player, tile, start)
}

/// Loads a video and waits for it, once more when that fails: a stream
/// address can be refused or run out, and a new one often works.
fn open(player: &mut Player, s: &Session, tile: &Tile, start: f64) -> Result<u64, NotOpen> {
    let mut last = NOT_LOADED.to_string();
    for _ in 0..2 {
        let id = load(player, tile, start).map_err(NotOpen::Failed)?;
        match wait_open(player, id) {
            Ok(()) => return Ok(id),
            Err(NotOpen::Failed(e)) => {
                links::forget(&s.data, &tile.id);
                last = e;
            }
            Err(left) => return Err(left),
        }
    }
    Err(NotOpen::Failed(last))
}

/// The video YouTube would play after this one.
fn suggested(s: &Session, id: String) -> Receiver<Option<Tile>> {
    let (tx, rx) = channel();
    let (ctx, refresh) = (s.ctx.clone(), s.refresh.clone());
    std::thread::spawn(move || {
        let next = api::details(&ctx, &id, refresh.as_deref())
            .ok()
            .and_then(|d| {
                let id = d.autoplay?;
                Some(
                    d.related
                        .into_iter()
                        .find(|t| t.id == id)
                        .unwrap_or_else(|| Tile {
                            thumb: yt::video_thumb(&id),
                            id,
                            title: "Next video".into(),
                            ..Default::default()
                        }),
                )
            });
        let _ = tx.send(next);
    });
    rx
}

fn sponsor_segments(s: &Session, id: &str) -> Receiver<Vec<community::Segment>> {
    let (tx, rx) = channel();
    let url = s
        .sponsorblock
        .as_ref()
        .and_then(|categories| community::segments_url(id, categories));
    if let Some(url) = url {
        std::thread::spawn(move || {
            // An error answer is also how "no segments" comes.
            let found = request(&url, None, None).map(|b| community::parse_segments(&b));
            let _ = tx.send(found.unwrap_or_default());
        });
    }
    rx
}

/// The script messages of one tick.
struct Messages(Vec<Vec<String>>);

impl Messages {
    fn last(&self, name: &str) -> Option<&[String]> {
        self.0
            .iter()
            .rev()
            .find(|m| m.first().is_some_and(|n| n == name))
            .map(|m| &m[1..])
    }

    /// The newest message's first argument.
    fn want(&self, name: &str) -> Option<&str> {
        self.last(name)?.first().map(String::as_str)
    }
}

fn picked_video(m: &Messages) -> Option<Tile> {
    let args = m.last("cattube-related-pick")?;
    let id = args.first().filter(|id| yt::is_video_id(id))?;
    let text = |i: usize| args.get(i).cloned().unwrap_or_default();
    Some(Tile {
        id: id.clone(),
        title: text(1),
        byline: text(2),
        thumb: yt::video_thumb(id),
        ..Tile::default()
    })
}

/// Watches for jumps that never arrive.
#[derive(Default)]
struct SeekWatch {
    /// Jumping since, to this place.
    since: Option<(Instant, f64)>,
    /// Reloads since playback last ran.
    reloads: u32,
}

#[derive(Debug, PartialEq)]
enum Jump {
    Fine,
    /// Load the video again at the place jumped to.
    Reload,
    GiveUp,
}

impl SeekWatch {
    /// One look at the player; `target` is where the jump goes.
    fn look(&mut self, seeking: bool, target: f64, now: Instant) -> Jump {
        if !seeking {
            *self = Self::default();
            return Jump::Fine;
        }
        match self.since {
            // Another press moves the target: the wait starts again.
            Some((since, to)) if (to - target).abs() < 0.01 => {
                if now.duration_since(since) < SEEK_STALL {
                    return Jump::Fine;
                }
                self.since = None;
                self.reloads += 1;
                if self.reloads > SEEK_RELOADS {
                    Jump::GiveUp
                } else {
                    Jump::Reload
                }
            }
            _ => {
                self.since = Some((now, target));
                Jump::Fine
            }
        }
    }
}

fn follow(player: &mut Player, s: &Session, ended: &mut Ended) -> Result<Exit, String> {
    let mpv = Mpv(player.client().map_err(|e| e.to_string())?.clone());
    prepare(&mpv, s);
    let mut queue = s.queue.clone();
    let mut history: Vec<Tile> = Vec::new();
    let mut cur = s.first.clone();
    let mut start = s.start;
    let related = Arc::new(RelatedRequests::default());

    'videos: loop {
        mpv.script("cattube-video", &[&cur.id]);
        mpv.script("cattube-segments", &[""]);
        mpv.script("cattube-chat-available", &["no"]);
        let mut id = match open(player, s, &cur, start) {
            Ok(id) => id,
            Err(NotOpen::Left(exit)) => return Ok(exit),
            Err(NotOpen::Failed(e)) => return Err(e),
        };
        if cur.title.is_empty() {
            // A phone sends only the id.
            cur.title = mpv.text("media-title").unwrap_or_default();
        }
        watched::record(&s.data, &cur);
        related.begin();

        // Network jobs never hold up Back or the control bar.
        let mut next = (s.autoplay == Autoplay::Next)
            .then(|| queue.first().cloned())
            .flatten();
        let mut next_job =
            (s.autoplay == Autoplay::Next && next.is_none()).then(|| suggested(s, cur.id.clone()));
        let segments_job = sponsor_segments(s, &cur.id);
        let width = mpv.number("osd-width").unwrap_or(1920.0);
        let picture_of = |t: &Option<Tile>| {
            t.as_ref()
                .map(|n| extras::card_picture(&s.cache, &n.id, width))
        };
        let mut picture_job = picture_of(&next);
        let mut picture: Option<CardPicture> = None;
        extras::episode_controls(&mpv, !history.is_empty(), next.is_some());

        // yt-dlp marks streams in the file's metadata.
        let live = cur.kind == yt::Kind::Live
            || mpv.text("metadata/by-key/ytdl_is_live").as_deref() == Some("true");
        let chat_token: Arc<Mutex<Option<String>>> = Arc::default();
        if live {
            extras::offer_chat(&mpv, &cur.id, &s.region, &chat_token);
        }
        // Stops the chat with the video, on every way out of this block.
        let chat = ChatSwitch(Arc::new(AtomicBool::new(false)));

        let mut segments: Vec<community::Segment> = Vec::new();
        let mut skipped: Vec<f64> = Vec::new();
        let mut place = (start, None::<f64>);
        // Where this video was last reloaded after a cut-out or a stall.
        let mut reloaded_at: Option<f64> = None;
        // Waiting for data since, at (position, cached up to).
        let mut stall: Option<(Instant, (f64, f64))> = None;
        let mut seeks = SeekWatch::default();
        let mut next_fetched = false;
        let mut interruption_shown = false;
        let mut card_until: Option<Instant> = None;

        loop {
            // ---- what happened
            let mut messages = Messages(Vec::new());
            let mut leave = None;
            let mut broken = None;
            let mut event = player.wait_event(TICK);
            while let Some(e) = event {
                match e {
                    Event::Back => leave = Some(Exit::Back),
                    Event::Home => leave = Some(Exit::Home),
                    Event::Message(m) => messages.0.push(m),
                    Event::Exited => broken = Some("The player closed by itself."),
                    Event::Ended {
                        id: i,
                        reason: EndReason::Failed(_),
                        ..
                    } if i == id => broken = Some(NOT_LOADED),
                    _ => {}
                }
                event = player.poll_event();
            }
            let state = player.state();
            if state.id == Some(id)
                && let Some(p) = state.position
            {
                place = (p, state.duration.filter(|d| *d > 0.0).or(place.1));
            }
            if leave.is_some() || broken.is_some() {
                ended.speed = mpv.number("speed").or(ended.speed);
                ended.positions.push((cur.id.clone(), place.0, place.1));
                return match broken {
                    Some(e) => Err(e.into()),
                    None => Ok(leave.unwrap_or(Exit::Back)),
                };
            }
            ended.speed = mpv.number("speed").or(ended.speed);

            // ---- finished jobs
            if let Some(found) = next_job.as_ref().and_then(|j| j.try_recv().ok()) {
                next = found;
                next_job = None;
                picture_job = picture_of(&next);
                extras::episode_controls(&mpv, !history.is_empty(), next.is_some());
            }
            if let Ok(found) = segments_job.try_recv() {
                segments = found;
                let marks: Vec<String> = segments
                    .iter()
                    .map(|x| format!("{:.1}-{:.1}", x.start, x.end))
                    .collect();
                mpv.script("cattube-segments", &[&marks.join(",")]);
            }
            if let Some(pic) = picture_job.as_ref().and_then(|j| j.try_recv().ok()) {
                picture = pic;
                picture_job = None;
                if card_until.is_some()
                    && let Some(p) = &picture
                {
                    let [path, w, h] = p.args();
                    mpv.card(&["thumb", &path, &w, &h]);
                }
            }

            // ---- the next video starts quicker with its link at hand
            if !next_fetched
                && let (Some(n), Some(d)) = (&next, place.1)
                && d - place.0 < NEXT_LINK
            {
                next_fetched = true;
                let format = mpv.text("ytdl-format").unwrap_or_default();
                if let Some(link) = links::Link::new(&s.data, &n.id, &format) {
                    links::fetch_soon(link, &s.data);
                }
            }

            // ---- SponsorBlock: jump over each segment once
            let playing = state.loaded && state.id == Some(id);
            if playing
                && let Some((to, category)) =
                    community::skip_at(&segments, place.0, place.1, &skipped)
            {
                if let Some(seg) = segments
                    .iter()
                    .find(|x| place.0 >= x.start && place.0 < x.end)
                {
                    skipped.push(seg.start);
                }
                let _ = player.seek_to(to);
                mpv.show(&format!(
                    "Skipped: {}",
                    community::category_label(&category)
                ));
            }

            // ---- what the control bar asks for
            if let Some(h) = messages
                .want("cattube-quality")
                .and_then(|h| h.parse::<u32>().ok())
            {
                mpv.set("ytdl-format", &player::format_string(h, s.codec, s.hdr));
                id = load(player, &cur, place.0)?;
                interruption_shown = false;
                stall = None;
                mpv.show(&format!("Quality: {}", player::resolution_label(h)));
            }
            match messages.want("cattube-chat") {
                Some("on") => {
                    let token = chat_token.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    if let Some(token) = token
                        && !chat.0.swap(true, Ordering::SeqCst)
                    {
                        extras::follow_chat(&mpv, token, s.region.clone(), chat.0.clone());
                    }
                }
                Some("off") => chat.0.store(false, Ordering::SeqCst),
                _ => {}
            }
            if let Some(page) = messages.want("cattube-comments") {
                extras::send_comments(&mpv, s, &cur.id, page);
            }
            if let Some(request) = messages
                .want("cattube-related")
                .filter(|r| (1..=20).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_digit()))
            {
                extras::send_related(&mpv, s, &cur.id, request, &related);
            }

            // ---- jumps that hang
            if playing && !live {
                let seeking = mpv.flag("seeking") == Some(true);
                match seeks.look(seeking, place.0, Instant::now()) {
                    Jump::Fine => {}
                    Jump::Reload => {
                        stall = None;
                        interruption_shown = false;
                        id = reload(player, s, &cur, place.0)?;
                        continue;
                    }
                    Jump::GiveUp => {
                        ended.positions.push((cur.id.clone(), place.0, place.1));
                        return Err("Could not jump there. Your place is saved.".into());
                    }
                }
            }

            // ---- cut-out and stalled streams
            let waiting =
                !live && playing && !state.paused && mpv.flag("paused-for-cache") == Some(true);
            if waiting {
                let mark = (place.0, mpv.number("demuxer-cache-time").unwrap_or(-1.0));
                let moved = stall.is_none_or(|(_, seen)| {
                    (seen.0 - mark.0).abs() >= 0.01 || (seen.1 - mark.1).abs() >= 0.01
                });
                if moved {
                    stall = Some((Instant::now(), mark));
                }
            } else {
                stall = None;
            }
            let stalled = stall.is_some_and(|(since, _)| since.elapsed() >= STALL);
            let back = messages.want("cattube-episode") == Some("prev");
            let jump = match messages.want("cattube-episode") {
                Some("next") => next.clone(),
                Some("prev") => history.pop(),
                _ => None,
            }
            .or_else(|| picked_video(&messages));
            let at_end = playing && mpv.flag("eof-reached") == Some(true);
            let interrupted = at_end && !live && player::premature_eof(place.0, place.1);
            if (interrupted || stalled) && jump.is_none() {
                if player::may_recover(place.0, reloaded_at) {
                    // The watch address is resolved again, for fresh streams.
                    reloaded_at = Some(place.0);
                    stall = None;
                    interruption_shown = false;
                    id = reload(player, s, &cur, place.0)?;
                    continue;
                }
                if stalled {
                    ended.positions.push((cur.id.clone(), place.0, place.1));
                    return Err("Stream interrupted. Your place is saved.".into());
                }
                if !interruption_shown {
                    mpv.show("Stream interrupted. Your place is saved.");
                    interruption_shown = true;
                }
            }

            // ---- the end of the video
            let finished = at_end && !interrupted;
            if !finished && card_until.take().is_some() {
                mpv.card(&["hide"]);
            }
            if finished && jump.is_none() {
                if s.autoplay == Autoplay::Loop {
                    skipped.clear();
                    let _ = player.seek_to(0.0);
                    let _ = player.set_paused(false);
                    continue;
                }
                if next_job.is_none() && card_until.is_none() {
                    mpv.osd("cattube-finished", &[&cur.id]);
                    let Some(n) = &next else {
                        ended.positions.push((cur.id.clone(), place.0, place.1));
                        // The message above is saved by the control bar.
                        std::thread::sleep(Duration::from_millis(100));
                        ended.finished = true;
                        return Ok(Exit::Back);
                    };
                    let mut card = vec![
                        "next".to_string(),
                        n.title.clone(),
                        UP_NEXT.as_secs().to_string(),
                    ];
                    card.extend(picture.iter().flat_map(CardPicture::args));
                    let card: Vec<&str> = card.iter().map(String::as_str).collect();
                    mpv.card(&card);
                    card_until = Some(Instant::now() + UP_NEXT);
                }
            }
            let answer = messages.want("cattube-card-result");
            if let Some(until) = card_until {
                if matches!(answer, Some("cancel" | "stop")) {
                    ended.positions.push((cur.id.clone(), place.0, place.1));
                    return Ok(Exit::Back);
                }
                let left = until.saturating_duration_since(Instant::now());
                mpv.card(&["count", &left.as_secs().to_string()]);
            }

            // ---- on to another video
            let go = jump.or_else(|| {
                card_until
                    .filter(|until| Instant::now() >= *until || answer == Some("play"))
                    .and(next.clone())
            });
            if let Some(n) = go {
                mpv.card(&["hide"]);
                ended.positions.push((cur.id.clone(), place.0, place.1));
                if back {
                    queue.insert(0, cur);
                } else {
                    history.push(cur);
                    if queue.first().is_some_and(|q| q.id == n.id) {
                        queue.remove(0);
                    }
                }
                cur = n;
                start = 0.0;
                continue 'videos;
            }
        }
    }
}

struct ChatSwitch(Arc<AtomicBool>);

impl Drop for ChatSwitch {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(list: &[&[&str]]) -> Messages {
        Messages(
            list.iter()
                .map(|m| m.iter().map(|s| s.to_string()).collect())
                .collect(),
        )
    }

    #[test]
    fn the_newest_message_counts() {
        let m = messages(&[
            &["cattube-quality", "720"],
            &["cattube-input"],
            &["cattube-quality", "1080"],
        ]);
        assert_eq!(m.want("cattube-quality"), Some("1080"));
        assert_eq!(m.want("cattube-input"), None);
        assert_eq!(m.want("cattube-chat"), None);
    }

    #[test]
    fn a_hanging_jump_is_reloaded_then_given_up() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let mut w = SeekWatch::default();
        assert_eq!(w.look(true, 300.0, at(0)), Jump::Fine);
        // Pressing on moves the target and restarts the wait.
        assert_eq!(w.look(true, 310.0, at(7)), Jump::Fine);
        assert_eq!(w.look(true, 310.0, at(14)), Jump::Fine);
        assert_eq!(w.look(true, 310.0, at(15)), Jump::Reload);
        // The reloaded video hangs at the same place.
        assert_eq!(w.look(true, 310.0, at(20)), Jump::Fine);
        assert_eq!(w.look(true, 310.0, at(28)), Jump::Reload);
        assert_eq!(w.look(true, 310.0, at(30)), Jump::Fine);
        assert_eq!(w.look(true, 310.0, at(38)), Jump::GiveUp);
        // Once it plays, the next jump has all its tries again.
        assert_eq!(w.look(false, 311.0, at(40)), Jump::Fine);
        assert_eq!(w.look(true, 900.0, at(41)), Jump::Fine);
        assert_eq!(w.look(true, 900.0, at(49)), Jump::Reload);
    }

    #[test]
    fn only_real_videos_can_be_picked() {
        let pick = |id| picked_video(&messages(&[&["cattube-related-pick", id, "Title"]]));
        let tile = pick("dQw4w9WgXcQ").unwrap();
        assert_eq!((tile.title.as_str(), tile.byline.as_str()), ("Title", ""));
        assert_eq!(pick("--script=x"), None);
    }

    #[test]
    fn mpv_gets_our_yt_dlp_and_colour() {
        let args = mpv_args(Path::new("data"), Path::new("osd.lua"), (255, 0, 16));
        let opts = args
            .iter()
            .find(|a| a.starts_with("--script-opts="))
            .unwrap();
        assert!(opts.contains("yt-dlp.exe"));
        assert!(opts.contains("cattube_osd-accent=ff0010"));
    }
}
