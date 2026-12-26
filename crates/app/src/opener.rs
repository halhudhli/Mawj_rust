//! What the app opens with: a scene of the sea, a drop, a light, a ship, a wave or a hall, and out of it
//! comes the page itself. The scenes are filmed beforehand; how each gives way to the page is drawn here,
//! over the page as it is in that moment.

use crate::{later, on_screen, tablet, with_app, App, Opening, HOME};
use mawj_player::veil::{Moment, Veil};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::time::Instant;

struct Scene {
    name: &'static str,
    said: &'static str,
    /// Its film's length, when the page is first seen in it, and when it is over; in seconds.
    film: f32,
    page: f32,
    end: f32,
    /// Whether the room takes the colours of the page.
    shrink: bool,
    words: &'static str,
}

const SCENES: [Scene; 6] = [
    Scene { name: "drop", said: "القطرة", film: 4.1, page: 2.5, end: 4.1, shrink: false, words: include_str!("openers/drop.glsl") },
    Scene { name: "water", said: "انحسار الماء", film: 3.5, page: 2.1, end: 4.7, shrink: false, words: include_str!("openers/water.glsl") },
    Scene { name: "light", said: "المنارة", film: 3.7, page: 3.0, end: 4.4, shrink: false, words: include_str!("openers/light.glsl") },
    Scene { name: "stars", said: "خريطة النجوم", film: 4.8, page: 2.45, end: 4.8, shrink: false, words: include_str!("openers/stars.glsl") },
    Scene { name: "wave", said: "جوف الموجة", film: 3.5, page: 2.3, end: 4.4, shrink: false, words: include_str!("openers/wave.glsl") },
    Scene { name: "hall", said: "قاعة العرض", film: 4.4, page: 0.95, end: 4.5, shrink: true, words: include_str!("openers/hall.glsl") },
];
const COMMON: &str = include_str!("openers/common.glsl");
/// Told in the settings: none, another each time, then the scenes.
pub const CHOICES: usize = SCENES.len() + 2;
/// A film that has not begun by then is not waited for.
const PATIENCE: f32 = 2.2;
const LEAVES: f32 = 0.28;
const POSTER: (i32, i32) = (240, 360);

pub fn said(choice: u32) -> &'static str {
    match choice {
        0 => "بدون",
        1 => "تتغير كل مرة",
        n => SCENES.get(n as usize - 2).map_or("القطرة", |s| s.said),
    }
}

struct Opener {
    scene: &'static Scene,
    veil: Option<Veil>,
    film: tablet::Film,
    asked: Instant,
    /// The film's own time when its last picture came, and when that was.
    first: Option<i64>,
    last: (i64, f32, Instant),
    /// When it was told to leave.
    leaving: Option<Instant>,
    posters: Option<(Vec<u8>, i32)>,
    frames: u32,
    slowest: f32,
    drawn: Instant,
    began: Instant,
}

thread_local! {
    static NOW: RefCell<Option<Opener>> = const { RefCell::new(None) };
}

impl Opener {
    /// Where the scene is, by its film while that runs and by the clock after it.
    fn time(&mut self, stamp: i64, now: Instant) -> Option<f32> {
        if stamp != 0 && self.first.is_none() {
            self.first = Some(stamp);
            self.began = now;
            log::info!("opener {}: first picture after {} ms", self.scene.name, now.duration_since(self.asked).as_millis());
            self.last = (stamp, 0.0, now);
            return Some(0.0);
        }
        let first = self.first?;
        if stamp != self.last.0 {
            let by_film = (stamp - first) as f32 / 1e9;
            let by_clock = self.last.1 + now.duration_since(self.last.2).as_secs_f32();
            // A film that tells another time than the clock is not believed.
            let t = if (by_film - by_clock).abs() < 0.35 { by_film.max(self.last.1) } else { by_clock };
            self.last = (stamp, t, now);
        }
        let since = now.duration_since(self.last.2).as_secs_f32();
        let ended = self.last.1 > self.scene.film - 0.1 || since > 0.15;
        Some(self.last.1 + if ended { since } else { since.min(1.0 / 60.0) })
    }
}

