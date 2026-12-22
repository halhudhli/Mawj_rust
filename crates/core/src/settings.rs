//! What the owner can switch on and off.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub wave_motion: bool,
    pub icon_motion: bool,
    pub hero_rotation: bool,
    pub mood_compass: bool,
    pub rating_badge: bool,
    pub remember_profile: bool,
    pub continue_row: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { wave_motion: true, icon_motion: true, hero_rotation: true, mood_compass: true, rating_badge: true, remember_profile: true, continue_row: true }
    }
}

impl Settings {
    pub fn load(dir: &Path) -> Settings {
        std::fs::read(dir.join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        crate::cache::write_whole(&dir.join("settings.json"), &serde_json::to_vec(self)?)
    }
}
