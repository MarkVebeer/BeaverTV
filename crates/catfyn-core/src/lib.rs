//! The Jellyfin section's logic, without a window: the Jellyfin API and the
//! screens' state. Everything here is unit-tested without a display or a
//! server.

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