/// Told after each drawing of the page, before it is seen. True while the scene goes on.
pub fn drawn(size: slint::PhysicalSize) -> bool {
    NOW.with_borrow_mut(|slot| {
        let Some(o) = slot.as_mut() else { return false };
        if size.width == 0 || size.height == 0 {
            return true;
        }
        let now = Instant::now();
        if o.veil.is_none() {
            // The film is waited for from here on: what came before was the app itself waking.
            log::info!("opener {}: first drawing after {} ms", o.scene.name, o.asked.elapsed().as_millis());
            o.asked = now;
            match Veil::new(&format!("{COMMON}{}", o.scene.words), tablet::Film::OUTSIDE, o.scene.shrink) {
                Ok(v) => {
                    log::info!("opener {}: ready in {} ms", o.scene.name, now.elapsed().as_millis());
                    o.veil = Some(v);
                }
                Err(e) => {
                    log::error!("opener {}: {e}", o.scene.name);
                    finish(slot);
                    return false;
                }
            }
        }
        let Some(mut veil) = o.veil.take() else { return false };
        if let Some((rgba, n)) = o.posters.take() {
            veil.picture(false, POSTER.0 * 5, POSTER.1, &rgba, n);
        }
        if !tablet::Film::OUTSIDE {
            if let Some((w, h, rgba)) = o.film.still(o.first.map_or(0.0, |_| o.last.1 + now.duration_since(o.last.2).as_secs_f32())) {
                veil.picture(true, w, h, &rgba, 0);
            }
        }
        let (mut over, picture) = (false, veil.film());
        veil.draw(size.width, size.height, || {
            let (stamp, matrix) = o.film.look(picture);
            let t = o.time(stamp, now);
            if t.is_none() && now.duration_since(o.asked).as_secs_f32() > PATIENCE && o.leaving.is_none() {
                log::warn!("opener {}: its film did not begin", o.scene.name);
                o.leaving = Some(now);
            }
            let (time, light) = t.map_or((0.0, 0.0), |t| (t, (t / 0.3).min(1.0)));
            let gone = o.leaving.map_or(0.0, |l| now.duration_since(l).as_secs_f32() / LEAVES);
            let page = ((time - o.scene.end + 0.32) / 0.3).max(gone).clamp(0.0, 1.0);
            over = page >= 1.0;
            (Moment { time, light, page: page * page * (3.0 - 2.0 * page), matrix }, time >= o.scene.page || gone > 0.0)
        });
        o.veil = Some(veil);
        if o.first.is_some() {
            o.frames += 1;
            if o.frames > 3 {
                o.slowest = o.slowest.max(now.duration_since(o.drawn).as_secs_f32());
            }
        }
        o.drawn = now;
        if over {
            finish(slot);
        }
        !over
    })
}

fn finish(slot: &mut Option<Opener>) {
    if let Some(o) = slot.take() {
        let long = o.began.elapsed().as_secs_f32();
        if o.frames > 30 && long > 1.0 {
            let rate = o.frames as f32 / long;
            later(move |app| app.touches.opener_rate = rate.round() as u32);
        }
        log::info!("opener {}: {} pictures in {:.1} s, the slowest {:.0} ms", o.scene.name, o.frames, o.asked.elapsed().as_secs_f32(), o.slowest * 1000.0);
        o.film.end();
        if let Some(v) = o.veil {
            v.end();
        }
    }
    later(|app| {
        if let Some(ui) = app.ui.upgrade() {
            ui.global::<Opening>().set_on(false);
        }
        app.opener_over();
    });
}

/// The drawing context is about to go.
pub fn torn() {
    NOW.with_borrow_mut(|slot| {
        if let Some(o) = slot.take() {
            o.film.end();
        }
    });
}

pub fn wire(ui: &crate::MainWindow) {
    ui.global::<Opening>().on_skip(|| {
        NOW.with_borrow_mut(|o| {
            if let Some(o) = o.as_mut().filter(|o| o.leaving.is_none()) {
                o.film.hush();
                o.leaving = Some(Instant::now());
            }
        });
    });
}

