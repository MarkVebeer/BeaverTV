//! What the app and the engines need from Windows: folders, private files,
//! random bytes, finding and starting programs, the Home and media buttons of
//! remotes.

#[cfg(not(windows))]
compile_error!("tv-kliens is for Windows only. Build with --target x86_64-pc-windows-gnu.");

pub mod dirs;
pub mod fs;
pub mod process;
pub mod remote_keys;
pub mod system;
pub mod video_window;
