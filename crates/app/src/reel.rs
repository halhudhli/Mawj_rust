//! «بكرة الفيلم»: while the time line is dragged, five pictures of the film stand above the finger —
//! the moment under it, and what is a little before and after.

use crate::{later, on_screen, App, ReelPicture};
use mawj_player::glance::{Glance, HEIGHT, WIDTH};
use slint::{Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use std::collections::BTreeMap;
use std::time::Duration;

const MOST: usize = 100;
/// The second connection is given back this long after the finger is lifted.
const IDLE: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Reel {
    glance: Option<Glance>,
    kept: BTreeMap<i64, Image>,
    /// Where the finger is, in thousandths of a second.
    at: Option<i64>,
    asked: Option<i64>,
    failed: u32,
    /// Counts drags, so an old timer does not close what a new one is using.
    turn: u64,
}

pub fn wire(ui: &crate::MainWindow) {
    ui.on_film_scrub(|to| later(move |app| app.reel_to(to as f64)));
    ui.on_film_scrub_end(|| later(|app| app.reel_rest()));
    ui.on_film_chapter_at(|at| {
        let mut name = Default::default();
        crate::with_app(|app| name = app.chapter_at(at as f64).into());
        name
    });
}

/// How far apart the pictures stand, and how finely moments are told apart.
fn steps(duration: f64) -> (i64, i64) {
    let ms = (duration * 1000.0) as i64;
    ((ms / 60).clamp(5_000, 30_000), (ms / 1000).clamp(1_000, 5_000))
}

fn rounded(at: i64, fine: i64, duration: f64) -> i64 {
    (((at + fine / 2) / fine) * fine).clamp(0, ((duration - 1.0).max(0.0) * 1000.0) as i64)
}

fn nearest(kept: &BTreeMap<i64, Image>, at: i64, within: i64) -> Option<&Image> {
    let before = kept.range(..=at).next_back();
    let after = kept.range(at..).next();
    [before, after].into_iter().flatten().filter(|(k, _)| (*k - at).abs() <= within).min_by_key(|(k, _)| (*k - at).abs()).map(|(_, i)| i)
}

impl App {
    /// Another film: nothing of the last one stays.
    pub fn reel_renew(&mut self) {
        self.cinema.reel = Reel { turn: self.cinema.reel.turn + 1, ..Default::default() };
        if let Some(ui) = self.ui.upgrade() {
            ui.set_film_reel_on(false);
        }
    }

    fn chapter_at(&self, at: f64) -> String {
        self.cinema.news.chapters.iter().rfind(|c| c.time <= at + 0.5).map(|c| c.title.trim().to_string()).unwrap_or_default()
    }

    fn reel_to(&mut self, to: f64) {
        let duration = self.cinema.news.duration;
        if duration < 60.0 || self.live_on() || self.cinema.reel.failed >= 3 {
            return;
        }
        let Some(s) = self.cinema.playing.clone() else { return };
        // Every look would call for pieces from all over a torrent.
        let Some(url) = s.url.filter(|_| s.torrent.is_none()) else { return };
        let (number, r) = (self.cinema.number, &mut self.cinema.reel);
        if r.glance.is_none() {
            r.asked = None;
            let told = Box::new(move |time: f64, dots: Option<Vec<u8>>| {
                on_screen(move |app| {
                    if app.cinema.number == number {
                        app.reel_came((time * 1000.0).round() as i64, dots);
                    }
                })
            });
            match Glance::open(url, s.headers, Some(self.dir.join("certificates.pem")), told) {
                Ok(g) => r.glance = Some(g),
                Err(_) => {
                    r.failed = 3;
                    return;
                }
            }
        }
        r.turn += 1;
        r.at = Some((to * 1000.0) as i64);
        self.reel_ask(true);
        self.show_reel();
    }

    /// The moment under the finger first, then its neighbours one by one.
    fn reel_ask(&mut self, moved: bool) {
        let duration = self.cinema.news.duration;
        let r = &mut self.cinema.reel;
        let (Some(at), Some(g)) = (r.at, &r.glance) else { return };
        let (step, fine) = steps(duration);
        let here = rounded(at, fine, duration);
        let want = |o: i64| rounded(here + o * step, fine, duration);
        if r.asked.is_some() && !(moved && !r.kept.contains_key(&here) && r.asked != Some(here)) {
            return;
        }
        let missing = |k: &i64| if *k == here { !r.kept.contains_key(k) } else { nearest(&r.kept, *k, step / 2).is_none() };
        if let Some(k) = [0, 1, -1, 2, -2].map(want).iter().find(|k| missing(k)) {
            r.asked = Some(*k);
            g.at(*k as f64 / 1000.0);
        }
    }

    fn reel_came(&mut self, at: i64, dots: Option<Vec<u8>>) {
        let r = &mut self.cinema.reel;
        if r.asked == Some(at) {
            r.asked = None;
        }
        match dots {
            Some(d) => {
                r.failed = 0;
                r.kept.insert(at, Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&d, WIDTH as u32, HEIGHT as u32)));
                // The farthest from the finger goes first.
                while r.kept.len() > MOST {
                    let here = r.at.unwrap_or(at);
                    let far = [r.kept.keys().next(), r.kept.keys().next_back()].into_iter().flatten().copied().max_by_key(|k| (k - here).abs());
                    far.and_then(|k| r.kept.remove(&k));
                }
            }
            None => {
                r.failed += 1;
                if r.failed >= 3 {
                    r.glance = None;
                }
            }
        }
        if r.failed < 3 {
            self.reel_ask(false);
        }
        self.show_reel();
    }

    fn show_reel(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let r = &self.cinema.reel;
        let Some(at) = r.at else { return };
        let (step, _) = steps(self.cinema.news.duration);
        // Until the exact picture is here, the closest one to it stands in its place.
        let five: Vec<ReelPicture> = (-2..=2)
            .map(|o| nearest(&r.kept, at + o * step, if o == 0 { step } else { step / 2 }))
            .map(|i| ReelPicture { ready: i.is_some(), picture: i.cloned().unwrap_or_default() })
            .collect();
        ui.set_film_reel(ModelRc::new(VecModel::from(five)));
        ui.set_film_reel_on(r.failed < 3);
    }

    fn reel_rest(&mut self) {
        let r = &mut self.cinema.reel;
        r.at = None;
        let turn = r.turn;
        slint::Timer::single_shot(IDLE, move || {
            crate::with_app(|app| {
                if app.cinema.reel.turn == turn {
                    app.cinema.reel.glance = None;
                    app.cinema.reel.asked = None;
                }
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments() {
        assert_eq!(steps(7200.0), (30_000, 5_000));
        assert_eq!(steps(90.0), (5_000, 1_000));
        assert_eq!(rounded(12_600, 5_000, 7200.0), 15_000);
        assert_eq!(rounded(99_999_000, 5_000, 7200.0), 7_199_000);
        let kept: BTreeMap<i64, Image> = [(1000, Image::default()), (9000, Image::default())].into();
        assert!(nearest(&kept, 3000, 2500).is_some());
        assert!(nearest(&kept, 5000, 2500).is_none());
    }
}
