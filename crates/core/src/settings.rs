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
    pub hardware: bool,
    pub arabic_subtitles: bool,
    pub hold_speed: bool,
    pub next_card: bool,
    pub sync_progress: bool,
    pub skip_seconds: u32,
    pub subtitle_size: i32,
    pub subtitle_bold: bool,
    pub subtitle_color: u32,
    pub subtitle_background: bool,
    pub subtitle_offset: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { wave_motion: true, icon_motion: true, hero_rotation: true, mood_compass: true, rating_badge: true, remember_profile: true, continue_row: true,
            hardware: true, arabic_subtitles: true, hold_speed: true, next_card: true, sync_progress: false, skip_seconds: 10,
            subtitle_size: 18, subtitle_bold: false, subtitle_color: 0xffff_ffff, subtitle_background: false, subtitle_offset: 20 }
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
