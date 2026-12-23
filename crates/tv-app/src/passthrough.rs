//! Sends Dolby and DTS sound to an amplifier as it is, so that the amplifier
//! decodes it. Only when the user wants it (the menu's "Audio passthrough"),
//! and only for Jellyfin: YouTube has no such sound.

use std::sync::atomic::{AtomicBool, Ordering};
use tv_player::{Client, DOLBY_DTS};

/// mpv's option.
pub const OPTION: &str = "audio-spdif";

static WANTED: AtomicBool = AtomicBool::new(false);

/// Turn it on or off, for the next video.
pub fn want(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
}

/// The value of [`OPTION`] for a video at this speed.
pub fn codecs(speed: f64) -> &'static str {
    pick(WANTED.load(Ordering::Relaxed), speed)
}

/// Sound that is not decoded cannot be made faster or slower.
fn pick(wanted: bool, speed: f64) -> &'static str {
    if wanted && (speed - 1.0).abs() < 0.001 {
        DOLBY_DTS
    } else {
        ""
    }
}

/// Write down what became of it. False while the sound is not open yet.
pub fn log(client: &Client) -> bool {
    let text = |name| {
        let value = client.get_property(name).ok()?;
        value.as_str().map(str::to_string)
    };
    let Some(format) = text("audio-out-params/format") else {
        return false;
    };
    if format.starts_with("spdif") {
        tv_platform::log!("the amplifier gets the sound as it is ({format})");
    } else {
        let codec = text("audio-codec-name").unwrap_or_default();
        tv_platform::log!("the sound is decoded here ({codec}), not in the amplifier");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_when_wanted_and_at_the_normal_speed() {
        assert_eq!(pick(true, 1.0), DOLBY_DTS);
        for (wanted, speed) in [(false, 1.0), (true, 1.25), (true, 0.75)] {
            assert_eq!(pick(wanted, speed), "");
        }
    }
}
