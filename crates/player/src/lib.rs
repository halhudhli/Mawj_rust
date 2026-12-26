//! The player's engine: libmpv for decoding, sound and subtitles, and a drawing thread of its own
//! that hands finished pictures to the interface.
//!
//! Three rules keep it from freezing or closing the app:
//! 1. one thread talks to mpv, and everyone else sends it messages;
//! 2. the drawing context is freed before mpv is closed, and nothing is called after that;
//! 3. every load has a number, and news about an older load is dropped.

pub mod engine;
pub mod gl;
pub mod veil;
pub mod glance;
pub mod listen;
mod mpv;
pub mod peek;
mod render;

pub use engine::{Aspect, Chapter, Command, Picture, Options, Player, Snapshot, Style, Track, TrackKind};
pub use glance::Glance;
pub use render::{Frame, OnFrame};
pub use engine::OnNews;
