//! Where CatTube keeps its files, and small environment helpers.

use std::path::PathBuf;

/// `%APPDATA%\cattube`: accounts and settings.
pub fn config_dir() -> PathBuf {
    tv_platform::dirs::config_dir("cattube")
}

/// `%LOCALAPPDATA%\cattube\cache`: pictures from the server.
pub fn cache_dir() -> PathBuf {
    tv_platform::dirs::cache_dir("cattube")
}

/// Short-lived files (request headers).
pub fn runtime_dir() -> PathBuf {
    tv_platform::dirs::runtime_dir()
}

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
