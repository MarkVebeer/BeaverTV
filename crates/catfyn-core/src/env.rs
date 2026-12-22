//! Where Catfyn keeps its files, and small environment helpers.

use std::path::PathBuf;

/// `~/.config/catfyn` (Windows: `%APPDATA%\catfyn`): accounts and settings.
pub fn config_dir() -> PathBuf {
    tv_platform::dirs::config_dir("catfyn")
}

/// `~/.cache/catfyn` (Windows: `%LOCALAPPDATA%\catfyn\cache`): pictures from the server.
pub fn cache_dir() -> PathBuf {
    tv_platform::dirs::cache_dir("catfyn")
}

/// Short-lived files (request headers, the player's config).
pub fn runtime_dir() -> PathBuf {
    tv_platform::dirs::runtime_dir()
}

/// The player's on-screen controls and key bindings (`catfyn-osd.lua`,
/// `catfyn-input.conf`): `$CATFYN_DATA`, then `../share/catfyn` next to the
/// binary (packages, AppImage), then `assets/` (running from the source).
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("CATFYN_DATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(d);
    }
    if let Some(d) = tv_platform::dirs::installed_share("catfyn", "catfyn-osd.lua") {
        return d;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets")
}

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
