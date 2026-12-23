//! Where an app keeps its files. `app` is the folder name ("cattube").

use std::path::{Path, PathBuf};

/// The app's own folder name. The YouTube and Jellyfin files are in the
/// folders of the engines ("cattube", "catfyn").
pub const APP: &str = "BeaverTV";
/// The app's name up to version 0.2.0.
const OLD_APP: &str = "tv-kliens";

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// `%APPDATA%` or `%LOCALAPPDATA%`, else its usual place in the profile.
fn app_data(name: &str, fallback: &str) -> PathBuf {
    var(name)
        .or_else(|| var("USERPROFILE").map(|p| p.join("AppData").join(fallback)))
        .unwrap_or_else(std::env::temp_dir)
}

/// Accounts and settings: `%APPDATA%\app`.
pub fn config_dir(app: &str) -> PathBuf {
    app_data("APPDATA", "Roaming").join(app)
}

/// Pictures from the server: `%LOCALAPPDATA%\app\cache`.
pub fn cache_dir(app: &str) -> PathBuf {
    app_data("LOCALAPPDATA", "Local").join(app).join("cache")
}

/// Downloaded tools and saved positions: `%LOCALAPPDATA%\app\data`.
pub fn data_home(app: &str) -> PathBuf {
    app_data("LOCALAPPDATA", "Local").join(app).join("data")
}

/// Take over the settings and logs from before the app was called BeaverTV.
/// Call it first, before anything makes the new folders.
pub fn adopt_old() {
    for (name, fallback) in [("APPDATA", "Roaming"), ("LOCALAPPDATA", "Local")] {
        let parent = app_data(name, fallback);
        adopt(&parent.join(OLD_APP), &parent.join(APP));
    }
}

/// Move `old` to `new`, unless `new` is there already.
fn adopt(old: &Path, new: &Path) {
    if old.is_dir() && !new.exists() {
        // Without this the app starts with its usual settings.
        let _ = std::fs::rename(old, new);
    }
}

/// Short-lived files (request headers): the user's
/// own temp folder.
pub fn runtime_dir() -> PathBuf {
    std::env::temp_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_files_move_once_and_never_over_new_ones() {
        let dir = std::env::temp_dir().join(format!("tv-adopt-{}", std::process::id()));
        let (old, new) = (dir.join("old"), dir.join("new"));
        let set = |folder: &Path, text: &str| {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("a.conf"), text).unwrap();
        };
        let get = |folder: &Path| std::fs::read_to_string(folder.join("a.conf")).unwrap();
        set(&old, "1");
        adopt(&old, &new);
        assert_eq!(get(&new), "1");
        assert!(!old.exists());
        set(&old, "2");
        adopt(&old, &new);
        assert_eq!(get(&new), "1");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folders_are_absolute_and_apart() {
        let all = [
            config_dir("tvtest"),
            cache_dir("tvtest"),
            data_home("tvtest"),
        ];
        for d in &all {
            assert!(d.is_absolute(), "{}", d.display());
            assert!(d.components().any(|c| c.as_os_str() == "tvtest"));
        }
        assert_ne!(all[0], all[1]);
        assert_ne!(all[1], all[2]);
        assert!(runtime_dir().is_absolute());
    }
}
