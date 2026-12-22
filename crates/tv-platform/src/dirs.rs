//! Where an app keeps its files. `app` is the folder name ("cattube").

use std::path::{Path, PathBuf};

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(not(windows))]
fn xdg(name: &str, fallback: &str) -> PathBuf {
    var(name).unwrap_or_else(|| {
        var("HOME")
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join(fallback)
    })
}

/// `%APPDATA%` or `%LOCALAPPDATA%`, else its usual place in the profile.
#[cfg(windows)]
fn app_data(name: &str, fallback: &str) -> PathBuf {
    var(name)
        .or_else(|| var("USERPROFILE").map(|p| p.join("AppData").join(fallback)))
        .unwrap_or_else(std::env::temp_dir)
}

/// Accounts and settings: `~/.config/app`, `%APPDATA%\app`.
pub fn config_dir(app: &str) -> PathBuf {
    #[cfg(windows)]
    return app_data("APPDATA", "Roaming").join(app);
    #[cfg(not(windows))]
    return xdg("XDG_CONFIG_HOME", ".config").join(app);
}

/// Pictures from the server: `~/.cache/app`, `%LOCALAPPDATA%\app\cache`.
pub fn cache_dir(app: &str) -> PathBuf {
    #[cfg(windows)]
    return app_data("LOCALAPPDATA", "Local").join(app).join("cache");
    #[cfg(not(windows))]
    return xdg("XDG_CACHE_HOME", ".cache").join(app);
}

/// Downloaded tools and saved positions: `~/.local/share/app`,
/// `%LOCALAPPDATA%\app\data`.
pub fn data_home(app: &str) -> PathBuf {
    #[cfg(windows)]
    return app_data("LOCALAPPDATA", "Local").join(app).join("data");
    #[cfg(not(windows))]
    return xdg("XDG_DATA_HOME", ".local/share").join(app);
}

/// Short-lived files (request headers, the player's config). On Windows the
/// user's own temp folder.
pub fn runtime_dir() -> PathBuf {
    #[cfg(windows)]
    return std::env::temp_dir();
    #[cfg(not(windows))]
    return var("XDG_RUNTIME_DIR").unwrap_or_else(|| PathBuf::from("/tmp"));
}

/// An installed app's `share/app` folder holding `marker`: next to the
/// binary's folder (Linux packages), or in the binary's own folder (Windows,
/// where the exe sits at the top of the install folder).
pub fn installed_share(app: &str, marker: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bin = exe.parent()?;
    let own = cfg!(windows).then_some(bin);
    share_in([own, bin.parent()], app, marker)
}

fn share_in(roots: [Option<&Path>; 2], app: &str, marker: &str) -> Option<PathBuf> {
    roots
        .into_iter()
        .flatten()
        .map(|r| r.join("share").join(app))
        .find(|d| d.join(marker).is_file())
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
        assert_eq!(share_in([Some(&root), None], "app", "osd.lua"), None);
        std::fs::write(share.join("osd.lua"), "").unwrap();
        assert_eq!(share_in([None, Some(&root)], "app", "osd.lua"), Some(share));
        std::fs::remove_dir_all(root).unwrap();
    }
}
