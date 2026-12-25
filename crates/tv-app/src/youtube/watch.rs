//! One visit to the player: from the picked video until the viewer comes
//! back. It runs on the player's own thread and follows mpv there: the
//! SponsorBlock skips, what the control bar asks for (quality, comments,
//! chat, related videos), streams that get stuck, and what plays next.
//!
//! A video is loaded again for a new quality and when it gets stuck
//! ([`super::rescue`]). It goes on from the same place. For a new quality the
//! old one plays until the new link is there, and stays if there is none.
//!
//! The control bar is `assets/cattube-osd.lua`. It and this file talk with
//! mpv's script messages, all named `cattube-…`.

use super::extras::{self, CardPicture, Mpv, RelatedRequests};
use super::http::request;
use super::prefs::Autoplay;
use super::rescue::{Remedy, Rescue, SeekWatch, Slowness, lower};
use super::sync;
use super::{api, http, links, tools};
use crate::playback::{Exit, mpv_is_gone, wait_for};
use crate::skip::{self, Skipper, Step};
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
const STALL: Duration = Duration::from_secs(15);
/// How often the player may crash in one visit.
const CRASHES: u32 = 3;
/// How long finding and opening a video may take.
const OPEN: Duration = Duration::from_secs(60);
/// A live stream that ends again this soon after it was loaded again is over.
const LIVE_AGAIN: Duration = Duration::from_secs(90);
/// The Up next countdown.
const UP_NEXT: Duration = Duration::from_secs(5);
/// Seconds before the end when the next video's link is fetched.
const NEXT_LINK: f64 = 60.0;
/// How often the video is asked for while there is no internet, and how many
/// times before giving up.
const ONLINE_AGAIN: Duration = Duration::from_secs(5);
const ONLINE_TRIES: u32 = 60;
/// How often a message that stays is shown again.
const REMIND: Duration = Duration::from_secs(2);
/// How often the position is looked at.
const TICK: Duration = Duration::from_millis(250);

const OFFLINE: &str = "No internet connection. Waiting for it…";
const NOT_LOADED: &str = "Could not load the video. Your place is saved";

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
    /// Who gets the video in their history, when that is wanted.
    pub history_of: Option<sync::Account>,
    pub cache: PathBuf,
    pub data: PathBuf,
    pub autoplay: Autoplay,
    pub sponsorblock: Option<Vec<String>>,
    pub skip: skip::Mode,
    pub max_height: u32,
    pub codec: Codec,
    pub hdr: bool,
    pub speed: f64,
    pub subs_on: bool,
    pub sub_lang: String,
    pub buffer_mib: u32,
    /// For live chat ("US").
    pub region: String,
    /// How often mpv has gone away by itself in this visit.
    pub crashes: u32,
}

/// What a visit leaves behind for the app.
#[derive(Debug, Default)]
pub struct Ended {
    /// (video, position, duration) for every video that played.
    pub positions: Vec<(String, f64, Option<f64>)>,
    pub speed: Option<f64>,
    /// The quality and subtitles picked in the player.
    pub quality: Option<u32>,
    pub subtitles: Option<Subtitles>,
    /// The last video ran to its end and nothing came after it.
    pub finished: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Subtitles {
    pub on: bool,
    pub lang: String,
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
        // After a pause for data, wait for more than the usual second of it,
        // or the next pause follows at once.
        "--cache-pause-wait=3".into(),
        // YouTube's video addresses only work a few seconds after they are
        // handed out (yt-dlp's "available_at"); until then they answer 403.
        // Ask again for up to 12 s instead of giving up.
        "--stream-lavf-o=reconnect=1,reconnect_on_http_error=403,reconnect_delay_max=12".into(),
        "--osd-duration=1500".into(),
        "--ytdl=yes".into(),
        format!("--script={}", osd_script.display()),
        format!(
            "--script-opts=ytdl_hook-ytdl_path={},ytdl_hook-try_ytdl_first=yes,ytdl_hook-all_formats=no,cattube_osd-accent={r:02x}{g:02x}{b:02x},cattube_osd-position_dir={}",
            quoted(&links::program(data)),
            quoted(&data.join("positions")),
        ),
    ]
}

