//! Makes a video that is smaller than the screen large with more care than mpv
//! does by itself. Only when the user wants it: the menu's "Upscaling", or the
//! first row of the player's quality menu (`assets/player-extras.lua`).
//!
//! The work is done by shaders for mpv on the graphics card. They look at the
//! size of the picture themselves, so nothing runs for a video that is as
//! large as the screen. A card that is too slow gets less to do. Only the
//! sharpening does not know the size, so mpv gets it when the video is there.
//!
//! "Sharp" is "Best" with a sharpening of the finished picture. That does not
//! come closer to the original, but one sees it from the sofa.
//!
//! mpv draws with Direct3D 11 as long as it can. That needs 20 seconds to get
//! ArtCNN ready, and Vulkan 2 (Radeon RX 6700), so mpv changes to Vulkan for it.
//! The next time both have it at once, from mpv's cache.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tv_player::Client;
use tv_player::json::Json;

/// How often to look whether the graphics card keeps up.
const LOOK: Duration = Duration::from_secs(1);
/// It is too slow when it does not keep up this many times in a row.
const SLOW: u32 = 3;
/// The part of a picture's time that the card may work on it.
const BUSY: f64 = 0.85;
/// The part of the pictures that may come late.
const LATE: f64 = 0.1;
/// ArtCNN only runs when the picture gets larger by more than this. Both double
/// it first, and for less than that the usual way is as good, or better.
const ENOUGH: f64 = 1.3;
/// The same for RAVU-lite.
const ENOUGH_LITE: f64 = std::f64::consts::SQRT_2;

/// What the user picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Off,
    Fast,
    Best,
    Sharp,
}

impl Mode {
    pub const ALL: [Self; 4] = [Self::Off, Self::Fast, Self::Best, Self::Sharp];

    /// Its name in the settings and in the player.
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Fast => "fast",
            Self::Best => "best",
            Self::Sharp => "sharp",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }

    fn level(self) -> Level {
        match self {
            Self::Off => Level::Nothing,
            Self::Fast => Level::Ravu,
            Self::Best => Level::Art,
            Self::Sharp => Level::Sharp,
        }
    }
}

/// What runs on the graphics card, from the least work to the most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
enum Level {
    #[default]
    Nothing,
    /// RAVU-lite: filters that were learned from pictures, for every graphics
    /// card.
    Ravu,
    /// ArtCNN, a small neural network. There is one of twice the size, which
    /// needs five times the work for a difference that nobody sees.
    Art,
    /// ArtCNN, and then AMD's RCAS on the picture as large as the screen.
    Sharp,
}

/// The name of a file for mpv, and what is in it.
type Shader = (&'static str, &'static str);

impl Level {
    /// What mpv runs, in this order. ArtCNN also comes trained to take away the
    /// marks of strong compression, for `streamed` video.
    fn shaders(self, streamed: bool) -> Vec<Shader> {
        macro_rules! shader {
            ($name:literal) => {
                (
                    $name,
                    include_str!(concat!("../../../assets/shaders/", $name)),
                )
            };
        }
        let art = if streamed {
            shader!("ArtCNN_C4F16_DS.glsl")
        } else {
            shader!("ArtCNN_C4F16.glsl")
        };
        match self {
            Self::Nothing => vec![],
            Self::Ravu => vec![shader!("RAVU_Lite_AR_r3.glsl")],
            Self::Art => vec![art],
            Self::Sharp => vec![art, shader!("RCAS.glsl")],
        }
    }

    /// ArtCNN is ready in time only with Vulkan.
    fn needs_vulkan(self) -> bool {
        self >= Self::Art
    }

    fn mode(self) -> Mode {
        match self {
            Self::Nothing => Mode::Off,
            Self::Ravu => Mode::Fast,
            Self::Art => Mode::Best,
            Self::Sharp => Mode::Sharp,
        }
    }

