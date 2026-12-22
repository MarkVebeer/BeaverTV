//! The Jellyfin part's own settings (`settings.conf` in the engine's config
//! folder): whether the next episode plays by itself, and how long its card
//! counts down. From Catfyn (MIT, see `crates/catfyn-core/LICENSE`).

use std::path::{Path, PathBuf};

/// Countdown lengths offered, in seconds.
pub const COUNTDOWNS: [u32; 3] = [5, 10, 15];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub autoplay: bool,
    pub countdown: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            autoplay: true,
            countdown: 10,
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
                _ => {}
            }
        }
        p
    }

    pub fn to_conf(&self) -> String {
        format!(
            "# Jellyfin settings\nautoplay = {}\ncountdown = {}\n",
            self.autoplay, self.countdown
        )
    }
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
        };
        assert_eq!(Settings::parse(&p.to_conf()), p);
        assert_eq!(Settings::parse("countdown = 7"), Settings::default());
        assert_eq!(cycle_countdown(10, 1), 15);
        assert_eq!(cycle_countdown(15, 1), 15);
        assert_eq!(cycle_countdown(5, -1), 5);
    }
}