/// This visit's settings.
fn prepare(mpv: &Mpv, s: &Session) {
    // From 1440p on, the same time takes twice the space and more.
    let large = s.max_height == 0 || s.max_height > 1080;
    let buffer = (s.buffer_mib * if large { 2 } else { 1 }).clamp(16, 2048);
    mpv.set("demuxer-max-bytes", &format!("{buffer}MiB"));
    mpv.set(
        "demuxer-max-back-bytes",
        &format!("{}MiB", (buffer / 4).clamp(8, 256)),
    );
    mpv.set("ytdl-format", &format(s, s.max_height));
    // A graphics driver is what most likely ends mpv.
    mpv.set("hwdec", if s.crashes > 1 { "no" } else { "auto-safe" });
    mpv.set("speed", &s.speed.clamp(0.25, 4.0).to_string());
    captions(mpv, s);
    mpv.set_map("ytdl-raw-options", links::options(&s.data));
    // The window opens at once, with the spinner, while yt-dlp works.
    mpv.set("force-window", "immediate");
}

fn format(s: &Session, height: u32) -> String {
    player::format_string(height, s.codec, s.hdr)
}

/// Which automatic captions the control bar gets, and whether it turns them
/// on.
fn captions(mpv: &Mpv, s: &Session) {
    let on = if s.subs_on { "yes" } else { "no" };
    for option in [
        format!("cattube_osd-auto_sub={}", s.sub_lang),
        format!("cattube_osd-subs_on={on}"),
    ] {
        mpv.command(&["change-list", "script-opts", "append", &option]);
    }
}

/// Plays until the viewer leaves or nothing is left to play. After
/// [`Exit::Again`], `s` says where to go on in a new mpv.
pub fn watch(player: &mut Player, s: &mut Session) -> (Exit, Ended) {
    let mut ended = Ended::default();
    let _ = std::fs::create_dir_all(s.data.join("positions"));
    let related = Arc::new(RelatedRequests::default());
    let exit = follow(player, s, &mut ended, &related).unwrap_or_else(Exit::Failed);
    // Its pictures are large.
    related.begin();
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
    /// mpv is gone or hangs.
    Crashed,
}

/// Loads a video and gives its id.
fn load(player: &mut Player, s: &Session, tile: &Tile, start: f64) -> Result<u64, NotOpen> {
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
        // The track that was picked in the last video has another number here.
        options: vec![
            ("sid".into(), if s.subs_on { "auto" } else { "no" }.into()),
            ("slang".into(), s.sub_lang.clone()),
        ],
        ..Default::default()
    };
    player
        .play(Media::Url(&tile.watch_url()), &options)
        .map_err(|e| {
            if mpv_is_gone(&e) {
                NotOpen::Crashed
            } else {
                NotOpen::Failed(NOT_LOADED.into())
            }
        })
}

fn wait_open(player: &Player, id: u64, s: &Session, tile: &Tile) -> Result<(), NotOpen> {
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
            }) if i == id => {
                let why = links::reason(&s.data, &tile.id);
                return Err(NotOpen::Failed(why.unwrap_or(NOT_LOADED).into()));
            }
            Some(Event::Exited) => return Err(NotOpen::Crashed),
            _ => {}
        }
    }
    Err(NotOpen::Failed(
        "The player took too long to start the video".into(),
    ))
}

