//! What differs between Windows and Linux for the two engines: folders,
//! private files, random bytes, finding and starting programs, the player's
//! control channel. The Linux side keeps what CatTube and Catfyn did.

pub mod dirs;
pub mod fs;
pub mod ipc;
pub mod process;
pub mod system;
