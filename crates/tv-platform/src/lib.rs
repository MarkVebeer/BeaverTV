//! What the app and the engines need from Windows: folders, private and encrypted files,
//! the log, random bytes, the registry, finding and starting programs and their windows,
//! the Home and media buttons of remotes, hiding the mouse pointer.

#[cfg(not(windows))]
compile_error!("tv-kliens is for Windows only. Build with --target x86_64-pc-windows-gnu.");

pub mod dirs;
pub mod fs;
pub mod home_hook;
pub mod log;
pub mod pointer;
pub mod process;
pub mod registry;
pub mod remote_keys;
pub mod secret;
pub mod system;
pub mod video_window;
pub mod windows;