/// Loads a video and waits for it. When that fails it is tried with new
/// stream addresses, in a lower quality, and with a newer yt-dlp. `height`
/// is the quality it plays in then.
fn open(
    player: &mut Player,
    mpv: &Mpv,
    s: &Session,
    tile: &Tile,
    start: f64,
    height: &mut u32,
) -> Result<u64, NotOpen> {
    let mut last = NOT_LOADED.to_string();
    for attempt in 0..4 {
        match attempt {
            0 => {}
            1 => mpv.show("Trying again…"),
            2 => {
                let less = match *height {
                    0 | 1440.. => 1080,
                    h => lower(h).unwrap_or(h),
                };
                mpv.set("ytdl-format", &format(s, less));
                *height = less;
            }
            _ => {
                // YouTube may have changed something that yt-dlp knows by now.
                mpv.show("Updating the player…");
                let data = s.data.clone();
                let _progress = ToolsProgress::show(mpv);
                match wait_for(player, move || tools::update_after_failure(&data)) {
                    Ok(true) => {}
                    Ok(false) => break,
                    Err(left) => return Err(NotOpen::Left(left)),
                }
            }
        }
        let id = load(player, s, tile, start)?;
        match wait_open(player, id, s, tile) {
            Ok(()) => return Ok(id),
            Err(NotOpen::Failed(e)) => {
                tv_platform::log!("video {} did not open ({attempt}): {e}", tile.id);
                links::forget(&s.data, &tile.id);
                last = e;
                // No quality helps when YouTube says why.
                if links::reason(&s.data, &tile.id).is_some() {
                    break;
                }
            }
            Err(other) => return Err(other),
        }
    }
    Err(NotOpen::Failed(last))
}

/// A new quality, while the old one still plays.
struct Change {
    height: u32,
    /// The viewer wants it, so it is kept for the next time.
    picked: bool,
    /// Whether there is a link for it.
    ready: Receiver<bool>,
}

fn change_to(s: &Session, id: &str, height: u32, picked: bool) -> Option<Change> {
    let link = links::Link::new(&s.data, id, &format(s, height))?;
    let (tx, ready) = channel();
    let data = s.data.clone();
    std::thread::spawn(move || {
        let _ = tx.send(link.prepare(&data));
    });
    Some(Change {
        height,
        picked,
        ready,
    })
}

/// A video that was loaded again and is not open yet.
struct Loading {
    since: Instant,
    /// Pause it again once it is open.
    paused: bool,
    /// The quality to go back to when the new one does not open.
    before: Option<u32>,
}

/// The internet is away. The video waits for it: no other address and no lower
/// quality helps.
struct Offline {
    tries: u32,
    next: Instant,
    shown: Instant,
    /// Pause the video again when it comes back.
    paused: bool,
}

impl Offline {
    fn begin(mpv: &Mpv, paused: bool) -> Self {
        mpv.show(OFFLINE);
        let now = Instant::now();
        Self {
            tries: 0,
            next: now + ONLINE_AGAIN,
            shown: now,
            paused,
        }
    }

    /// The same once more. False when it is time to give up.
    fn again(&mut self) -> bool {
        self.tries += 1;
        self.next = Instant::now() + ONLINE_AGAIN;
        self.tries < ONLINE_TRIES
    }
}

/// Shows how far the tools are for as long as it lives.
struct ToolsProgress(Arc<AtomicBool>);

