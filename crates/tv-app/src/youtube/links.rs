//! Video links fetched ahead, so a video starts without waiting for yt-dlp.
//!
//! yt-dlp takes several seconds per video. While the selection rests on one,
//! [`Ahead`] runs it and keeps the answer in a file. mpv's own YouTube script
//! asks "yt-dlp" when the video opens; [`program`] makes it ask this app
//! instead, which hands out the kept answer ([`answer`]) or runs yt-dlp.

use super::{http, tools};
use cattube_core::player;
use cattube_core::process::{Cmd, Output, Runner, SystemRunner};
use cattube_core::youtube as yt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};
use tv_player::json::parse_json;

/// YouTube's addresses work for about six hours.
const KEEP: Duration = Duration::from_secs(2 * 3600);
/// In yt-dlp's answer for a live stream.
const LIVE: &str = "\"is_live\": true";
/// How long yt-dlp may take.
const TIMEOUT: Duration = Duration::from_secs(40);
/// How long the selection rests on a video before its link is fetched.
const REST: Duration = Duration::from_millis(250);
/// How many links are fetched at the same time.
const AT_ONCE: usize = 2;

/// yt-dlp's answer for one video at one quality.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    id: String,
    format: String,
    file: PathBuf,
}

impl Link {
    pub fn new(data: &Path, id: &str, format: &str) -> Option<Self> {
        if !yt::is_video_id(id) {
            return None;
        }
        let quality = format.bytes().fold(0xcbf29ce484222325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
        Some(Self {
            id: id.into(),
            format: format.into(),
            file: folder(data).join(format!("{}-{quality:016x}.json", name(id))),
        })
    }

    fn read(&self) -> Option<String> {
        fresh(&self.file, KEEP)
            .then(|| std::fs::read_to_string(&self.file).ok())
            .flatten()
    }

    /// Marks that yt-dlp is at work on this link.
    fn busy(&self) -> PathBuf {
        self.file.with_extension("busy")
    }

    fn save(&self, json: &str) {
        // A live stream's address changes all the time.
        if !json.trim_start().starts_with('{') || json.contains(LIVE) {
            return;
        }
        let part = self
            .file
            .with_extension(format!("{}.part", std::process::id()));
        let _ = std::fs::create_dir_all(self.file.parent().unwrap_or(Path::new(".")));
        if std::fs::write(&part, json).is_err() || std::fs::rename(&part, &self.file).is_err() {
            let _ = std::fs::remove_file(&part);
        }
        let _ = std::fs::remove_file(self.file.with_file_name(reason_file(&self.id)));
    }

    /// Have the answer at hand. False when there is none.
    pub fn prepare(&self, data: &Path) -> bool {
        if fresh(&self.busy(), TIMEOUT) {
            return self.wait().is_some();
        }
        self.fetch(data)
    }

    /// Do not use this answer again.
    pub fn discard(&self) {
        let _ = std::fs::remove_file(&self.file);
    }

    /// Run yt-dlp, unless the answer is there or on its way. True when there
    /// is one now; a live stream's is not kept.
    fn fetch(&self, data: &Path) -> bool {
        if self.read().is_some() {
            return true;
        }
        if fresh(&self.busy(), TIMEOUT) {
            return false;
        }
        let _ = std::fs::create_dir_all(folder(data));
        let _ = std::fs::write(self.busy(), "");
        // What mpv's script asks for, with the options of `watch::prepare`.
        let mut args: Vec<String> = [
            "--no-warnings",
            "-J",
            "--flat-playlist",
            "--sub-format",
            "ass/srt/best",
            "--format",
            &self.format,
        ]
        .map(String::from)
        .to_vec();
        for (name, value) in options(data) {
            args.push(format!("--{name}"));
            if !value.is_empty() {
                args.push(value);
            }
        }
        args.extend(["--".into(), yt::watch_url(&self.id)]);
        let found = match yt_dlp(data, &args) {
            Ok(o) if o.success() => {
                self.save(&o.stdout);
                true
            }
            Ok(o) => {
                self.save_reason(&o.stderr);
                false
            }
            Err(e) => {
                self.save_reason(&e.to_string());
                false
            }
        };
        let _ = std::fs::remove_file(self.busy());
        found
    }

    /// Keep why yt-dlp found nothing, for [`reason`].
    fn save_reason(&self, said: &str) {
        tv_platform::log!("yt-dlp failed on {}: {said}", self.id);
        let _ = std::fs::create_dir_all(self.file.parent().unwrap_or(Path::new(".")));
        let _ = std::fs::write(self.file.with_file_name(reason_file(&self.id)), said);
    }

    /// The kept answer. Waits for one that is on its way.
    fn wait(&self) -> Option<String> {
        while fresh(&self.busy(), TIMEOUT) {
            std::thread::sleep(Duration::from_millis(30));
        }
        self.read()
    }
}

/// Ask yt-dlp, the quick way first: as one YouTube app whose addresses need no
/// script to work out and work at once. That saves about two seconds, and up
/// to five more of waiting.
///
/// YouTube refuses some of these addresses for good, by the luck of the draw.
/// So they are tried, asked for once more, and then asked for as usual.
fn yt_dlp(data: &Path, args: &[String]) -> cattube_core::Result<Output> {
    let run = |args: Vec<String>| {
        SystemRunner.run(
            &Cmd::new(player::yt_dlp_path(data).display().to_string())
                .args(args)
                .timeout(TIMEOUT),
        )
    };
    if let Some(quick) = quick(args) {
        for _ in 0..2 {
            let Ok(o) = run(quick.clone()) else { break };
            if !o.success() || !whole(&o.stdout) {
                break;
            }
            let found = addresses(&o.stdout);
            let open = !found.is_empty() && found.iter().all(|a| http::opens(a));
            if open || o.stdout.contains(LIVE) {
                return Ok(o);
            }
        }
    }
    run(args.to_vec())
}

/// The same question to the quick app. `None` when it is not about a video.
fn quick(args: &[String]) -> Option<Vec<String>> {
    let end = args.iter().rposition(|a| a == "--")?;
    let mut quick = args.to_vec();
    quick.splice(
        end..end,
        ["--extractor-args", "youtube:player_client=visionos"].map(String::from),
    );
    Some(quick)
}

/// Picture and sound as direct files, or a live stream, which has none.
fn whole(json: &str) -> bool {
    json.contains("\"protocol\": \"https+https\"") || json.contains(LIVE)
}

/// Where the chosen picture and sound are.
fn addresses(json: &str) -> Vec<String> {
    parse_json(json)
        .as_ref()
        .and_then(|j| j.get("requested_formats")?.as_arr())
        .unwrap_or_default()
        .iter()
        .filter_map(|f| f.get("url")?.as_str().map(String::from))
        .collect()
}

/// yt-dlp's options, for mpv's `ytdl-raw-options` and for fetching ahead.
pub fn options(data: &Path) -> Vec<(String, String)> {
    let mut list = vec![
        ("sub-langs".to_string(), "all,-live_chat".to_string()),
        ("write-subs".to_string(), String::new()),
    ];
    // Asked for each time: Deno may still have been downloading at the start.
    list.extend(tools::js_runtime(data).map(|js| ("js-runtimes".to_string(), js)));
    list
}

fn folder(data: &Path) -> PathBuf {
    data.join("links")
}

/// Windows file names ignore case, video ids do not.
fn name(id: &str) -> String {
    id.bytes().map(|b| format!("{b:02x}")).collect()
}

fn reason_file(id: &str) -> String {
    format!("{}.why", name(id))
}

/// Why yt-dlp found nothing for this video lately, in a sentence.
pub fn reason(data: &Path, id: &str) -> Option<&'static str> {
    let file = folder(data).join(reason_file(id));
    fresh(&file, Duration::from_secs(300))
        .then(|| std::fs::read_to_string(&file).ok())
        .flatten()
        .and_then(|said| explain(&said))
}

