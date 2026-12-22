//! What the two engines need from Windows: folders, private files, random
//! bytes, finding and starting programs.

#[cfg(not(windows))]
compile_error!("tv-kliens is for Windows only. Build with --target x86_64-pc-windows-gnu.");

pub mod dirs;
pub mod fs;
pub mod process;
pub mod system;