impl ToolsProgress {
    fn show(mpv: &Mpv) -> Self {
        let over = Arc::new(AtomicBool::new(false));
        let (mpv, ends) = (mpv.clone(), over.clone());
        std::thread::spawn(move || {
            while !ends.load(Ordering::SeqCst) {
                if let Some(step) = tools::step() {
                    mpv.show(&step.to_string());
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        Self(over)
    }
}

impl Drop for ToolsProgress {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// A live stream goes on with what is on now.
fn again_at(live: bool, place: f64) -> f64 {
    if live { 0.0 } else { place }
}

/// Loads the video that plays once more.
fn reload(
    player: &mut Player,
    s: &Session,
    tile: &Tile,
    place: f64,
    paused: bool,
    before: Option<u32>,
) -> Result<(u64, Option<Loading>), NotOpen> {
    let id = load(player, s, tile, place)?;
    let loading = Loading {
        since: Instant::now(),
        paused,
        before,
    };
    Ok((id, Some(loading)))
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

/// For the button: "Skip promotion".
fn part(segment: &community::Segment) -> skip::Part {
    let name = match segment.category.as_str() {
        "selfpromo" => "Promotion",
        "interaction" => "Reminder",
        "outro" => "End cards",
        "preview" => "Recap",
        "music_offtopic" => "Non-music part",
        "filler" => "Filler",
        "hook" => "Hook",
        other => community::category_label(other),
    };
    skip::Part {
        start: segment.start,
        end: segment.end,
        name: name.into(),
        ask: false,
    }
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

/// mpv went away: a new one goes on from here, unless that happens again and
/// again.
fn go_on(
    s: &mut Session,
    tile: Tile,
    place: f64,
    queue: Vec<Tile>,
    height: u32,
) -> Result<Exit, String> {
    s.crashes += 1;
    tv_platform::log!("mpv went away in {} at {place:.0} s", tile.id);
    if s.crashes >= CRASHES {
        return Err("The player closed by itself. Your place is saved".into());
    }
    (s.first, s.start, s.queue) = (tile, place, queue);
    s.max_height = height;
    Ok(Exit::Again)
}

fn follow(
    player: &mut Player,
    s: &mut Session,
    ended: &mut Ended,
    related: &Arc<RelatedRequests>,
) -> Result<Exit, String> {
    let mpv = Mpv(player.client().map_err(|e| e.to_string())?.clone());
    prepare(&mpv, s);
    let mut queue = s.queue.clone();
    let mut history: Vec<Tile> = Vec::new();
    let mut cur = s.first.clone();
    let mut start = s.start;
    // The highest quality: what was picked, and less when that does not work.
    let mut height = s.max_height;
    // The one to start the next video in.
    let mut usual = height;

    'videos: loop {
        mpv.script("cattube-video", &[&cur.id]);
        mpv.script("cattube-segments", &[""]);
        mpv.script("cattube-chat-available", &["no"]);
        height = usual;
        mpv.set("ytdl-format", &format(s, height));
        let mut id = match open(player, &mpv, s, &cur, start, &mut height) {
            Ok(id) => id,
            Err(NotOpen::Left(exit)) => return Ok(exit),
            Err(NotOpen::Failed(e)) => return Err(e),
            Err(NotOpen::Crashed) => return go_on(s, cur, start, queue, height),
        };
        crate::playback::opened(player);
        if cur.title.is_empty() {
            // A phone sends only the id.
            cur.title = mpv.text("media-title").unwrap_or_default();
        }
        watched::record(&s.data, &cur);
        // Reports what was played when it goes, on every way out.
        let mut report = s
            .history_of
            .as_ref()
            .map(|a| sync::Reporter::start(a, &cur.id, start));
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
        let marked_live =
            |mpv: &Mpv| mpv.text("metadata/by-key/ytdl_is_live").as_deref() == Some("true");
        let marked = marked_live(&mpv);
        let live = cur.kind == yt::Kind::Live || marked;
        // When a live stream last ended. It is only over when it does not come
        // back: a lost connection looks the same.
        let mut live_ended: Option<Instant> = None;
        let mut live_over = false;
        let chat_token: Arc<Mutex<Option<String>>> = Arc::default();
        if live {
            extras::offer_chat(&mpv, &cur.id, &s.region, &chat_token);
        }
        // Stops the chat with the video, on every way out of this block.
        let mut chat: Option<ChatSwitch> = None;

        let mut skipper = Skipper::default();
        let mut place = (start, None::<f64>);
        let mut rescue = Rescue::default();
        let mut slowness = Slowness::default();
        slowness.moved(Instant::now());
        let mut change: Option<Change> = None;
        let mut loading: Option<Loading> = None;
        let mut offline: Option<Offline> = None;
        // Waiting for data since, at (position, cached up to).
        let mut stall: Option<(Instant, (f64, f64))> = None;
        let mut seeks = SeekWatch::default();
        let mut next_fetched = false;
        let mut card_until: Option<Instant> = None;

        // Load the video once more, `$before` with the quality to go back to.
        macro_rules! again {
            ($paused:expr, $before:expr) => {
                match reload(player, s, &cur, again_at(live, place.0), $paused, $before) {
                    Ok(new) => (id, loading) = new,
                    Err(NotOpen::Left(exit)) => return Ok(exit),
                    Err(NotOpen::Failed(e)) => return Err(e),
                    Err(NotOpen::Crashed) => {
                        ended.positions.push((cur.id.clone(), place.0, place.1));
                        s.speed = ended.speed.unwrap_or(s.speed);
                        return go_on(s, cur, place.0, queue, height);
                    }
                }
            };
        }

        loop {
            // ---- what happened
            let mut messages = Messages(Vec::new());
            let mut leave = None;
            let mut crashed = false;
            // Why the video has to be loaded again.
            let mut trouble = None;
            // Loading a video starts it, so remember that it was paused. mpv
            // also pauses at the end, which nobody asked for.
            let paused = (player.state().paused && mpv.flag("eof-reached") != Some(true))
                || loading.as_ref().is_some_and(|l| l.paused)
                || offline.as_ref().is_some_and(|o| o.paused);
            let mut event = player.wait_event(TICK);
            while let Some(e) = event {
                match e {
                    Event::Back => leave = Some(Exit::Back),
                    Event::Home => leave = Some(Exit::Home),
                    Event::Message(m) => messages.0.push(m),
                    Event::Exited => crashed = true,
                    Event::Loaded { id: i } if i == id => {
                        crate::playback::opened(player);
                        // A recording by now.
                        live_over |= marked && live_ended.is_some() && !marked_live(&mpv);
                        if loading.take().is_some_and(|l| l.paused) {
                            let _ = player.set_paused(true);
                        }
                        offline = None;
                        skipper.reloaded();
                        slowness.moved(Instant::now());
                    }
                    Event::Ended {
                        id: i,
                        reason: EndReason::Failed(_),
                        ..
                    } if i == id => trouble = Some("the video stopped"),
                    _ => {}
                }
                event = player.poll_event();
            }
            let state = player.state();
            if state.id == Some(id)
                && let Some(p) = state.position
            {
                place = (p, state.duration.filter(|d| *d > 0.0).or(place.1));
                if let Some(report) = &mut report {
                    report.at(place.0, place.1);
                }
            }
            if let Some(exit) = leave {
                ended.speed = mpv.number("speed").or(ended.speed);
                ended.positions.push((cur.id.clone(), place.0, place.1));
                return Ok(exit);
            }
            if crashed {
                ended.positions.push((cur.id.clone(), place.0, place.1));
                s.speed = ended.speed.unwrap_or(s.speed);
                return go_on(s, cur, place.0, queue, height);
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
                skipper = Skipper::new(s.skip, found.iter().map(part).collect());
                let marks: Vec<String> = skipper
                    .parts()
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
                if let Some(link) = links::Link::new(&s.data, &n.id, &format(s, height)) {
                    links::fetch_soon(link, &s.data);
                }
            }

            let playing = state.loaded && state.id == Some(id);
            let seeking = playing && mpv.flag("seeking") == Some(true);

            // ---- SponsorBlock
            let step = if messages.last("cattube-skip-now").is_some() {
                skipper.accept(place.1)
            } else if playing && !seeking {
                skipper.look(place.0, place.1)
            } else {
                None
            };
            match step {
                Some(Step::Jump { to, name }) => {
                    let _ = player.seek_to(to);
                    mpv.osd("cattube-skip", &["hide"]);
                    mpv.show(&format!("Skipped: {name}"));
                    continue;
                }
                Some(Step::Offer(label)) => {
                    mpv.osd("cattube-skip", &["offer", &label]);
                }
                Some(Step::Withdraw) => {
                    mpv.osd("cattube-skip", &["hide"]);
                }
                None => {}
            }

            // ---- what the control bar asks for
            if let Some(size) = messages.want("cattube-subtitle-size") {
                crate::subtitles::keep(size);
            }
            if let Some(mode) = messages.want("cattube-upscaling")
                && let Ok(client) = player.client()
            {
                crate::upscaling::pick(client, mode);
            }
            if let Some([on, lang, ..]) = messages.last("cattube-subtitle") {
                let on = on == "yes";
                s.subs_on = on;
                if on && !lang.is_empty() {
                    s.sub_lang = lang.clone();
                }
                captions(&mpv, s);
                ended.subtitles = Some(Subtitles {
                    on,
                    lang: s.sub_lang.clone(),
                });
            }
            if let Some(h) = messages
                .want("cattube-quality")
                .and_then(|h| h.parse::<u32>().ok())
                .filter(|h| *h != height || change.is_some())
            {
                change = change_to(s, &cur.id, h, true);
                mpv.show(&format!("Switching to {}…", player::resolution_label(h)));
            }
            if let Some(found) = change.as_ref().and_then(|c| c.ready.try_recv().ok())
                && let Some(Change {
                    height: h, picked, ..
                }) = change.take()
            {
                let label = player::resolution_label(h);
                if found {
                    let before = std::mem::replace(&mut height, h);
                    mpv.set("ytdl-format", &format(s, height));
                    again!(paused, Some(before));
                    usual = h;
                    if picked {
                        ended.quality = Some(h);
                    }
                    stall = None;
                    mpv.show(&format!("Quality: {label}"));
                    continue;
                }
                mpv.show(&format!("{label} does not work right now"));
            }
            match messages.want("cattube-chat") {
                Some("on") => {
                    let token = chat_token.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    if let Some(token) = token
                        && chat.is_none()
                    {
                        let on = Arc::new(AtomicBool::new(true));
                        extras::follow_chat(&mpv, token, s.region.clone(), on.clone());
                        chat = Some(ChatSwitch(on));
                    }
                }
                Some("off") => chat = None,
                _ => {}
            }
            if let Some(page) = messages.want("cattube-comments") {
                extras::send_comments(&mpv, s, &cur.id, page);
            }
            if let Some(request) = messages
                .want("cattube-related")
                .filter(|r| (1..=20).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_digit()))
            {
                extras::send_related(&mpv, s, &cur.id, request, related);
            }

            // ---- jumps that hang
            if seeking {
                slowness.moved(Instant::now());
            }
            if !live && seeks.look(seeking, place.0, Instant::now()) {
                trouble = Some("a jump hangs");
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
            if stall.is_some_and(|(since, _)| since.elapsed() >= STALL) {
                trouble = Some("no data comes");
            }
            // The data comes, but not fast enough.
            let slow =
                slowness.look(waiting, Instant::now()) && change.is_none() && trouble.is_none();
            if slow && let Some(less) = lower(playing_height(&mpv, height)) {
                tv_platform::log!("video {} is too slow, down to {less}p", cur.id);
                change = change_to(s, &cur.id, less, false);
                mpv.show(&format!("Slow connection. Switching to {less}p…"));
            }
            if loading.as_ref().is_some_and(|l| l.since.elapsed() >= OPEN) {
                trouble = Some("it does not open");
            }
            let back = messages.want("cattube-episode") == Some("prev");
            let jump = match messages.want("cattube-episode") {
                Some("next") => next.clone(),
                Some("prev") => history.pop(),
                _ => None,
            }
            .or_else(|| picked_video(&messages));
            let at_end = playing && mpv.flag("eof-reached") == Some(true);
            let interrupted = at_end && !live && player::premature_eof(place.0, place.1);
            if interrupted {
                trouble = Some("the stream was cut off");
            }
            if live && !live_over && (at_end || trouble.is_some()) {
                let again = live_ended.is_some_and(|at| at.elapsed() < LIVE_AGAIN);
                let away = links::reason(&s.data, &cur.id) == Some(http::NO_INTERNET);
                if again && !away {
                    live_over = true;
                    let _ = player.set_paused(true);
                } else if at_end {
                    live_ended = Some(Instant::now());
                    trouble = Some("the live stream was cut off");
                }
            }
            if live_over {
                trouble = None;
            }
            if let Some(why) = trouble.filter(|_| jump.is_none()) {
                tv_platform::log!("video {} at {:.0} s, {height}p: {why}", cur.id, place.0);
                stall = None;
                seeks = SeekWatch::default();
                // A new quality that does not open: the one before it worked.
                if let Some(before) = loading.take().and_then(|l| l.before) {
                    mpv.show(&format!(
                        "{} does not work right now",
                        player::resolution_label(height)
                    ));
                    if let Some(link) = links::Link::new(&s.data, &cur.id, &format(s, height)) {
                        link.discard();
                    }
                    (height, usual) = (before, before);
                    ended.quality = None;
                } else {
                    let away = links::reason(&s.data, &cur.id) == Some(http::NO_INTERNET);
                    links::forget(&s.data, &cur.id);
                    if away {
                        let o = offline.get_or_insert_with(|| Offline::begin(&mpv, paused));
                        if o.again() {
                            continue;
                        }
                        ended.positions.push((cur.id.clone(), place.0, place.1));
                        return Err("No internet connection. Your place is saved".into());
                    }
                    match rescue.next(place.0, playing_height(&mpv, height)) {
                        Remedy::Again => mpv.show("Stream interrupted. Trying again…"),
                        Remedy::Lower(less) => {
                            height = less;
                            mpv.show(&format!("Stream interrupted. Trying {less}p…"));
                        }
                        Remedy::GiveUp => {
                            ended.positions.push((cur.id.clone(), place.0, place.1));
                            let why = links::reason(&s.data, &cur.id);
                            return Err(why
                                .unwrap_or("Stream interrupted. Your place is saved")
                                .into());
                        }
                    }
                }
                mpv.set("ytdl-format", &format(s, height));
                again!(paused, None);
                continue;
            }

            // ---- the internet is away
            if let Some(o) = offline.as_mut().filter(|_| loading.is_none()) {
                let now = Instant::now();
                if now >= o.next {
                    // All tries are there again once it is back.
                    rescue = Rescue::default();
                    again!(paused, None);
                } else if now >= o.shown + REMIND {
                    o.shown = now;
                    mpv.show(OFFLINE);
                }
            }

            // ---- the end of the video
            let finished = live_over || at_end && !interrupted;
            if !finished && card_until.take().is_some() {
                mpv.card(&["hide"]);
            }
            if finished && jump.is_none() {
                if s.autoplay == Autoplay::Loop && !live {
                    skipper.restarted();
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
                if matches!(answer, Some("cancel")) {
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

/// How high the picture is that plays now, by YouTube's names; `limit` when
/// that is not known.
fn playing_height(mpv: &Mpv, limit: u32) -> u32 {
    let of = |name| mpv.number(name).unwrap_or(0.0);
    let (w, h) = (of("width"), of("height"));
    // Wide pictures are named by their width.
    let picture = h.min(w).max(w.min(h * 4.0) * 9.0 / 16.0).round() as u32;
    match (picture, limit) {
        (0, 0) => 2160,
        (0, limit) => limit,
        (picture, 0) => picture,
        (picture, limit) => picture.min(limit),
    }
}

/// On until it is dropped. Each start of the chat has its own, so a thread
/// that still waits for YouTube never goes on beside the next one.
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
        let m = messages(&[&["cattube-quality", "720"], &["cattube-quality", "1080"]]);
        assert_eq!(m.want("cattube-quality"), Some("1080"));
        assert_eq!(m.want("cattube-chat"), None);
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