/// What yt-dlp said, for the TV. `None`: nothing the viewer can use.
fn explain(said: &str) -> Option<&'static str> {
    let said = said.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| said.contains(w));
    Some(if has(&["private video", "video is private"]) {
        "This video is private"
    } else if has(&["members-only", "join this channel"]) {
        "This video is for channel members only"
    } else if has(&[
        "confirm your age",
        "age-restricted",
        "inappropriate for some users",
    ]) {
        "YouTube asks for your age for this video, so it can't play here"
    } else if has(&[
        "not available in your country",
        "from your location",
        "blocked it in your",
    ]) {
        "This video is not available in your country"
    } else if has(&["premieres in", "live event will begin", "not yet started"]) {
        "This video has not started yet"
    } else if has(&["not a bot", "too many requests", "error 429"]) {
        "YouTube wants a break. Try again in a few minutes"
    } else if has(&[
        "getaddrinfo",
        "failed to resolve",
        "network is unreachable",
        "timed out",
    ]) {
        http::NO_INTERNET
    } else if has(&[
        "video unavailable",
        "has been removed",
        "no longer available",
    ]) {
        "This video is not available any more"
    } else {
        return None;
    })
}

/// The addresses of this video did not work: ask yt-dlp again next time.
pub fn forget(data: &Path, id: &str) {
    let name = name(id);
    for entry in std::fs::read_dir(folder(data))
        .into_iter()
        .flatten()
        .flatten()
    {
        let file = entry.file_name();
        let file = file.to_string_lossy();
        if file.starts_with(&name) && file.ends_with(".json") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn fresh(file: &Path, limit: Duration) -> bool {
    std::fs::metadata(file)
        .and_then(|m| m.modified())
        .is_ok_and(|at| {
            SystemTime::now()
                .duration_since(at)
                .is_ok_and(|age| age < limit)
        })
}

/// Remove what is too old to use.
pub fn clean(data: &Path) {
    for entry in std::fs::read_dir(folder(data))
        .into_iter()
        .flatten()
        .flatten()
    {
        if !fresh(&entry.path(), KEEP) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Fetches the link of the video that the selection rests on. The one before
/// may still be under way, a third waits.
#[derive(Default)]
pub struct Ahead {
    resting: Option<(Link, Instant)>,
    done: Option<Link>,
    running: Arc<AtomicUsize>,
}

impl Ahead {
    /// Call every frame. Returns when to look again.
    pub fn rest_on(&mut self, link: Option<Link>, data: &Path) -> Option<Duration> {
        let link = link.filter(|l| self.done.as_ref() != Some(l))?;
        match &self.resting {
            Some((l, since)) if *l == link => {
                let left = REST.saturating_sub(since.elapsed());
                if !left.is_zero() {
                    return Some(left);
                }
            }
            _ => {
                self.resting = Some((link, Instant::now()));
                return Some(REST);
            }
        }
        if self.running.load(Ordering::SeqCst) >= AT_ONCE {
            return Some(REST);
        }
        self.running.fetch_add(1, Ordering::SeqCst);
        self.done = Some(link.clone());
        let (data, running) = (data.to_path_buf(), self.running.clone());
        std::thread::spawn(move || {
            link.fetch(&data);
            running.fetch_sub(1, Ordering::SeqCst);
        });
        None
    }
}

/// Fetch one link in the background, for the video that plays next.
pub fn fetch_soon(link: Link, data: &Path) {
    let data = data.to_path_buf();
    std::thread::spawn(move || link.fetch(&data));
}

/// What mpv runs as "yt-dlp": this app, or yt-dlp itself in the tests.
pub fn program(data: &Path) -> PathBuf {
    std::env::current_exe()
        .ok()
        .filter(|exe| exe.file_stem().is_some_and(|n| n == env!("CARGO_BIN_NAME")))
        .unwrap_or_else(|| player::yt_dlp_path(data))
}

/// When mpv started this program as "yt-dlp", do that and return the exit
/// code.
pub fn answer() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.iter().any(|a| a == "-J" || a == "--version") {
        return None;
    }
    let data = player::data_home();
    let link = asked_for(&args).and_then(|(id, format)| Link::new(&data, id, format));
    let say = |text: &str| {
        let mut out = std::io::stdout().lock();
        out.write_all(text.as_bytes()).and_then(|()| out.flush())
    };
    if let Some(json) = link.as_ref().and_then(Link::wait) {
        return Some(i32::from(say(&json).is_err()));
    }
    match yt_dlp(&data, &args) {
        Ok(o) => {
            match &link {
                Some(link) if o.success() => link.save(&o.stdout),
                Some(link) => link.save_reason(&o.stderr),
                None => {}
            }
            let _ = say(&o.stdout);
            eprint!("{}", o.stderr);
            Some(i32::from(!o.success()))
        }
        Err(e) => {
            tv_platform::log!("yt-dlp did not run: {e}");
            Some(1)
        }
    }
}

/// The video id and format in yt-dlp's arguments.
fn asked_for(args: &[String]) -> Option<(&str, &str)> {
    let format = args.iter().position(|a| a == "--format")?;
    let id = args.last()?.strip_prefix(yt::watch_url("").as_str())?;
    Some((id, args.get(format + 1)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "aqz-KE-bpKQ";

    fn data(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tv-links-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_answer_is_kept_per_video_and_quality() {
        let data = data("kept");
        let link = Link::new(&data, ID, "best").unwrap();
        assert_eq!(link.wait(), None);
        link.save("{\"id\": 1}");
        assert_eq!(link.wait().as_deref(), Some("{\"id\": 1}"));
        assert_eq!(Link::new(&data, ID, "worst").unwrap().read(), None);
        // Ids differ by case alone.
        assert_eq!(
            Link::new(&data, "AQZ-KE-bpKQ", "best").unwrap().read(),
            None
        );
        forget(&data, ID);
        assert_eq!(link.read(), None);
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn live_streams_and_errors_are_not_kept() {
        let data = data("live");
        let link = Link::new(&data, ID, "best").unwrap();
        link.save("{\"is_live\": true}");
        link.save("null");
        assert_eq!(link.read(), None);
        assert_eq!(Link::new(&data, "../../x", "best"), None);
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn reads_what_mpv_asks_for() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let url = yt::watch_url(ID);
        let asked = args(&["-J", "--format", "bv+ba", "--", &url]);
        assert_eq!(asked_for(&asked), Some((ID, "bv+ba")));
        assert_eq!(asked_for(&args(&["--version"])), None);
    }

    #[test]
    fn the_quick_answer_must_be_whole() {
        let args = ["-J", "--", "url"].map(String::from);
        let quick = quick(&args).unwrap();
        assert_eq!(quick[1], "--extractor-args");
        assert_eq!(quick[3..], ["--", "url"]);
        assert!(whole(r#"{"protocol": "https+https"}"#));
        assert!(whole(r#"{"protocol": "m3u8_native", "is_live": true}"#));
        assert!(!whole(r#"{"protocol": "m3u8_native+https"}"#));
        let json = r#"{"url": "x", "requested_formats": [{"url": "v"}, {"url": "a"}]}"#;
        assert_eq!(addresses(json), ["v", "a"]);
    }

    #[test]
    fn a_failure_is_explained() {
        let data = data("why");
        let link = Link::new(&data, ID, "best").unwrap();
        assert_eq!(reason(&data, ID), None);
        link.save_reason("ERROR: [youtube] x: Private video. Sign in if you've been granted");
        assert_eq!(reason(&data, ID), Some("This video is private"));
        assert_eq!(explain("ERROR: unable to extract player"), None);
        assert_eq!(
            explain("Failed to resolve 'www.youtube.com' ([Errno 11001] getaddrinfo failed)"),
            Some(http::NO_INTERNET)
        );
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn a_link_is_fetched_only_after_a_rest() {
        let data = data("rest");
        let link = |id| Link::new(&data, id, "best");
        let mut ahead = Ahead::default();
        assert_eq!(ahead.rest_on(link(ID), &data), Some(REST));
        assert!(ahead.rest_on(link(ID), &data).is_some_and(|d| d <= REST));
        assert_eq!(ahead.rest_on(link("dQw4w9WgXcQ"), &data), Some(REST));
        assert_eq!(ahead.rest_on(None, &data), None);
        assert_eq!(ahead.done, None);
        let _ = std::fs::remove_dir_all(data);
    }
}
