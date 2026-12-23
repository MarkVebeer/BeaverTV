//! Where Catfyn keeps its files, and small environment helpers.

use std::path::PathBuf;

/// `%APPDATA%\catfyn`: accounts and settings.
pub fn config_dir() -> PathBuf {
    tv_platform::dirs::config_dir("catfyn")
}

/// `%LOCALAPPDATA%\catfyn\cache`: pictures from the server.
pub fn cache_dir() -> PathBuf {
    tv_platform::dirs::cache_dir("catfyn")
}

/// Short-lived files (request headers).
pub fn runtime_dir() -> PathBuf {
    tv_platform::dirs::runtime_dir()
}

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
