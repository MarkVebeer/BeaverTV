//! What the app and the engines need from Windows: folders, private and encrypted files,
//! the log, random bytes, checksums, the registry, starting with Windows, sleep and shutdown,
//! finding and starting programs and their windows, the Home and media buttons of remotes,
//! hiding the mouse pointer, running only once, how often the screen draws, the volume, and
//! the way from the home network to the app.

#[cfg(not(windows))]
compile_error!("BeaverTV is for Windows only. Build with --target x86_64-pc-windows-gnu.");

pub mod autostart;
pub mod dirs;
pub mod display;
pub mod firewall;
pub mod fs;
pub mod home_hook;
pub mod log;
pub mod network;
pub mod pointer;
pub mod power;
pub mod process;
pub mod registry;
pub mod remote_keys;
pub mod secret;
pub mod single;
pub mod system;
pub mod video_window;
pub mod volume;
pub mod windows;
