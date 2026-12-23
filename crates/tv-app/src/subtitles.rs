//! The size of the subtitles. It is picked in the player, in either section
//! (`assets/player-extras.lua`), and holds for both.

use std::path::{Path, PathBuf};
use tv_platform::dirs;
use tv_player::Client;

fn file() -> PathBuf {
    dirs::config_dir(dirs::APP).join("subtitles.conf")
}

/// Give an mpv the size that was picked last.
pub fn apply(client: &Client) {
    let _ = client.set_property("sub-scale", load(&file()));
}

/// Keep a size that was picked in the player, as mpv's `sub-scale`.
pub fn keep(size: &str) {
    if let Some(size) = parse(size)
        && let Err(e) = save(&file(), size)
    {
        tv_platform::log!("the size of the subtitles was not saved: {e}");
    }
}

fn parse(size: &str) -> Option<f64> {
    size.trim().parse().ok().filter(|s| (0.5..=2.0).contains(s))
}

fn save(file: &Path, size: f64) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(file, format!("size = {size}\n"))
}

fn load(file: &Path) -> f64 {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| parse(text.trim().strip_prefix("size =")?))
        .unwrap_or(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_is_kept_and_a_strange_one_is_not() {
        let dir = std::env::temp_dir().join(format!("tv-subtitles-{}", std::process::id()));
        let file = dir.join("new").join("subtitles.conf");
        assert_eq!(load(&file), 1.0);
        save(&file, 1.25).unwrap();
        assert_eq!(load(&file), 1.25);
        std::fs::write(&file, "size = 40\n").unwrap();
        assert_eq!(load(&file), 1.0);
        assert_eq!(
            ["", "nan", "-1", "1.5"].map(parse),
            [None, None, None, Some(1.5)]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
