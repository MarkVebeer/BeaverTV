//! The YouTube section's logic, without a window: YouTube's TV interface, the
//! screens' state, the player (mpv) and the on-screen keyboard. Everything
//! here is unit-tested without a display or a network.

pub mod account;
pub mod community;
pub mod env;
pub mod lounge;
pub mod player;
pub mod process;
pub mod settings;
pub mod subs;
pub mod sync;
pub mod tube;
pub mod watched;
pub mod youtube;

pub use tv_core::error::{Error, Result};
pub use tv_core::{error, mpv, scan, util};
pub use tv_input::{self as input, osk};
