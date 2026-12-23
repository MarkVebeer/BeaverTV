//! The Jellyfin part's own settings (`settings.conf` in the engine's config
//! folder): whether the next episode plays by itself, how long its card
//! counts down, how intros are skipped, and the languages and the quality
//! picked last. From Catfyn (MIT, see `crates/catfyn-core/LICENSE`).

use crate::skip::Mode;
use catfyn_core::quality::Quality;
use std::path::{Path, PathBuf};

/// Countdown lengths offered, in seconds.
pub const COUNTDOWNS: [u32; 3] = [5, 10, 15];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub autoplay: bool,
    pub countdown: u32,
    /// `None`: intros are not skipped.
    pub skip: Option<Mode>,
    /// What the user last picked in the player. `None`: as the server says.
    pub subtitles: Option<Subtitles>,
    pub audio: Option<String>,
    pub quality: Quality,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subtitles {
    Off,
    /// In this language ("hun").
    On(String),
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            autoplay: true,
            countdown: 10,
            skip: Some(Mode::Manual),
            subtitles: None,
            audio: None,
            quality: Quality::default(),
        }
    }
}

impl Settings {
    pub fn parse(text: &str) -> Self {
        let mut p = Settings::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match (k.trim(), v.trim()) {
                ("autoplay", v) => p.autoplay = v == "true",
                ("countdown", v) => {
                    if let Ok(n) = v.parse::<u32>()
                        && COUNTDOWNS.contains(&n)
                    {
                        p.countdown = n;
                    }
                }
                ("skip_intros", "off") => p.skip = None,
                ("skip_intros", v) => p.skip = Some(Mode::from_key(v)),
                ("subtitles", "off") => p.subtitles = Some(Subtitles::Off),
                ("subtitles", v) => p.subtitles = language(v).map(Subtitles::On),
                ("audio", v) => p.audio = language(v),
                ("quality", v) => {
                    let (height, mbps) = v.split_once(' ').unwrap_or((v, ""));
                    p.quality = Quality::parse(height, mbps);
                }
                _ => {}
            }
        }
        p
    }

    pub fn to_conf(&self) -> String {
        let mut text = format!(
            "# Jellyfin settings\nautoplay = {}\ncountdown = {}\nskip_intros = {}\n",
            self.autoplay,
            self.countdown,
            self.skip.map_or("off", Mode::key),
        );
        match &self.subtitles {
            Some(Subtitles::Off) => text.push_str("subtitles = off\n"),
            Some(Subtitles::On(lang)) => text.push_str(&format!("subtitles = {lang}\n")),
            None => {}
        }
        if let Some(lang) = &self.audio {
            text.push_str(&format!("audio = {lang}\n"));
        }
        if self.quality != Quality::default() {
            let [height, mbps] = quality_words(self.quality);
            text.push_str(&format!("quality = {height} {mbps}\n"));
        }
        text
    }

    /// The next way to skip intros, in `delta`'s direction.
    pub fn cycle_skip(&mut self, delta: i32) {
        const WAYS: [Option<Mode>; 3] = [Some(Mode::Auto), Some(Mode::Manual), None];
        let i = WAYS.iter().position(|w| *w == self.skip).unwrap_or(0) as i32;
        self.skip = WAYS[(i + delta).rem_euclid(3) as usize];
    }
}

/// A quality for the settings file and the control bar: "720" or "original",
/// and "4" or "auto".
pub fn quality_words(q: Quality) -> [String; 2] {
    let word = |n: Option<u32>, none: &str| n.map_or_else(|| none.into(), |n| n.to_string());
    [word(q.height, "original"), word(q.mbps, "auto")]
}

/// A language code as in the files ("hun", "pt-BR"), and not "undefined".
pub fn language(code: &str) -> Option<String> {
    let fine = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    let known = (2..=12).contains(&code.len()) && code.bytes().all(fine) && code != "und";
    known.then(|| code.to_string())
}

fn path(config: &Path) -> PathBuf {
    config.join("settings.conf")
}

pub fn load(config: &Path) -> Settings {
    std::fs::read_to_string(path(config))
        .map(|t| Settings::parse(&t))
        .unwrap_or_default()
}

pub fn save(config: &Path, p: &Settings) -> std::io::Result<()> {
    let file = path(config);
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(file, p.to_conf())
}

/// The next countdown length (`delta` = ±1), staying within [`COUNTDOWNS`].
pub fn cycle_countdown(current: u32, delta: i32) -> u32 {
    let i = COUNTDOWNS.iter().position(|&c| c == current).unwrap_or(1) as i32;
    let j = (i + delta).clamp(0, COUNTDOWNS.len() as i32 - 1) as usize;
    COUNTDOWNS[j]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_countdown() {
        let p = Settings {
            autoplay: false,
            countdown: 15,
            skip: Some(Mode::Auto),
            subtitles: Some(Subtitles::On("hun".into())),
            audio: Some("eng".into()),
            quality: Quality::parse("720", ""),
        };
        assert_eq!(Settings::parse(&p.to_conf()), p);
        let mut p = Settings {
            skip: None,
            subtitles: Some(Subtitles::Off),
            quality: Quality::parse("", "4"),
            ..p
        };
        assert_eq!(Settings::parse(&p.to_conf()), p);
        let ways = [1, 1, -1].map(|step| {
            p.cycle_skip(step);
            p.skip
        });
        assert_eq!(
            ways,
            [Some(Mode::Auto), Some(Mode::Manual), Some(Mode::Auto)]
        );
        assert_eq!([language("x\ny"), language("und")], [None, None]);
        assert_eq!(Settings::parse("countdown = 7"), Settings::default());
        assert_eq!(cycle_countdown(10, 1), 15);
        assert_eq!(cycle_countdown(15, 1), 15);
        assert_eq!(cycle_countdown(5, -1), 5);
    }
}
