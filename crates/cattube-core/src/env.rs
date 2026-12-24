//! Where the YouTube section keeps its files.

use std::path::PathBuf;

/// `%APPDATA%\cattube`: accounts and settings.
pub fn config_dir() -> PathBuf {
    tv_platform::dirs::config_dir("cattube")
}

/// `%LOCALAPPDATA%\cattube\cache`: pictures and YouTube's answers.
pub fn cache_dir() -> PathBuf {
    tv_platform::dirs::cache_dir("cattube")
}

/// Short-lived files.
pub fn runtime_dir() -> PathBuf {
    tv_platform::dirs::runtime_dir()
}
