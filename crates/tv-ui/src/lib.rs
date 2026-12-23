//! The shared look of every screen, taken from CatOS TV, CatTube and Catfyn
//! (MIT, see `LICENSE-CatOSTV.txt`).
//!
//! Screens draw on a [`canvas::Canvas`] of 1280 x 720 design units with the
//! parts in [`widgets`]. They never read input: `tv-input` actions change
//! their state, and drawing only shows it.

pub mod canvas;
pub mod icons;
pub mod images;
pub mod jobs;
mod logos;
pub mod motion;
pub mod theme;
pub mod widgets;
