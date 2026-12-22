//! Where an app keeps its files. `app` is the folder name ("cattube").

use std::path::{Path, PathBuf};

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

/// Short-lived files (request headers, the player's config): the user's
/// own temp folder.
pub fn runtime_dir() -> PathBuf {
    std::env::temp_dir()
}

/// An installed app's `share\app` folder next to the exe, when it holds
/// `marker`.
pub fn installed_share(app: &str, marker: &str) -> Option<PathBuf> {
    share_in(std::env::current_exe().ok()?.parent()?, app, marker)
}

fn share_in(root: &Path, app: &str, marker: &str) -> Option<PathBuf> {
    let dir = root.join("share").join(app);
    dir.join(marker).is_file().then_some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn share_folder_needs_its_marker() {
        let root = std::env::temp_dir().join(format!("tv-share-{}", std::process::id()));
        let share = root.join("share").join("app");
        std::fs::create_dir_all(&share).unwrap();
        assert_eq!(share_in(&root, "app", "osd.lua"), None);
        std::fs::write(share.join("osd.lua"), "").unwrap();
        assert_eq!(share_in(&root, "app", "osd.lua"), Some(share));
        std::fs::remove_dir_all(root).unwrap();
    }
}
