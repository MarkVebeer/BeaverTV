//! Controls mpv for the TV client.
//!
//! One mpv process starts with the app and stays idle between videos, so
//! opening a video does not pay for a process start. [`Player`] owns that
//! process, [`Client`] is the JSON IPC connection to it: a named pipe on
//! Windows, a Unix socket elsewhere.

mod client;
pub mod json;
mod player;
mod process;
pub mod transport;

pub use client::{Client, Value};
pub use player::{
    Config, DOLBY_DTS, EndReason, Event, Media, PlayOptions, Player, State, Subtitle,
};
