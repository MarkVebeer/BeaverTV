//! What the control bar can open over a video: comments, live chat and
//! related videos, plus the picture on the Up next card. Every request runs
//! on its own thread and answers with a script message.

use super::api;
use super::pictures::fetch_image;
use super::watch::Session;
use cattube_core::mpv;
use cattube_core::youtube as yt;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tv_player::{Client, Value};

/// Short forms for what the player loop says to mpv. A failure means mpv is
/// gone, which the loop hears about as an event of its own.
#[derive(Clone)]
pub struct Mpv(pub Arc<Client>);

impl Mpv {
    pub fn command(&self, args: &[&str]) -> bool {
        let args: Vec<Value> = args.iter().map(|a| Value::from(*a)).collect();
        self.0.command(&args).is_ok()
    }

    /// A message to every script in mpv.
    pub fn script(&self, name: &str, args: &[&str]) -> bool {
        self.command(&[&["script-message", name], args].concat())
    }

    /// A message to the control bar alone: the player loop does not get its
    /// own words back.
    pub fn osd(&self, name: &str, args: &[&str]) -> bool {
        self.command(&[&["script-message-to", "cattube_osd", name], args].concat())
    }

    /// Draws the Up next card.
    pub fn card(&self, args: &[&str]) {
        self.osd("cattube-card", args);
    }

    /// A line of text over the video.
    pub fn show(&self, text: &str) {
        self.osd("cattube-toast", &[text]);
    }

    pub fn set(&self, name: &str, value: &str) {
        if let Err(e) = self.0.set_property(name, value) {
            tv_platform::log!("mpv did not take {name} ({e})");
        }
    }

    pub fn set_map(&self, name: &str, entries: Vec<(String, String)>) {
        let entries = entries
            .into_iter()
            .map(|(k, v)| (k, Value::Str(v)))
            .collect();
        if let Err(e) = self.0.set_property(name, Value::Map(entries)) {
            tv_platform::log!("mpv did not take {name} ({e})");
        }
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        self.0.get_property(name).ok()?.as_f64()
    }

    pub fn flag(&self, name: &str) -> Option<bool> {
        self.0.get_property(name).ok()?.as_bool()
    }

    pub fn text(&self, name: &str) -> Option<String> {
        Some(self.0.get_property(name).ok()?.as_str()?.to_string())
    }
}

/// Shows or hides the Previous and Next buttons.
pub fn episode_controls(mpv: &Mpv, previous: bool, next: bool) {
    let word = |on| if on { "yes" } else { "no" };
    mpv.osd("cattube-episodes", &[word(previous), word(next)]);
}

// ------------------------------------------------------------ live chat

/// Puts Chat on the control bar once the stream turns out to have one.
pub fn offer_chat(mpv: &Mpv, id: &str, region: &str, token: &Arc<Mutex<Option<String>>>) {
    let (mpv, id, region, token) = (
        mpv.clone(),
        id.to_string(),
        region.to_string(),
        token.clone(),
    );
    std::thread::spawn(move || {
        if let Some(t) = api::live_chat_token(&id, &region) {
            *token.lock().unwrap_or_else(|e| e.into_inner()) = Some(t);
            mpv.script("cattube-chat-available", &["yes"]);
        }
    });
}

