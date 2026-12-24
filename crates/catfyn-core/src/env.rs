//! Where the Jellyfin section keeps its files.

use std::path::PathBuf;
use std::sync::OnceLock;

static VERSION: OnceLock<&str> = OnceLock::new();

/// `%APPDATA%\catfyn`: accounts and settings.
pub fn config_dir() -> PathBuf {
    tv_platform::dirs::config_dir("catfyn")
}

/// `%LOCALAPPDATA%\catfyn\cache`: pictures from the server.
pub fn cache_dir() -> PathBuf {
    tv_platform::dirs::cache_dir("catfyn")
}

/// The app's version, for the list of devices on the server. Set it before
/// the first request.
pub fn set_version(version: &'static str) {
    let _ = VERSION.set(version);
}

pub fn version() -> &'static str {
    VERSION.get().copied().unwrap_or(env!("CARGO_PKG_VERSION"))
}