    /// What mpv calls it in its list of what it draws with.
    fn traces(self) -> &'static [&'static str] {
        match self {
            Self::Nothing => &[],
            Self::Ravu => &["RAVU"],
            Self::Art => &["ArtCNN"],
            Self::Sharp => &["ArtCNN", "RCAS"],
        }
    }

    /// Nearly all the work of `Sharp` is ArtCNN, so without the sharpening
    /// alone it would still be too much.
    fn less(self) -> Self {
        match self {
            Self::Art | Self::Sharp => Self::Ravu,
            Self::Ravu | Self::Nothing => Self::Nothing,
        }
    }

    /// Whether it does anything for a picture that gets `scale` times larger.
    fn runs(self, scale: f64) -> bool {
        match self {
            Self::Nothing => false,
            Self::Ravu => scale > ENOUGH_LITE,
            Self::Art | Self::Sharp => scale > ENOUGH,
        }
    }
}

struct State {
    mode: Mode,
    /// Picked in the player, and not in the settings yet.
    picked: bool,
    /// This was too much for the graphics card, at so many pixels a second.
    too_much: Option<(Level, f64)>,
    /// The last video needed Vulkan, so the next one likely does.
    vulkan: bool,
    /// Whether Vulkan works on this PC. `None` before the first try.
    works: Option<bool>,
    /// Counts the videos and the picks. A thread that looks after an older one
    /// ends.
    visit: u64,
}

impl State {
    const fn new() -> Self {
        Self {
            mode: Mode::Off,
            picked: false,
            too_much: None,
            vulkan: true,
            works: None,
            visit: 0,
        }
    }

