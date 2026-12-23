//! The picture settings of a stream (`moonlight.conf` in the app's config
//! folder). Every stream gets them on its command line, so Moonlight's own
//! settings stay as they are.

use std::path::PathBuf;
use tv_platform::dirs;

/// Heights of 16:9 pictures. 0: what fits the screen.
const HEIGHTS: [u32; 5] = [0, 720, 1080, 1440, 2160];
const RATES: [u32; 6] = [30, 60, 90, 120, 144, 165];
/// In Mbps. 0: what Moonlight suggests for the picture.
const BITRATES: [u32; 11] = [0, 5, 10, 15, 20, 30, 40, 60, 80, 100, 150];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub height: u32,
    pub rate: u32,
    pub bitrate: u32,
    pub hdr: bool,
}

/// The lines of the settings screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    Resolution,
    Rate,
    Bitrate,
    Hdr,
}

pub const LINES: [Line; 4] = [Line::Resolution, Line::Rate, Line::Bitrate, Line::Hdr];

impl Default for Settings {
    fn default() -> Self {
        Self {
            height: 0,
            rate: 60,
            bitrate: 0,
            hdr: false,
        }
    }
}

/// The value one step further, staying within the list.
fn step(values: &[u32], value: u32, by: isize) -> u32 {
    let at = values.iter().position(|&v| v == value).unwrap_or(0);
    values[at.saturating_add_signed(by).min(values.len() - 1)]
}

fn width(height: u32) -> u32 {
    height * 16 / 9
}

impl Settings {
    /// Left and right change a value by one step.
    pub fn change(&mut self, line: Line, by: isize) {
        match line {
            Line::Resolution => self.height = step(&HEIGHTS, self.height, by),
            Line::Rate => self.rate = step(&RATES, self.rate, by),
            Line::Bitrate => self.bitrate = step(&BITRATES, self.bitrate, by),
            Line::Hdr => self.hdr = !self.hdr,
        }
    }

    pub fn value(&self, line: Line) -> String {
        match line {
            Line::Resolution if self.height == 0 => "Fit the screen".into(),
            Line::Resolution => format!("{} × {}", width(self.height), self.height),
            Line::Rate => format!("{} FPS", self.rate),
            Line::Bitrate if self.bitrate == 0 => "Automatic".into(),
            Line::Bitrate => format!("{} Mbps", self.bitrate),
            Line::Hdr => if self.hdr { "On" } else { "Off" }.into(),
        }
    }

    /// Moonlight's options on a screen of this size.
    pub fn args(&self, (w, h): (u32, u32)) -> Vec<String> {
        let height = match self.height {
            0 => HEIGHTS
                .into_iter()
                .rev()
                .find(|&height| height > 0 && height <= h && width(height) <= w)
                .unwrap_or(720),
            chosen => chosen,
        };
        let mut args = vec![
            "--resolution".into(),
            format!("{}x{height}", width(height)),
            "--fps".into(),
            self.rate.to_string(),
            "--display-mode".into(),
            "borderless".into(),
            if self.hdr { "--hdr" } else { "--no-hdr" }.into(),
            // On the graphics card, and on the processor only where the card
            // cannot, whatever Moonlight's own settings say.
            "--video-decoder".into(),
            "auto".into(),
            // Home leaves the game running; closing it is a button here.
            "--no-quit-after".into(),
        ];
        if self.bitrate > 0 {
            args.extend(["--bitrate".into(), (self.bitrate * 1000).to_string()]);
        }
        args
    }

    fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for (name, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let known = |values: &[u32], old: u32| {
                let value = value.trim().parse().ok();
                value.filter(|v| values.contains(v)).unwrap_or(old)
            };
            match name.trim() {
                "height" => s.height = known(&HEIGHTS, s.height),
                "fps" => s.rate = known(&RATES, s.rate),
                "bitrate" => s.bitrate = known(&BITRATES, s.bitrate),
                "hdr" => s.hdr = value.trim() == "true",
                _ => {}
            }
        }
        s
    }

    fn to_conf(self) -> String {
        format!(
            "height = {}\nfps = {}\nbitrate = {}\nhdr = {}\n",
            self.height, self.rate, self.bitrate, self.hdr
        )
    }

    pub fn load() -> Self {
        let text = std::fs::read_to_string(path()).unwrap_or_default();
        Self::parse(&text)
    }

    pub fn save(self) -> std::io::Result<()> {
        std::fs::create_dir_all(dirs::config_dir(dirs::APP))?;
        std::fs::write(path(), self.to_conf())
    }
}

fn path() -> PathBuf {
    dirs::config_dir(dirs::APP).join("moonlight.conf")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_fits_the_screen_and_is_16_to_9() {
        let resolution = |screen| Settings::default().args(screen)[1].clone();
        assert_eq!(resolution((1920, 1080)), "1920x1080");
        assert_eq!(resolution((3440, 1440)), "2560x1440");
        assert_eq!(resolution((3840, 2160)), "3840x2160");
        assert_eq!(resolution((1280, 1024)), "1280x720");
        assert_eq!(resolution((800, 600)), "1280x720");
    }

    #[test]
    fn values_stop_at_the_ends_and_survive_a_restart() {
        let mut s = Settings::default();
        s.change(Line::Resolution, -1);
        assert_eq!(s.height, 0);
        for _ in 0..20 {
            s.change(Line::Bitrate, 1);
            s.change(Line::Rate, 1);
        }
        s.change(Line::Hdr, 1);
        assert_eq!((s.bitrate, s.rate, s.hdr), (150, 165, true));
        assert_eq!(Settings::parse(&s.to_conf()), s);
        assert!(s.args((1920, 1080)).ends_with(&["150000".into()]));
        assert_eq!(Settings::parse("fps = 61\nhdr"), Settings::default());
    }
}
