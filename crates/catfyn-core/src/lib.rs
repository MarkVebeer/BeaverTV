//! Catfyn's logic, independent of the window: the Jellyfin API, the
//! screens' state, the player (mpv) and the on-screen keyboard. Everything
//! here is unit-tested without a display or a server.

pub mod env;
pub mod fin;
pub mod jellyfin;
pub mod net;
pub mod plex;
pub mod quality;
pub mod upnext;

pub use tv_core::error::{Error, Result};
pub use tv_core::{error, mpv, scan, util};
pub use tv_input::{self as input, osk};
