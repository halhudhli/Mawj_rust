//! A work with several posters shows them in turn. The one on screen is taken by a wave that rises over it,
//! and the next lies where the water has passed.

use crate::{on_screen, with_app, App, Turning};
use mawj_core::picture::Pixels;
use slint::{ComponentHandle, Image, Model, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Waves on screen at once, and how soon one may follow another.
const TOGETHER: usize = 3;
const APART: Duration = Duration::from_millis(450);
const LASTS: f32 = 1.5;
const GOLD: [f32; 3] = [241.0, 221.0, 166.0];
const DEEP: [f32; 3] = [13.0, 52.0, 66.0];

#[derive(Default)]
struct Work {
    posters: Vec<String>,
    /// The one that is on screen; none yet is what the add-on gave.
    at: Option<usize>,
    asked: bool,
}

struct Wave {
    page: usize,
    key: String,
    at: usize,
    id: String,
    old: Arc<Pixels>,
    new: Arc<Pixels>,
    began: Instant,
    seed: f32,
}

#[derive(Default)]
pub struct Turns {
    works: HashMap<String, Work>,
    waves: Vec<Wave>,
    /// Their pictures are on the way.
    coming: usize,
    last: Option<Instant>,
    clock: Timer,
    order: VecDeque<String>,
}

fn pixels_of(i: &Image) -> Option<Pixels> {
    let p = i.to_rgba8_premultiplied()?;
    Some(Pixels { width: p.width(), height: p.height(), rgba: p.as_bytes().to_vec() })
}

/// Whether two pictures are the same poster, perhaps from two places: looked at in coarse squares.
fn alike(a: &Pixels, b: &Pixels) -> bool {
    let coarse = |p: &Pixels| -> Vec<f32> {
        let (w, h) = (p.width as usize, p.height as usize);
        let mut out = Vec::with_capacity(12 * 18 * 3);
        for cy in 0..18 {
            for cx in 0..12 {
                let (mut sum, mut n) = ([0f32; 3], 0f32);
                for y in (h * cy / 18..h * (cy + 1) / 18).step_by(3) {
                    for x in (w * cx / 12..w * (cx + 1) / 12).step_by(3) {
                        let i = (y * w + x) * 4;
                        (0..3).for_each(|k| sum[k] += p.rgba[i + k] as f32);
                        n += 1.0;
                    }
                }
                out.extend(sum.map(|s| s / n.max(1.0)));
            }
        }
        out
    };
    let (a, b) = (coarse(a), coarse(b));
    let apart = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len().max(1) as f32;
    apart < 7.0
}

/// One moment of the wave, `p` from 0 to 1, written over `out`. Both posters are of one size.
fn wave(old: &Pixels, new: &Pixels, p: f32, time: f32, seed: f32, out: &mut [u8]) {
    let (w, h) = (old.width as usize, old.height as usize);
    let (wf, hf) = (w as f32, h as f32);
    let e = p * p * (3.0 - 2.0 * p);
    let e = e * 0.7 + p * 0.3;
    let swell = (std::f32::consts::PI * p).sin().max(0.0);
    let band = hf * 0.34;
    let base = hf * 1.10 - e * (hf * 1.24 + band);
    let turn = std::f32::consts::TAU / wf;
    let crest: Vec<f32> = (0..w)
        .map(|x| {
            let x = x as f32;
            base + hf * (0.040 * (x * turn * 0.95 + seed + time * 2.6).sin() + 0.018 * (x * turn * 2.3 - time * 4.1 + seed * 2.0).sin() + 0.007 * (x * turn * 5.1 + time * 6.0).sin()) * (0.45 + 0.55 * swell)
        })
        .collect();
    let (top, low) = crest.iter().fold((f32::MAX, f32::MIN), |(a, b), c| (a.min(*c), b.max(*c)));
    let line = (wf / 170.0).clamp(1.0, 3.2);
    let pull = hf * 0.05;
    let copy = |from: &Pixels, y0: usize, y1: usize, out: &mut [u8]| out[y0 * w * 4..y1 * w * 4].copy_from_slice(&from.rgba[y0 * w * 4..y1 * w * 4]);
    let first = (top - pull - 3.0).clamp(0.0, hf) as usize;
    let last = (low + band + 2.0).clamp(0.0, hf) as usize;
    copy(old, 0, first, out);
    copy(new, last.max(first), h, out);
    let take = |from: &Pixels, x: f32, y: f32| -> [f32; 4] {
        let (x, y) = (x.clamp(0.0, wf - 1.001), y.clamp(0.0, hf - 1.001));
        let (x0, y0) = (x as usize, y as usize);
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let i = (y0 * w + x0) * 4;
        let (r, d) = (if x0 + 1 < w { 4 } else { 0 }, if y0 + 1 < h { w * 4 } else { 0 });
        let q = &from.rgba;
        std::array::from_fn(|k| {
            let (a, b, c, e) = (q[i + k] as f32, q[i + r + k] as f32, q[i + d + k] as f32, q[i + d + r + k] as f32);
            (a + (b - a) * fx) * (1.0 - fy) + (c + (e - c) * fx) * fy
        })
    };
    for y in first..last.max(first) {
        let yf = y as f32;
        let slow = (yf * 0.11 + time * 7.0 + seed).sin() * 0.6 + (yf * 0.043 - time * 5.0).sin() * 0.8;
        for x in 0..w {
            let i = (y * w + x) * 4;
            let depth = yf - crest[x];
            let mask = new.rgba[i + 3].min(old.rgba[i + 3]) as f32;
            let xf = x as f32;
            let mut c: [f32; 3];
            if depth < 0.0 {
                // What is about to be taken is drawn toward the water.
                if depth < -pull {
                    out[i..i + 4].copy_from_slice(&old.rgba[i..i + 4]);
                    continue;
                }
                let k = 1.0 + depth / pull;
                let s = take(old, xf, yf - k * k * pull * 0.55);
                let s = if s[3] < 250.0 { take(old, xf, yf) } else { s };
                let shade = 1.0 - 0.30 * k * k;
                c = [s[0] * shade, s[1] * shade, s[2] * shade];
            } else if depth < band {
                let k = 1.0 - depth / band;
                let (k2, k3) = (k * k, k * k * k);
                let bend = wf * 0.035 * k2;
                let ripple = (xf * turn * 3.1 + depth * 0.09 - time * 6.0 + seed).sin();
                let (sx, sy) = (xf + bend * (slow + 0.5 * ripple), yf + bend * 0.7 * ripple - k3 * hf * 0.03);
                let s = take(new, sx, sy);
                let s = if s[3] < 250.0 { take(new, xf, yf) } else { s };
                let light = (ripple * 0.5 + 0.5).powi(3) * k2 * 34.0;
                let water = 0.62 * k2;
                c = std::array::from_fn(|n| s[n] * (1.0 - water) + DEEP[n] * water + light * [0.55, 0.95, 1.0][n]);
                // Foam under the edge.
                let foam = (1.0 - depth / (line * 6.0)).max(0.0);
                if foam > 0.0 {
                    let f = foam * foam * 0.42;
                    c = std::array::from_fn(|n| c[n] + ([225.0, 238.0, 240.0][n] - c[n]) * f);
                }
                // A second, fainter thread follows the first.
                let far = ((depth - hf * 0.085 - line * 2.0 * ripple) / line).abs();
                if far < 1.0 {
                    let f = (1.0 - far) * 0.38;
                    c = std::array::from_fn(|n| c[n] + (GOLD[n] - c[n]) * f);
                }
            } else {
                out[i..i + 4].copy_from_slice(&new.rgba[i..i + 4]);
                continue;
            }
            let near = depth.abs() / line;
            if near < 1.6 {
                let f = (1.6 - near).min(1.0) * 0.95;
                c = std::array::from_fn(|n| c[n] + (GOLD[n] - c[n]) * f);
            } else if near < 9.0 {
                let f = (1.0 - near / 9.0).powi(2) * 0.20;
                c = std::array::from_fn(|n| c[n] + (GOLD[n] - c[n]) * f);
            }
            let a = mask / 255.0;
            // Pictures here carry their corners; only what was already dimmed by them is left as it was.
            for (n, v) in c.iter().enumerate() {
                out[i + n] = (v * if a < 0.99 { a } else { 1.0 }).clamp(0.0, mask) as u8;
            }
            out[i + 3] = mask as u8;
        }
    }
}

pub fn wire(ui: &crate::MainWindow) {
    ui.global::<Turning>().on_due(|key, at, x, y| later_quietly(move |app| app.turn_due(&key, at as usize, x, y)));
}

/// Not a finger's doing, so the idle hour is not disturbed.
fn later_quietly(f: impl FnOnce(&mut App) + 'static) {
    Timer::single_shot(Duration::ZERO, move || with_app(f));
}

impl App {
    /// The page a row of cards is on: the open one first.
    fn turn_page(&self, key: &str, at: usize) -> Option<usize> {
        let ui = self.ui.upgrade()?;
        let tab = ui.get_tab().max(0) as usize;
        std::iter::once(tab).chain(0..crate::PAGES).find(|p| self.title(*p, key, at).is_some() && self.rows_of(*p, key).iter().any(|r| r.key == key))
    }

    /// A card in sight has shown its poster long enough.
    fn turn_due(&mut self, key: &str, at: usize, x: f32, y: f32) {
        let Some(ui) = self.ui.upgrade() else { return };
        if !self.settings.poster_turn || ui.get_layer() > 1 || ui.get_mate_over() || ui.window().size().width == 0 || self.opener_goes() || self.touches_resting() {
            return;
        }
        let size = ui.window().size().to_logical(ui.window().scale_factor());
        let width = ui.get_card_width();
        if x < -width * 0.6 || x > size.width - width * 0.4 || y < -width || y > size.height - width * 0.5 {
            return;
        }
        let t = &self.turns;
        if t.waves.len() + t.coming >= TOGETHER || t.last.is_some_and(|l| l.elapsed() < APART) {
            return;
        }
        let Some(page) = self.turn_page(key, at) else { return };
        let Some(work) = self.title(page, key, at).cloned() else { return };
        let id = work.key();
        if self.turns.waves.iter().any(|w| w.id == id) {
            return;
        }
        let have = self.turns.works.entry(id.clone()).or_default();
        if !have.asked {
            have.asked = true;
            self.turns.order.push_back(id.clone());
            if self.turns.order.len() > 600 {
                if let Some(old) = self.turns.order.pop_front() {
                    self.turns.works.remove(&old);
                }
            }
            let Some(films) = crate::title::films(true) else { return };
            let (net, disk) = (self.net.clone(), self.pages_disk.clone());
            let series = work.kind == "series";
            let key = key.to_string();
            self.rt.spawn(async move {
                let found = films.variants(&net, &disk, &work.id, series).await.unwrap_or_default();
                on_screen(move |app| {
                    if let Some(w) = app.turns.works.get_mut(&id) {
                        w.posters = found;
                    }
                    app.turn_due(&key, at, x, y);
                });
            });
            return;
        }
        if have.posters.len() < 2 {
            return;
        }
        let next = have.at.map_or(0, |a| (a + 1) % have.posters.len());
        self.turn_to(page, key.to_string(), at, id, next, 0);
    }

    fn turn_to(&mut self, page: usize, key: String, at: usize, id: String, next: usize, tries: usize) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Some(url) = self.turns.works.get(&id).and_then(|w| w.posters.get(next)).cloned() else { return };
        let scale = ui.window().scale_factor();
        let (width, height) = ((ui.get_card_width() * scale).round() as u32, (ui.get_card_width() * 1.5 * scale).round() as u32);
        self.turns.coming += 1;
        self.turns.last = Some(Instant::now());
        let done = Box::new(move |new: Option<Pixels>| {
            on_screen(move |app| {
                app.turns.coming = app.turns.coming.saturating_sub(1);
                if let Some(w) = app.turns.works.get_mut(&id) {
                    w.at = Some(next);
                }
                let Some(new) = new else { return };
                if app.title(page, &key, at).map(mawj_core::model::Title::key).as_deref() != Some(id.as_str()) {
                    return;
                }
                let mut old = None;
                app.edit_card(page, &key, at, |c| old = (c.state == 1).then(|| pixels_of(&c.poster)).flatten());
                let Some(old) = old.filter(|o| (o.width, o.height) == (new.width, new.height)) else { return };
                if alike(&old, &new) {
                    // The add-on had given this very one.
                    let all = app.turns.works.get(&id).map_or(0, |w| w.posters.len());
                    if tries + 1 < all {
                        app.turn_to(page, key, at, id, (next + 1) % all, tries + 1);
                    }
                    return;
                }
                let seed = id.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) as f32 % 6.28;
                app.turns.waves.push(Wave { page, key, at, id, old: Arc::new(old), new: Arc::new(new), began: Instant::now(), seed });
                if !app.turns.clock.running() {
                    app.turns.clock.start(TimerMode::Repeated, Duration::from_millis(15), || with_app(|app| app.turns_move()));
                }
            })
        });
        self.pictures.ask(crate::pictures::Job { urls: vec![url], width, height, radius: 14.0 * scale, whole: false, done });
    }

    fn turns_move(&mut self) {
        let waves = std::mem::take(&mut self.turns.waves);
        let mut stay = Vec::new();
        for w in waves {
            if self.title(w.page, &w.key, w.at).map(mawj_core::model::Title::key).as_deref() != Some(w.id.as_str()) {
                continue;
            }
            let time = w.began.elapsed().as_secs_f32();
            let p = time / LASTS;
            let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(w.new.width, w.new.height);
            if p >= 1.0 {
                buffer.make_mut_bytes().copy_from_slice(&w.new.rgba);
            } else {
                wave(&w.old, &w.new, p, time, w.seed, buffer.make_mut_bytes());
            }
            let mut here = false;
            self.edit_card(w.page, &w.key, w.at, |c| {
                here = c.state == 1;
                if here {
                    c.poster = Image::from_rgba8_premultiplied(buffer);
                }
            });
            if here && p < 1.0 {
                stay.push(w);
            }
        }
        self.turns.waves = stay;
        if self.turns.waves.is_empty() {
            self.turns.clock.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(w: u32, h: u32, c: [u8; 3]) -> Pixels {
        Pixels { width: w, height: h, rgba: (0..w * h).flat_map(|_| [c[0], c[1], c[2], 255]).collect() }
    }

    #[test]
    fn a_wave_takes_one_and_leaves_the_other() {
        let (a, b) = (flat(120, 180, [200, 20, 20]), flat(120, 180, [20, 20, 200]));
        let mut out = vec![0; a.rgba.len()];
        wave(&a, &b, 0.0, 0.0, 1.0, &mut out);
        assert_eq!(&out[..4], &a.rgba[..4]);
        assert!(out.iter().zip(&a.rgba).filter(|(x, y)| x != y).count() < out.len() / 12);
        wave(&a, &b, 0.5, 0.7, 1.0, &mut out);
        assert_eq!(&out[..4], &a.rgba[..4]);
        assert_eq!(&out[out.len() - 4..], &b.rgba[..4]);
        wave(&a, &b, 1.0, 1.5, 1.0, &mut out);
        assert_eq!(out, b.rgba);
        assert!(alike(&a, &a) && !alike(&a, &b));
    }

    #[test]
    fn corners_stay_round() {
        let (mut a, mut b) = (flat(90, 135, [250, 250, 250]), flat(90, 135, [40, 90, 60]));
        for p in [&mut a, &mut b] {
            p.rgba[..4].copy_from_slice(&[0, 0, 0, 0]);
            let n = p.rgba.len();
            p.rgba[n - 4..].copy_from_slice(&[30, 30, 30, 40]);
        }
        let mut out = vec![0; a.rgba.len()];
        for step in 0..=20 {
            wave(&a, &b, step as f32 / 20.0, step as f32 * 0.07, 2.0, &mut out);
            assert_eq!((out[3], out[out.len() - 1]), (0, 40));
            assert!(out.chunks(4).all(|c| c[0] <= c[3] && c[1] <= c[3] && c[2] <= c[3]));
        }
    }
}