impl App {
    /// `again`: asked for from the settings.
    pub fn opener_begin(&mut self, again: bool) {
        let choice = self.settings.opener as usize;
        if choice == 0 || NOW.with_borrow(|o| o.is_some()) {
            return;
        }
        let at = match choice {
            1 => {
                // Each in its turn.
                let path = self.dir.join("opener");
                let last = std::fs::read_to_string(&path).ok().and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(SCENES.len() - 1);
                let next = (last + 1) % SCENES.len();
                let _ = std::fs::write(path, next.to_string());
                next
            }
            n => (n - 2).min(SCENES.len() - 1),
        };
        let scene = &SCENES[at];
        let Some(ui) = self.ui.upgrade() else { return };
        let loud = if self.settings.sounds { self.settings.loud as f32 / 100.0 } else { 0.0 };
        let film = tablet::Film::begin(&self.rt, scene.name, loud);
        let now = Instant::now();
        NOW.set(Some(Opener { scene, veil: None, film, asked: now, first: None, last: (0, 0.0, now), leaving: None, posters: None, frames: 0, slowest: 0.0, drawn: now, began: now }));
        ui.global::<Opening>().set_on(true);
        ui.window().request_redraw();
        if scene.name == "light" {
            self.opener_posters();
        }
        log::info!("opener {}{}", scene.name, if again { " again" } else { "" });
    }

    /// What was watched lately, and after it what the home page begins with.
    fn opener_posters(&mut self) {
        self.mine_load();
        let mut urls: Vec<String> = Vec::new();
        for t in self.mine.watched_works().iter().chain(self.pages[HOME].sections.iter().flat_map(|s| s.items.iter())) {
            if let Some(p) = t.poster.clone().filter(|p| !urls.contains(p)) {
                urls.push(p);
            }
            if urls.len() == 5 {
                break;
            }
        }
        let (w, h) = (POSTER.0 as usize, POSTER.1 as usize);
        let sheet = std::sync::Arc::new(std::sync::Mutex::new((vec![0u8; w * 5 * h * 4], 0usize, Vec::<bool>::new())));
        let all = urls.len();
        for url in urls {
            let sheet = sheet.clone();
            let done = Box::new(move |p: Option<mawj_core::picture::Pixels>| {
                let mut s = sheet.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(p) = p.filter(|p| p.width as usize == w && p.height as usize == h) {
                    // One after another in the order they come, so that no place is left empty.
                    let place = s.1;
                    s.1 += 1;
                    for y in 0..h {
                        let to = (y * w * 5 + place * w) * 4;
                        s.0[to..to + w * 4].copy_from_slice(&p.rgba[y * w * 4..(y + 1) * w * 4]);
                    }
                }
                s.2.push(true);
                if s.2.len() == all && s.1 > 0 {
                    let (rgba, n) = (std::mem::take(&mut s.0), s.1 as i32);
                    on_screen(move |_| {
                        NOW.with_borrow_mut(|o| {
                            if let Some(o) = o.as_mut() {
                                o.posters = Some((rgba, n));
                            }
                        })
                    });
                }
            });
            self.pictures.ask(crate::pictures::Job { urls: vec![url], width: w as u32, height: h as u32, radius: 0.0, whole: false, done });
        }
    }

    fn opener_over(&mut self) {
        if std::mem::take(&mut self.touches.fresh_waits) {
            slint::Timer::single_shot(std::time::Duration::from_millis(700), || with_app(|app| app.fresh_show()));
        }
    }

    pub fn opener_goes(&self) -> bool {
        self.ui.upgrade().is_some_and(|ui| ui.global::<Opening>().get_on())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!((said(0), said(1), said(2), said(7), said(99)), ("بدون", "تتغير كل مرة", "القطرة", "قاعة العرض", "القطرة"));
        assert_eq!(CHOICES, 8);
        assert!(SCENES.iter().all(|s| s.page < s.film && s.film <= s.end + 0.01));
    }
}
