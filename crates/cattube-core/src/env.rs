//! Where CatTube keeps its files, and small environment helpers.

use std::path::PathBuf;

/// `~/.config/cattube` (Windows: `%APPDATA%\cattube`): accounts and settings.
pub fn config_dir() -> PathBuf {
    tv_platform::dirs::config_dir("cattube")
}

/// `~/.cache/cattube` (Windows: `%LOCALAPPDATA%\cattube\cache`): pictures from the server.
pub fn cache_dir() -> PathBuf {
    tv_platform::dirs::cache_dir("cattube")
}

/// Short-lived files (request headers, the player's config).
pub fn runtime_dir() -> PathBuf {
    tv_platform::dirs::runtime_dir()
}

/// The player's on-screen controls and key bindings (`cattube-osd.lua`,
/// `cattube-input.conf`): `$CATTUBE_DATA`, then `../share/cattube` next to the
/// binary (packages, AppImage), then `assets/` (running from the source).
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("CATTUBE_DATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(d);
    }
    if let Some(d) = tv_platform::dirs::installed_share("cattube", "cattube-osd.lua") {
        return d;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets")
}

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
