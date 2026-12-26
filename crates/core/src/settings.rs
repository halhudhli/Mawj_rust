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
    pub level_swipes: bool,
    pub seek_swipes: bool,
    pub skip_button: bool,
    pub skip_alone: bool,
    pub float_on_leave: bool,
    pub wifi_only: bool,
    pub keep_searches: bool,
    pub translate: bool,
    pub look: usize,
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
    pub gamma: i32,
    pub warmth: i32,
    pub smooth_colors: bool,
    pub sharp: bool,
    /// The screen shows as many pictures in a second as the film has.
    pub match_rate: bool,
    pub smooth_motion: bool,
    pub clear_speech: bool,
    pub night_sound: bool,
    pub even_sound: bool,
    pub wide_sound: bool,
    /// Only after the owner has agreed to what it means.
    pub torrents: bool,
    pub share_torrents: bool,
    /// Its place among the worlds of the app.
    pub theme: u32,
    pub theme_by_day: bool,
    /// What the home page has of its own.
    pub next_row: bool,
    pub isles: bool,
    pub top_ten: bool,
    pub because: bool,
    /// Its place among the sizes of a poster.
    pub posters: u32,
    /// Short sounds of the sea while moving about, a calm sea behind the home page, and how loud, of 100.
    pub sounds: bool,
    pub calm_sea: bool,
    pub loud: u32,
    /// Minutes without a touch before the scenes begin; 0 is never.
    pub saver: u32,
    /// One suggestion an evening, and what was watched on this day in years past.
    pub evening: bool,
    pub memories: bool,
    pub evening_hour: u32,
    /// Works with several posters show them in turn.
    pub poster_turn: bool,
    /// What the app opens with: 0 nothing, 1 another each time, then the scenes.
    pub opener: u32,
    /// «أوضاع بلمسة»: the one that is on, and what it changed, as bits.
    pub mode: u32,
    pub before: u32,
}

/// How large a poster is beside its usual size.
pub const POSTERS: [(&str, f32); 4] = [("صغير", 0.84), ("متوسط", 1.0), ("كبير", 1.18), ("كبير جداً", 1.4)];

/// Ready-made colours: name, what it is for, then brightness, contrast, saturation, gamma, warmth.
pub const LOOKS: &[(&str, &str, [i32; 5])] = &[
    ("الأصلي", "بدون أي تعديل", [0, 0, 0, 0, 0]),
    ("طبيعي", "أوضح قليلاً بألوان حقيقية", [3, 6, 8, 2, 0]),
    ("زاهٍ", "ألوان قوية وتباين عالٍ", [3, 12, 26, 0, 2]),
    ("سينما", "دافئ وعميق مثل صالة السينما", [-2, 12, -4, -2, 10]),
    ("ساطع", "للغرف المضيئة والنهار", [12, 6, 6, 10, 0]),
    ("إنقاذ HDR", "لأفلام HDR التي تظهر باهتة", [10, 16, 22, 12, 2]),
    ("ليلي", "أدفأ وأريح للعين ليلاً", [-6, -4, -6, 0, 18]),
    ("أنمي", "ألوان مشبعة وخطوط واضحة", [4, 10, 30, 2, 0]),
];

impl Default for Settings {
    fn default() -> Self {
        Settings { wave_motion: true, icon_motion: true, hero_rotation: true, mood_compass: true, rating_badge: true, remember_profile: true, continue_row: true,
            hardware: true, arabic_subtitles: true, hold_speed: true, next_card: true, sync_progress: false, skip_seconds: 10,
            subtitle_size: 18, subtitle_bold: false, subtitle_color: 0xffff_ffff, subtitle_background: false, subtitle_offset: 20,
            level_swipes: true, seek_swipes: true, skip_button: true, skip_alone: false, float_on_leave: false, wifi_only: false, keep_searches: true, translate: true,
            look: 0, brightness: 0, contrast: 0, saturation: 0, gamma: 0, warmth: 0, smooth_colors: false, sharp: false, match_rate: false, smooth_motion: false,
            clear_speech: false, night_sound: false, even_sound: false, wide_sound: false, torrents: false, share_torrents: true, theme: 0, theme_by_day: false,
            next_row: true, isles: true, top_ten: true, because: true,
            posters: 1, sounds: true, calm_sea: false, loud: 70, saver: 5, evening: true, memories: true, evening_hour: 20, poster_turn: true, opener: 2, mode: 0, before: 0 }
    }
}

impl Settings {
    /// The ready-made look with the owner's own changes on top.
    pub fn colors(&self) -> [i32; 5] {
        let base = LOOKS.get(self.look).map_or([0; 5], |l| l.2);
        let own = [self.brightness, self.contrast, self.saturation, self.gamma, self.warmth];
        std::array::from_fn(|i| (base[i] + own[i]).clamp(-50, 50))
    }

    /// What the modes change, in one order.
    fn dials(&mut self) -> [&mut bool; 7] {
        [&mut self.smooth_colors, &mut self.sharp, &mut self.smooth_motion, &mut self.wide_sound, &mut self.even_sound, &mut self.night_sound, &mut self.clear_speech]
    }

    /// Turns one of the modes on; the same again, or 0, puts back what was there before the first of them.
    pub fn enter_mode(&mut self, mode: u32) {
        let bits = |d: [&mut bool; 7]| d.iter().enumerate().map(|(i, b)| u32::from(**b) << i).sum::<u32>();
        if self.mode == 0 {
            self.before = bits(self.dials());
        }
        let off = mode == 0 || mode == self.mode;
        let before = self.before;
        for (i, d) in self.dials().into_iter().enumerate() {
            *d = before >> i & 1 == 1;
        }
        self.mode = if off { 0 } else { mode };
        match self.mode {
            1 => (self.smooth_colors, self.sharp, self.smooth_motion, self.even_sound) = (true, true, false, false),
            2 => (self.wide_sound, self.even_sound) = (true, false),
            3 => (self.smooth_colors, self.sharp, self.smooth_motion) = (false, false, false),
            4 => (self.even_sound, self.night_sound, self.clear_speech, self.wide_sound) = (true, true, true, false),
            _ => {}
        }
    }

    pub fn load(dir: &Path) -> Settings {
        std::fs::read(dir.join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        crate::cache::write_whole(&dir.join("settings.json"), &serde_json::to_vec(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mode_leaves_things_as_they_were() {
        let mut s = Settings { clear_speech: true, sharp: true, ..Default::default() };
        let was = s;
        s.enter_mode(4);
        assert!(s.night_sound && s.even_sound && s.sharp);
        s.enter_mode(3);
        assert!(!s.night_sound && !s.sharp && s.clear_speech);
        s.enter_mode(3);
        assert_eq!(Settings { before: 0, ..s }, was);
    }
}
