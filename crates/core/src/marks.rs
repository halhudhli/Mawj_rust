//! «العلامات»: moments and lines the owner wants to find again.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mark {
    pub content_id: String,
    pub video_id: String,
    pub title: String,
    pub at: f64,
    /// The line that was on screen, when it is the line that was kept.
    pub line: String,
    /// The work itself, for where all the lines stand together.
    pub work: String,
    pub series: bool,
}

pub fn load(dir: &Path) -> Vec<Mark> {
    std::fs::read(dir.join("marks.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(dir: &Path, all: &[Mark]) -> std::io::Result<()> {
    crate::cache::write_whole(&dir.join("marks.json"), &serde_json::to_vec(all)?)
}