/// Follow a live chat into the control bar while `on` stays set.
pub fn follow_chat(mpv: &Mpv, first: String, region: String, on: Arc<AtomicBool>) {
    let mpv = mpv.clone();
    std::thread::spawn(move || {
        let mut token = first;
        let mut seen: VecDeque<String> = VecDeque::new();
        while on.load(Ordering::SeqCst) {
            let (wait, next) = match api::live_chat(&token, &region) {
                Ok(c) => {
                    let fresh: Vec<yt::ChatMessage> = c
                        .messages
                        .into_iter()
                        .filter(|m| m.id.is_empty() || !seen.contains(&m.id))
                        .collect();
                    for m in &fresh {
                        seen.push_back(m.id.clone());
                        if seen.len() > 500 {
                            seen.pop_front();
                        }
                    }
                    if !fresh.is_empty()
                        && on.load(Ordering::SeqCst)
                        && !mpv.script("cattube-chat-data", &[&chat_json(&fresh)])
                    {
                        return; // the player is gone
                    }
                    match c.next {
                        Some((t, ms)) => (Duration::from_millis(ms), Some(t)),
                        None => (Duration::ZERO, None),
                    }
                }
                Err(_) => (Duration::from_secs(10), Some(token.clone())),
            };
            let Some(next) = next else { return };
            token = next;
            // Sleep in short steps so turning chat off is quick.
            let until = Instant::now() + wait;
            while Instant::now() < until && on.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    });
}

/// Chat messages for the control bar, as JSON: `[{"a","t","p"}]`.
fn chat_json(msgs: &[yt::ChatMessage]) -> String {
    let items: Vec<String> = msgs
        .iter()
        .map(|m| {
            format!(
                "{{\"a\":{},\"t\":{},\"p\":{}}}",
                mpv::json_string(&m.author),
                mpv::json_string(&m.text),
                mpv::json_string(&m.paid)
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

// ------------------------------------------------------------- comments

/// Fetches a page of comments: "first", or the token of the next one.
pub fn send_comments(mpv: &Mpv, s: &Session, id: &str, page: &str) {
    let (mpv, ctx, refresh, id, page) = (
        mpv.clone(),
        s.ctx.clone(),
        s.refresh.clone(),
        id.to_string(),
        page.to_string(),
    );
    std::thread::spawn(move || {
        let token = if page == "first" { "" } else { &page };
        let json = comments_json(api::comments(&ctx, &id, token, refresh.as_deref()));
        mpv.osd("cattube-comments-data", &[&id, &page, &json]);
    });
}

/// Comments for the control bar, as JSON: `{"list":[{"a","t","p","l","r"}],
/// "more":"…"}` or `{"error":"…"}`.
fn comments_json(r: Result<yt::Comments, String>) -> String {
    match r {
        Ok(c) => {
            let list = c
                .list
                .iter()
                .map(|x| {
                    format!(
                        "{{\"a\":{},\"t\":{},\"p\":{},\"l\":{},\"r\":{}}}",
                        mpv::json_string(&x.author),
                        mpv::json_string(&x.text),
                        mpv::json_string(&x.published),
                        mpv::json_string(&x.likes),
                        x.replies
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            format!(
                "{{\"list\":[{list}],\"more\":{}}}",
                mpv::json_string(c.more.as_deref().unwrap_or(""))
            )
        }
        Err(e) => format!("{{\"error\":{}}}", mpv::json_string(&e)),
    }
}

// ------------------------------------------------------------- pictures

/// Raw pixels of a video's thumbnail, which is what mpv overlays take.
fn bgra_thumbnail(cache: &Path, id: &str, w: u32, h: u32) -> Option<Vec<u8>> {
    let pic = fetch_image(cache, &yt::video_thumb(id))?;
    let img = image::load_from_memory(&std::fs::read(pic).ok()?).ok()?;
    let mut px = img
        .resize_to_fill(w, h, image::imageops::FilterType::Triangle)
        .to_rgba8()
        .into_raw();
    for p in px.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    Some(px)
}

const OVERLAY: &str = "tv-youtube-";

fn overlay_file(name: &str) -> PathBuf {
    let file = format!("{OVERLAY}{}-{name}.bgra", std::process::id());
    cattube_core::env::runtime_dir().join(file)
}

/// Remove the pictures of an app that ended in the middle of a video.
pub fn clean() {
    let own = format!("{OVERLAY}{}-", std::process::id());
    let files = std::fs::read_dir(cattube_core::env::runtime_dir());
    for file in files.into_iter().flatten().flatten() {
        let name = file.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(OVERLAY) && name.ends_with(".bgra") && !name.starts_with(&own) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// The Up next card's picture. Its file goes away with it.
pub struct CardPicture {
    path: PathBuf,
    w: u32,
    h: u32,
}

impl CardPicture {
    /// Path, width and height, the way the control bar reads them.
    pub fn args(&self) -> [String; 3] {
        [
            self.path.display().to_string(),
            self.w.to_string(),
            self.h.to_string(),
        ]
    }
}

impl Drop for CardPicture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The frame's width on the control bar's 1920×1080 canvas (`TW` there).
const CARD_THUMB_W: f64 = 256.0;

pub fn card_picture(cache: &Path, id: &str, osd_width: f64) -> Receiver<Option<CardPicture>> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let (tx, rx) = channel();
    let (cache, id) = (cache.to_path_buf(), id.to_string());
    std::thread::spawn(move || {
        let scale = (osd_width / 1920.0).clamp(0.5, 4.0);
        let (w, h) = (
            (CARD_THUMB_W * scale) as u32,
            (CARD_THUMB_W * 9.0 / 16.0 * scale) as u32,
        );
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = overlay_file(&format!("next-{n}"));
        let made = bgra_thumbnail(&cache, &id, w, h)
            .filter(|px| std::fs::write(&path, px).is_ok())
            .map(|_| CardPicture { path, w, h });
        let _ = tx.send(made);
    });
    rx
}

// ------------------------------------------------------- related videos

/// The related browser shows up to six rows, loading pictures progressively.
const RELATED: usize = 24;
/// The cards of the app's own lists on the control bar's 1920×1080 canvas.
/// `assets/cattube-osd.lua` has the same numbers.
const RELATED_THUMB_W: usize = 408;
const RELATED_THUMB_H: usize = 230;
const RELATED_RADIUS: f32 = 27.0;
const RELATED_STEP_X: usize = 444;
const RELATED_STEP_Y: usize = 372;
const RELATED_ATLAS_W: usize = 3 * RELATED_STEP_X + RELATED_THUMB_W;
/// How bright a card is that is not selected, as in `widgets::focus_sheen`.
const RELATED_SHADE: f32 = 175.0 / 255.0;

/// Cuts the corners round and scales the brightness. The control bar wants
/// the colours multiplied by the alpha.
fn card_pixels(px: &[u8], w: usize, h: usize, brightness: f32) -> Vec<u8> {
    let r = RELATED_RADIUS;
    let mut out = px.to_vec();
    for (i, p) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
        // How far the pixel is into a corner.
        let dx = (r - x.min(w as f32 - x)).max(0.0);
        let dy = (r - y.min(h as f32 - y)).max(0.0);
        let cover = (r + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
        for c in &mut p[..3] {
            *c = (f32::from(*c) * cover * brightness) as u8;
        }
        p[3] = (255.0 * cover) as u8;
    }
    out
}

fn related_json(tiles: &[yt::Tile], atlas: Option<(&str, usize, usize, usize)>) -> String {
    let list: Vec<_> = tiles
        .iter()
        .map(|t| {
            format!(
                "{{\"id\":{},\"t\":{},\"c\":{}}}",
                mpv::json_string(&t.id),
                mpv::json_string(&t.title),
                mpv::json_string(&t.byline),
            )
        })
        .collect();
    let atlas = atlas.map_or_else(
        || "null".to_string(),
        |(p, w, h, v)| {
            format!(
                "{{\"p\":{},\"w\":{w},\"h\":{h},\"v\":{v}}}",
                mpv::json_string(p)
            )
        },
    );
    format!("{{\"list\":[{}],\"atlas\":{atlas}}}", list.join(","))
}

/// The picture files of the newest request. An older request that is still
/// running finds out here that nobody waits for it any more.
#[derive(Default)]
pub struct RelatedRequests {
    generation: AtomicU64,
    paths: Mutex<Vec<String>>,
}

impl RelatedRequests {
    pub fn begin(&self) -> u64 {
        let next = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        for path in self
            .paths
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
        {
            let _ = std::fs::remove_file(path);
        }
        next
    }

    fn current(&self, expected: u64) -> bool {
        self.generation.load(Ordering::Relaxed) == expected
    }

    fn keep(&self, path: &str, expected: u64) -> bool {
        let mut paths = self.paths.lock().unwrap_or_else(|e| e.into_inner());
        if self.current(expected) {
            paths.push(path.to_string());
            true
        } else {
            let _ = std::fs::remove_file(path);
            false
        }
    }
}

/// Answers the control bar's request for the videos below this one. A new
/// request supersedes the one before.
pub fn send_related(
    mpv: &Mpv,
    s: &Session,
    id: &str,
    request: &str,
    requests: &Arc<RelatedRequests>,
) {
    let expected = requests.begin();
    let job = RelatedJob {
        mpv: mpv.clone(),
        ctx: s.ctx.clone(),
        refresh: s.refresh.clone(),
        cache: s.cache.clone(),
        id: id.to_string(),
        request: request.to_string(),
        requests: requests.clone(),
        expected,
    };
    std::thread::spawn(move || job.run());
}

struct RelatedJob {
    mpv: Mpv,
    ctx: String,
    refresh: Option<String>,
    cache: PathBuf,
    id: String,
    request: String,
    requests: Arc<RelatedRequests>,
    expected: u64,
}

impl RelatedJob {
    fn current(&self) -> bool {
        self.requests.current(self.expected)
    }

    fn send(&self, json: &str) {
        if self.current() {
            self.mpv
                .script("cattube-related-data", &[&self.id, json, &self.request]);
        }
    }

    fn run(&self) {
        let details = match api::details(&self.ctx, &self.id, self.refresh.as_deref()) {
            Ok(d) => d,
            Err(e) => return self.send(&format!("{{\"error\":{}}}", mpv::json_string(&e))),
        };
        let tiles: Vec<_> = details
            .related
            .into_iter()
            .filter(|t| t.playable())
            .take(RELATED)
            .collect();
        if tiles.is_empty() {
            return self.send("{\"error\":\"No related videos\"}");
        }
        self.send(&related_json(&tiles, None));
        self.send_pictures(&tiles);
    }

    /// One transparent image holds every thumbnail, so they all move in the
    /// same frame. Below them it has them all again in full brightness, for
    /// the selected card. It is sent again as it fills up, each time as a new file:
    /// Windows does not replace one that mpv has open.
    fn send_pictures(&self, tiles: &[yt::Tile]) {
        let height = tiles.len().div_ceil(4) * RELATED_STEP_Y;
        let mut pixels = vec![0u8; RELATED_ATLAS_W * height * 2 * 4];
        let (mut revision, mut changed) = (0, false);
        let mut sent_at = Instant::now();
        for (i, tile) in tiles.iter().enumerate() {
            if !self.current() {
                return;
            }
            let (w, h) = (RELATED_THUMB_W, RELATED_THUMB_H);
            if let Some(px) = bgra_thumbnail(&self.cache, &tile.id, w as u32, h as u32) {
                for (top, brightness) in [(0, RELATED_SHADE), (height, 1.0)] {
                    let card = card_pixels(&px, w, h, brightness);
                    for (row, line) in card.chunks_exact(w * 4).enumerate() {
                        let y = top + i / 4 * RELATED_STEP_Y + row;
                        let at = (y * RELATED_ATLAS_W + i % 4 * RELATED_STEP_X) * 4;
                        pixels[at..at + w * 4].copy_from_slice(line);
                    }
                }
                changed = true;
            }
            let last = i + 1 == tiles.len();
            if !changed || !(last || sent_at.elapsed() >= Duration::from_millis(250)) {
                continue;
            }
            revision += 1;
            let path = overlay_file(&format!("related-{}-{revision}", self.expected));
            let name = path.display().to_string();
            if std::fs::write(&path, &pixels).is_err() {
                continue;
            }
            if !self.requests.keep(&name, self.expected) {
                return;
            }
            let atlas = (name.as_str(), RELATED_ATLAS_W, height, revision);
            self.send(&related_json(tiles, Some(atlas)));
            sent_at = Instant::now();
            changed = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_for_the_control_bar_are_valid_json() {
        let tile = yt::Tile {
            id: "dQw4w9WgXcQ".into(),
            title: "A \"title\" \\ here".into(),
            ..Default::default()
        };
        let atlas = Some((r"C:\temp\a.bgra", 1680, 320, 1));
        let json = mpv::parse_json(&related_json(&[tile], atlas)).unwrap();
        let path = json.get("atlas").and_then(|a| a.get("p")).unwrap();
        assert_eq!(path.as_str(), Some(r"C:\temp\a.bgra"));
        let error = mpv::parse_json(&comments_json(Err("No".into()))).unwrap();
        assert_eq!(error.get("error").and_then(|e| e.as_str()), Some("No"));
    }

    #[test]
    fn cards_have_round_corners() {
        let (w, h) = (RELATED_THUMB_W, RELATED_THUMB_H);
        let card = card_pixels(&vec![200; w * h * 4], w, h, 0.5);
        let at = |x: usize, y: usize| &card[(y * w + x) * 4..][..4];
        for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
            assert_eq!(at(x, y), [0; 4]);
        }
        for (x, y) in [(w / 2, 0), (0, h / 2), (w / 2, h / 2)] {
            assert_eq!(at(x, y), [100, 100, 100, 255]);
        }
    }

    #[test]
    fn a_new_related_request_ends_the_old_one() {
        let r = RelatedRequests::default();
        let first = r.begin();
        let file = overlay_file("test");
        std::fs::write(&file, "x").unwrap();
        assert!(r.keep(&file.display().to_string(), first));
        let second = r.begin();
        assert!(!file.exists());
        assert!(!r.current(first) && r.current(second));
    }
}