    /// What to run for a video with so many pixels a second.
    fn level(&self, pixels: f64) -> Level {
        let level = match self.mode.level() {
            level if level.needs_vulkan() && self.works == Some(false) => Level::Ravu,
            level => level,
        };
        match self.too_much {
            Some((slow, at)) if pixels > at * 0.95 => level.min(slow.less()),
            _ => level,
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State::new());

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Set it for the next video.
pub fn want(mode: Mode) {
    state().mode = mode;
}

/// What was picked in the player since the last call, for the settings.
pub fn picked() -> Option<Mode> {
    let mut state = state();
    std::mem::take(&mut state.picked).then_some(state.mode)
}

/// Get mpv ready for a session. The size of the video is not known yet.
pub fn apply(client: &Client) {
    let (mode, mut level, vulkan, works) = {
        let state = state();
        (state.mode, state.level(0.0), state.vulkan, state.works)
    };
    let vulkan = vulkan && level.needs_vulkan();
    // Nothing is on the screen yet, so nobody sees the change.
    let _ = client.set_property("gpu-api", api(vulkan));
    if level.needs_vulkan() && !(vulkan && works == Some(true)) {
        // With Direct3D the picture would stand still for a long time. `watch`
        // looks what it is.
        level = Level::Nothing;
    }
    // The sharpening would also run for a video as large as the screen. It
    // waits for `watch`, which knows the size.
    run(client, level.min(Level::Art));
    tell(client, mode);
}

/// A video has just opened in `client`.
pub fn opened(client: &Arc<Client>) {
    look_after(client, false);
}

/// The session is over.
pub fn closed() {
    state().visit += 1;
}

/// The viewer picked `mode` in the player.
pub fn pick(client: &Arc<Client>, mode: &str) {
    let Some(mode) = Mode::parse(mode) else {
        return;
    };
    {
        let mut state = state();
        state.mode = mode;
        state.picked = true;
        // Whoever asks again wants to see it for themselves.
        state.too_much = None;
    }
    look_after(client, true);
}

/// Run what the user wants, and less if the graphics card is too slow.
/// `asked`: say what happens. Off and on look alike in many scenes, so the
/// picture alone does not tell.
fn look_after(client: &Arc<Client>, asked: bool) {
    let (visit, mode) = {
        let mut state = state();
        state.visit += 1;
        (state.visit, state.mode)
    };
    if mode == Mode::Off {
        run(client, Level::Nothing);
        if asked {
            toast(client, "Upscaling is off");
        }
        return tell(client, mode);
    }
    let client = client.clone();
    std::thread::spawn(move || watch(&client, visit, asked));
}

fn watch(client: &Client, visit: u64, asked: bool) {
    let current = || state().visit == visit;
    // The first picture says how large the video is.
    let video = loop {
        if !current() || client.silence() > Duration::from_secs(5) {
            return;
        }
        if let Some(video) = Video::of(client) {
            break video;
        }
        std::thread::sleep(LOOK / 4);
    };
    let mut level = state().level(video.pixels());
    // The curve of an HDR picture is not what the shaders expect.
    let runs = |level: Level| !video.hdr && level.runs(video.scale);
    let vulkan = level.needs_vulkan() && runs(level);
    state().vulkan = vulkan;
    if vulkan {
        let works = draw_with(client, true);
        state().works = Some(works);
        if !works {
            tv_platform::log!("Vulkan does not work, so ArtCNN does not run");
            level = Level::Ravu;
        }
    } else if !asked {
        // The usual way is better for a large video: it stays on the card.
        run(client, Level::Nothing);
        draw_with(client, false);
    }
    if !runs(level) {
        run(client, Level::Nothing);
        if asked && level != Level::Nothing {
            let why = if video.hdr {
                "Upscaling is only for videos without HDR"
            } else {
                "No upscaling needed: the video is about as large as the screen"
            };
            toast(client, why);
        }
        return;
    }
    run(client, level);
    tell(client, level.mode());
    let what = video.larger(level);
    let start = Instant::now();
    while current() && !draws(client, level) {
        if start.elapsed() > Duration::from_secs(3) {
            tv_platform::log!("mpv does not say that it draws with {level:?} ({what})");
            break;
        }
        std::thread::sleep(LOOK / 10);
    }
    if current() && draws(client, level) {
        tv_platform::log!("{what}, with {level:?}");
        if asked {
            toast(client, &what);
        }
    }
    let mut slow = 0;
    let mut before = None;
    while current() && level != Level::Nothing {
        std::thread::sleep(LOOK);
        let Some(now) = Load::of(client) else {
            // Paused, waiting for data, or gone.
            (slow, before) = (0, None);
            if client.silence() > Duration::from_secs(5) {
                return;
            }
            continue;
        };
        let late = before.replace(now).map_or(0.0, |b| now.late_since(b));
        if now.busy < BUSY && late < LATE {
            slow = 0;
            continue;
        }
        slow += 1;
        if slow < SLOW || !current() {
            continue;
        }
        tv_platform::log!(
            "{level:?} is too much for the graphics card ({:.0}% busy, {:.0}% late)",
            now.busy * 100.0,
            late * 100.0
        );
        state().too_much = Some((level, video.pixels()));
        let mode = level.mode();
        level = level.less();
        run(client, level);
        tell(client, level.mode());
        if level.mode() != mode {
            let now = match level.mode() {
                Mode::Off => "off",
                _ => "on Fast",
            };
            let text = format!("Too much for the graphics card: Upscaling is {now} for this video");
            toast(client, &text);
        }
        (slow, before) = (0, None);
    }
}

fn api(vulkan: bool) -> &'static str {
    // Direct3D when there is no Vulkan: a picture in any case.
    if vulkan { "vulkan,d3d11" } else { "auto" }
}

/// Let mpv draw with Vulkan, or as usual. While a video plays, its picture is
/// away for a second. False when mpv did not do it.
fn draw_with(client: &Client, vulkan: bool) -> bool {
    let now = || {
        let context = client.get_property("current-gpu-context").ok()?;
        Some(context.as_str()? == "winvk")
    };
    if now() == Some(vulkan) {
        return true;
    }
    if client.set_property("gpu-api", api(vulkan)).is_err() {
        return false;
    }
    for _ in 0..50 {
        if let Some(now) = now() {
            return now == vulkan;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

fn number(client: &Client, name: &str) -> Option<f64> {
    client.get_property(name).ok()?.as_f64()
}

fn is_on(client: &Client, name: &str) -> bool {
    client.get_property(name).ok().and_then(|v| v.as_bool()) == Some(true)
}

/// What there is to make larger.
struct Video {
    width: f64,
    height: f64,
    /// Pictures a second.
    rate: f64,
    /// What there is for it on the screen.
    wide: f64,
    high: f64,
    /// How many times larger the screen shows it.
    scale: f64,
    hdr: bool,
}

impl Video {
    fn of(client: &Client) -> Option<Self> {
        let get = |name| number(client, name).filter(|n| *n > 0.0);
        let (width, height) = (get("video-params/w")?, get("video-params/h")?);
        let (wide, high) = (get("osd-width")?, get("osd-height")?);
        let curve = client.get_property("video-params/gamma").ok()?;
        Some(Self {
            width,
            height,
            rate: get("container-fps").unwrap_or(30.0),
            wide,
            high,
            scale: (wide / width).min(high / height),
            hdr: matches!(curve.as_str(), Some("pq" | "hlg")),
        })
    }

    fn pixels(&self) -> f64 {
        self.width * self.height * self.rate
    }

    /// What `level` does with it, for the viewer.
    fn larger(&self, level: Level) -> String {
        let name = match level.mode() {
            Mode::Off => "Off",
            Mode::Fast => "Fast",
            Mode::Best => "Best",
            Mode::Sharp => "Sharp",
        };
        // 854 × 480 is not quite 16:9, and mpv fills the screen with it.
        let large = |side: f64, screen: f64| {
            let side = side * self.scale;
            if screen - side < 3.0 { screen } else { side }
        };
        let (width, height) = (self.width, self.height);
        let (wide, high) = (large(width, self.wide), large(height, self.high));
        format!("Upscaling {name}: {width:.0} × {height:.0} to {wide:.0} × {high:.0}")
    }
}

/// How the graphics card keeps up.
#[derive(Clone, Copy)]
struct Load {
    /// The part of the time that it works on the pictures.
    busy: f64,
    /// So far: pictures that did not come in time, and the position.
    late: f64,
    at: f64,
    rate: f64,
}

impl Load {
    fn of(client: &Client) -> Option<Self> {
        if is_on(client, "pause") || is_on(client, "paused-for-cache") || is_on(client, "seeking") {
            return None;
        }
        let rate = number(client, "container-fps")? * number(client, "speed")?;
        let passes = client.get_property("vo-passes").ok()?;
        let late = ["frame-drop-count", "vo-delayed-frame-count"];
        Some(Self {
            busy: seconds(&passes) * rate,
            late: late.into_iter().filter_map(|n| number(client, n)).sum(),
            at: number(client, "time-pos")?,
            rate,
        })
    }

    /// The part of the pictures that came late since `before`.
    fn late_since(self, before: Self) -> f64 {
        let pictures = (self.at - before.at) * self.rate;
        // Also after a jump: the first pictures from there do not count.
        if pictures < 1.0 || pictures > 5.0 * self.rate {
            return 0.0;
        }
        (self.late - before.late).max(0.0) / pictures
    }
}

/// Whether mpv drew the last picture with all shaders of `level`.
fn draws(client: &Client, level: Level) -> bool {
    let passes = client.get_property("vo-passes").ok();
    passes.is_some_and(|passes| names(&passes, level))
}

fn names(passes: &Json, level: Level) -> bool {
    // While the video is paused, mpv only draws the same picture again.
    let lists = ["fresh", "redraw"]
        .into_iter()
        .filter_map(|k| passes.get(k)?.as_arr());
    let texts: Vec<_> = lists
        .flatten()
        .filter_map(|p| p.get("desc")?.as_str())
        .collect();
    let has = |name: &&str| texts.iter().any(|text| text.contains(*name));
    let traces = level.traces();
    !traces.is_empty() && traces.iter().all(has)
}

/// How long the graphics card needs for a new picture, from mpv's list of what
/// it does for one.
fn seconds(passes: &Json) -> f64 {
    let fresh = passes.get("fresh").and_then(Json::as_arr).unwrap_or(&[]);
    let one = |pass: &Json| pass.get("avg").and_then(Json::as_f64);
    fresh.iter().filter_map(one).sum::<f64>() / 1e9
}

/// Give mpv the shaders of `level`, unless it has them.
fn run(client: &Client, level: Level) {
    // Only the mpv of YouTube has yt-dlp.
    let shaders = level.shaders(is_on(client, "ytdl"));
    let paths = shaders.into_iter().map(|(name, text)| file(name, text));
    let paths: Vec<_> = match paths.collect::<std::io::Result<Vec<_>>>() {
        Ok(paths) => paths.iter().map(|p| p.display().to_string()).collect(),
        Err(e) => return tv_platform::log!("no upscaling: {e}"),
    };
    let list = client.get_property("glsl-shaders").ok();
    let has = list.as_ref().and_then(Json::as_arr).unwrap_or(&[]);
    if has
        .iter()
        .filter_map(Json::as_str)
        .eq(paths.iter().map(String::as_str))
    {
        return;
    }
    let change = |what: &str, value: &str| {
        let command = ["change-list", "glsl-shaders", what, value];
        let _ = client.send(&command.map(Into::into));
    };
    change("clr", "");
    for path in &paths {
        change("append", path);
    }
}

/// Put a shader that is built into the program where mpv can read it.
fn file(name: &str, text: &str) -> std::io::Result<PathBuf> {
    let dir = tv_platform::dirs::cache_dir(tv_platform::dirs::APP).join("shaders");
    let path = dir.join(name);
    // The other section's mpv may have the file open.
    if std::fs::metadata(&path).is_ok_and(|m| m.len() == text.len() as u64) {
        return Ok(path);
    }
    std::fs::create_dir_all(&dir)?;
    std::fs::write(&path, text)?;
    Ok(path)
}

/// Show in the quality menu what is on.
fn tell(client: &Client, mode: Mode) {
    let _ = client.send(&[
        "script-message".into(),
        "tv-upscaling".into(),
        mode.name().into(),
    ]);
}

fn toast(client: &Client, text: &str) {
    let _ = client.send(&["script-message".into(), "tv-toast".into(), text.into()]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tv_player::json::parse_json;

    #[test]
    fn a_card_that_was_too_slow_gets_less_for_as_large_a_video() {
        let mut state = State {
            mode: Mode::Best,
            ..State::new()
        };
        let (hd, small) = (1920.0 * 1080.0 * 60.0, 1280.0 * 720.0 * 24.0);
        assert_eq!(state.level(hd), Level::Art);
        state.too_much = Some((Level::Art, hd));
        assert_eq!(state.level(hd), Level::Ravu);
        assert_eq!(state.level(small), Level::Art);
        state.works = Some(false);
        assert_eq!(state.level(small), Level::Ravu);
        state.mode = Mode::Off;
        assert_eq!(state.level(hd), Level::Nothing);
        // Down to nothing, step by step.
        for (mode, name) in [(Mode::Best, "best"), (Mode::Sharp, "sharp")] {
            let steps = std::iter::successors(Some(mode.level()), |l| Some(l.less()));
            let modes: Vec<_> = steps.take(4).map(|l| l.mode().name()).collect();
            assert_eq!(modes, [name, "fast", "off", "off"]);
        }
    }

    #[test]
    fn sharp_needs_what_best_needs() {
        let mut state = State {
            mode: Mode::Sharp,
            ..State::new()
        };
        let (hd, small) = (1920.0 * 1080.0 * 60.0, 1280.0 * 720.0 * 24.0);
        assert_eq!(state.level(hd), Level::Sharp);
        // What was too much for Best is too much for Sharp.
        state.too_much = Some((Level::Art, hd));
        assert_eq!(state.level(hd), Level::Ravu);
        assert_eq!(state.level(small), Level::Sharp);
        state.works = Some(false);
        assert_eq!(state.level(small), Level::Ravu);
        // The same ArtCNN runs first in both.
        for streamed in [false, true] {
            let (best, sharp) = (Level::Art, Level::Sharp);
            assert_eq!(sharp.shaders(streamed)[..1], best.shaders(streamed)[..]);
        }
    }

    #[test]
    fn it_is_for_pictures_that_get_larger() {
        for (level, scale, runs) in [
            (Level::Art, 1.0, false),
            (Level::Art, 1.33, true),
            (Level::Sharp, 1.0, false),
            (Level::Sharp, 1.33, true),
            (Level::Ravu, 1.33, false),
            (Level::Ravu, 1.5, true),
            (Level::Nothing, 3.0, false),
        ] {
            assert_eq!(level.runs(scale), runs, "{level:?} {scale}");
        }
        // The shaders have the same condition.
        let (_, text) = Level::Ravu.shaders(false)[0];
        assert_eq!(text.matches("OUTPUT.h / 0.707106 <").count(), 2);
        assert!(format!("{}", 1.0 / ENOUGH_LITE).starts_with("0.707106"));
        for streamed in [false, true] {
            let (_, text) = Level::Art.shaders(streamed)[0];
            assert!(text.contains(&format!("//!WHEN OUTPUT.w LUMA.w / {ENOUGH} >")));
        }
        // The sharpening cannot tell, so a condition there would be wrong.
        let (_, text) = Level::Sharp.shaders(false)[1];
        assert!(!text.contains("//!WHEN"));
    }

    #[test]
    fn a_graphics_card_that_does_not_keep_up_is_noticed() {
        let passes = parse_json(
            r#"{"fresh":[{"desc":"a","avg":9000000},{"desc":"b","avg":1000000}],"redraw":[{"avg":5}]}"#,
        );
        assert!((seconds(&passes.unwrap()) - 0.01).abs() < 1e-9);
        assert_eq!(seconds(&Json::Null), 0.0);
        let at = |at, late| Load {
            busy: 0.0,
            late,
            at,
            rate: 50.0,
        };
        assert_eq!(at(11.0, 7.0).late_since(at(10.0, 2.0)), 0.1);
        // After a jump, and while it stands still.
        assert_eq!(at(90.0, 7.0).late_since(at(10.0, 2.0)), 0.0);
        assert_eq!(at(10.0, 7.0).late_since(at(10.0, 2.0)), 0.0);
    }

    #[test]
    fn the_names_are_the_ones_of_the_player() {
        let bar = include_str!("../../../assets/player-extras.lua");
        for mode in Mode::ALL {
            assert_eq!(Mode::parse(mode.name()), Some(mode));
            assert!(bar.contains(&format!("{{ \"{}\", ", mode.name())));
        }
        assert_eq!(Mode::parse("max"), None);
    }

    #[test]
    fn the_viewer_hears_what_mpv_really_draws() {
        for (height, high) in [(356.0, 1067), (480.0, 1440)] {
            let video = Video {
                width: 854.0,
                height,
                rate: 24.0,
                wide: 2560.0,
                high: 1440.0,
                scale: 2560.0 / 854.0,
                hdr: false,
            };
            let text = format!("Upscaling Best: 854 × {height} to 2560 × {high}");
            assert_eq!(video.larger(Level::Art), text);
        }
        let playing = r#"{"fresh":[{"desc":"ArtCNN C4F16 (Conv2D)"}],"redraw":[]}"#;
        let paused = r#"{"fresh":[],"redraw":[{"desc":"RAVU-Lite-AR (step1, r3)"}]}"#;
        for (passes, art, ravu) in [(playing, true, false), (paused, false, true)] {
            let passes = parse_json(passes).unwrap();
            assert_eq!(names(&passes, Level::Art), art);
            assert_eq!(names(&passes, Level::Ravu), ravu);
            // ArtCNN alone is not Sharp.
            assert!(!names(&passes, Level::Sharp));
            assert!(!names(&passes, Level::Nothing));
        }
        let sharp = r#"{"fresh":[{"desc":"ArtCNN C4F16 (Conv2D)"},{"desc":"RCAS (sharpen)"}]}"#;
        assert!(names(&parse_json(sharp).unwrap(), Level::Sharp));
        // The shaders bear these names.
        for level in [Level::Nothing, Level::Ravu, Level::Art, Level::Sharp] {
            for streamed in [false, true] {
                let shaders = level.shaders(streamed);
                assert_eq!(shaders.len(), level.traces().len());
                for ((_, text), trace) in shaders.iter().zip(level.traces()) {
                    assert!(text.contains(&format!("//!DESC {trace}")));
                }
            }
        }
    }

    /// A window that nobody sees, as large as a TV.
    fn hidden_window() -> isize {
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DispatchMessageW, GetMessageW, MSG, WS_CLIPCHILDREN, WS_EX_NOACTIVATE,
            WS_POPUP,
        };
        let (send, window) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let class = windows_sys::w!("STATIC");
            let (style, none) = (WS_POPUP | WS_CLIPCHILDREN, null_mut());
            // SAFETY: a plain window of a class Windows has. This thread made
            // it and handles its messages until the test ends.
            unsafe {
                let window = CreateWindowExW(
                    WS_EX_NOACTIVATE,
                    class,
                    null(),
                    style,
                    0,
                    0,
                    1920,
                    1080,
                    none,
                    none,
                    none,
                    null(),
                );
                send.send(window as isize).unwrap();
                let mut message = MSG::default();
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                    DispatchMessageW(&message);
                }
            }
        });
        window.recv().unwrap()
    }

    /// Nothing shows on the screen:
    /// `cargo test -p tv-app upscaling -- --ignored --nocapture`
    #[test]
    #[ignore = "needs mpv and a graphics card with Vulkan"]
    fn mpv_takes_vulkan_for_art_and_goes_back() {
        let cache = tv_platform::dirs::cache_dir(tv_platform::dirs::APP).join("gpu-test");
        let mut player = tv_player::Player::new(tv_player::Config {
            mpv: std::env::var_os("TV_PLAYER_MPV").map(Into::into),
            window: Some(hidden_window()),
            extra_args: vec![
                "--ao=null".into(),
                format!("--gpu-shader-cache-dir={}", cache.display()),
            ],
            ..tv_player::Config::default()
        });
        player.start().unwrap();
        let client = player.client().unwrap().clone();
        let context = || {
            let context = client.get_property("current-gpu-context").ok()?;
            Some(context.as_str()?.to_string())
        };
        let shader = || {
            let passes = client.get_property("vo-passes").ok()?;
            let names = passes.get("fresh")?.as_arr()?.iter();
            let names = names.filter_map(|p| Some(p.get("desc")?.as_str()?.to_string()));
            let names: Vec<_> = names.collect();
            let has = |what: &str| names.iter().any(|n| n.contains(what));
            Some((has("ArtCNN"), has("RAVU"), has("RCAS")))
        };
        let play = |size: &str| {
            let video = format!("av://lavfi:testsrc2=size={size}:rate=24");
            apply(&client);
            let _ = client.command(&["loadfile".into(), video.as_str().into()]);
            let width = size.split('x').next().unwrap().parse().ok();
            let start = Instant::now();
            while number(&client, "video-params/w") != width {
                assert!(start.elapsed() < Duration::from_secs(10), "{size}");
                std::thread::sleep(Duration::from_millis(5));
            }
            opened(&client);
        };
        let wait = |what: &str, vulkan: bool, runs: (bool, bool, bool)| {
            let start = Instant::now();
            let fits = || context().is_some_and(|c| (c == "winvk") == vulkan);
            while !(fits() && shader() == Some(runs)) {
                let (is, now) = (context(), shader());
                assert!(
                    start.elapsed() < Duration::from_secs(20),
                    "{what}: {is:?} {now:?}"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
            println!("{what}: {:.2} s", start.elapsed().as_secs_f64());
        };
        let (art, ravu) = ((true, false, false), (false, true, false));
        let (sharp, plain) = ((true, false, true), (false, false, false));
        want(Mode::Best);
        play("1280x720");
        wait("Best, the first video", true, art);
        play("960x540");
        wait("Best, the next video", true, art);
        play("1920x1080");
        wait("Best, as large as the screen", false, plain);
        play("1280x720");
        wait("Best, small again", true, art);
        pick(&client, "fast");
        wait("Fast while it plays", true, ravu);
        pick(&client, "off");
        wait("Off while it plays", true, plain);
        play("1280x720");
        wait("Off", false, plain);
        pick(&client, "fast");
        wait("Fast", false, ravu);
        pick(&client, "best");
        wait("Best while it plays", true, art);
        pick(&client, "sharp");
        wait("Sharp while it plays", true, sharp);
        play("960x540");
        wait("Sharp, the next video", true, sharp);
        play("1920x1080");
        wait("Sharp, as large as the screen", false, plain);
        play("1280x720");
        wait("Sharp, small again", true, sharp);
        pick(&client, "best");
        wait("Best after Sharp", true, art);
        closed();
        drop(player);
        let _ = std::fs::remove_dir_all(cache);
    }
}
