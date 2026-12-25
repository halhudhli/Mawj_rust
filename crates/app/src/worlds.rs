//! «العوالم»: each theme is a set of colours, and some of them a scene of their own.

use crate::{later, on_screen, tablet, App, Night, Sea, Swatch, WorldCard};
use slint::{Color, ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode, VecModel};
use std::f32::consts::TAU;
use std::time::Duration;

type Rgb = (u8, u8, u8);

const fn hex(c: u32) -> Rgb {
    ((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

struct World {
    id: &'static str,
    name: &'static str,
    about: &'static str,
    ground: Rgb,
    raised: Rgb,
    card: Rgb,
    gold: Rgb,
    /// The lighter tone of the same light.
    moon: Rgb,
    light: bool,
}

const fn w(id: &'static str, name: &'static str, about: &'static str, c: [u32; 5]) -> World {
    World { id, name, about, ground: hex(c[0]), raised: hex(c[1]), card: hex(c[2]), gold: hex(c[3]), moon: hex(c[4]), light: false }
}

/// The first seven have a scene; the others are colours alone. A new one is only ever added at the end.
const WORLDS: &[World] = &[
    w("sea", "بحر موج", "ليل البحر وذهب القمر", [0x070D14, 0x0D1620, 0x121C26, 0xD6B36A, 0xF1DDA6]),
    World { id: "dawn", name: "الفجر", about: "فاتح: رمل عاجي وبحر فضي، وذهب أعمق للنهار", ground: hex(0xF3E9D8), raised: hex(0xFBF5EA), card: hex(0xE9DCC6), gold: hex(0x85601A), moon: hex(0x6E4D10), light: true },
    w("dunes", "كثبان", "ليل الصحراء وهلالها، وكثبان نحاسية", [0x170F12, 0x221619, 0x2C1C1E, 0xE0A060, 0xF2D39A]),
    w("aurora", "الشفق", "شرائط ضوء خضراء وبنفسجية فوق الجبال", [0x03121A, 0x081C24, 0x0C252D, 0x4CF0B8, 0xA8F7DC]),
    w("reef", "المرجان", "تحت الماء: أشعة وفقاعات ومرجان وردي", [0x062C37, 0x0A3644, 0x0F4150, 0xFF8A73, 0xFFC2B4]),
    w("galaxy", "المجرة", "سديم بنفسجي ونجوم لا تنتهي", [0x07051A, 0x100C28, 0x171236, 0xC08CFF, 0xE9DCFF]),
    w("sadu", "السدو", "نسيج السدو: عنابي وأسود وذهبي", [0x1C0A0D, 0x261014, 0x311519, 0xE3B04B, 0xF1E6D0]),
    w("gold", "ذهبي", "", [0x0F0E0B, 0x1D1A14, 0x262116, 0xE8A91C, 0xFFE28A]),
    w("jade", "يشم", "", [0x0B0F0D, 0x141D18, 0x16251D, 0x22D37C, 0x7BF08D]),
    w("rose-gold", "ذهب وردي", "", [0x100C0F, 0x1F161D, 0x281A24, 0xEC70A9, 0xFFB37A]),
    w("arctic", "أزرق قطبي", "", [0x0B0E14, 0x141A24, 0x161E2A, 0x3D8EF7, 0x7DE9FF]),
    w("graphite", "غرافيت", "", [0x0C0D0F, 0x17191D, 0x20242A, 0xAAB2BE, 0xF3F5F7]),
    w("crimson", "قرمزي", "", [0x0D0D0D, 0x1A1A1A, 0x241A1A, 0xFF5252, 0xFF9A94]),
    w("ocean", "محيط", "", [0x0D0D0F, 0x1A1A1E, 0x1A1F24, 0x42A5F5, 0x9AD0FF]),
    w("violet", "بنفسجي", "", [0x0D0D0F, 0x1A1A1E, 0x1F1A24, 0xC06CD4, 0xE6B4F2]),
    w("emerald", "زمردي", "", [0x0D0D0D, 0x1A1A1A, 0x1A241A, 0x66BB6A, 0xA9E0AC]),
    w("amber", "كهرماني", "", [0x0F0D0D, 0x1E1A1A, 0x24201A, 0xFFA726, 0xFFD18A]),
    w("rose", "وردي", "", [0x0D0D0D, 0x1A1A1A, 0x241A1F, 0xF0568A, 0xFFA3C2]),
    w("white", "أبيض", "", [0x0D0D0D, 0x1A1A1A, 0x222222, 0xF0F0F0, 0xFFFFFF]),
];
const SCENES: usize = 7;
const DAWN: usize = 1;

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// All the tones of a world, worked out from its five. «بحر موج» keeps those it was drawn with.
#[derive(Clone, Copy)]
struct Tones {
    ground: Rgb,
    raised: Rgb,
    card: Rgb,
    panel: Rgb,
    lifted: Rgb,
    gold: Rgb,
    gold_light: Rgb,
    ink: Rgb,
    title: Rgb,
    foam: Rgb,
    fog: Rgb,
    soft: Rgb,
    muted: Rgb,
    haze: Rgb,
    face: Rgb,
    deep: Rgb,
    dusk: Rgb,
    bad: Rgb,
    bad_light: Rgb,
    care: Rgb,
}

impl World {
    fn tones(&self) -> Tones {
        if self.id == "sea" {
            return Tones {
                ground: self.ground, raised: self.raised, card: self.card, panel: hex(0x0F1A25), lifted: hex(0x16283A), gold: self.gold, gold_light: self.moon,
                ink: hex(0xEEF2F6), title: hex(0xF6F1E4), foam: hex(0xE6EBF0), fog: hex(0xC3CCD6), soft: hex(0xB7C2CE), muted: hex(0x8796A8),
                haze: hex(0x3B5A6E), face: hex(0x2F4A5A), deep: hex(0x1B2A38), dusk: hex(0x2B3443), bad: hex(0xE58A7B), bad_light: hex(0xF0A99C), care: hex(0xEAB06A),
            };
        }
        let ink = if self.light { hex(0x2C2318) } else { mix(hex(0xF4F5F7), self.moon, 0.06) };
        let title = if self.light { hex(0x1E170E) } else { mix(hex(0xFFFFFF), self.moon, 0.14) };
        Tones {
            ground: self.ground,
            raised: self.raised,
            card: self.card,
            panel: mix(self.raised, self.ground, 0.15),
            lifted: mix(self.card, self.gold, 0.08),
            gold: self.gold,
            gold_light: self.moon,
            ink,
            title,
            foam: mix(ink, self.ground, 0.05),
            fog: mix(ink, self.ground, 0.2),
            soft: mix(ink, self.ground, 0.27),
            muted: mix(ink, self.ground, if self.light { 0.34 } else { 0.42 }),
            haze: mix(self.card, self.gold, 0.3),
            face: mix(self.card, self.gold, 0.22),
            deep: mix(self.card, self.gold, 0.08),
            dusk: mix(self.card, self.moon, 0.12),
            bad: if self.light { hex(0xA8382A) } else { hex(0xE58A7B) },
            bad_light: if self.light { hex(0x8F2D20) } else { hex(0xF0A99C) },
            care: if self.light { hex(0x8A5600) } else { hex(0xEAB06A) },
        }
    }
}

fn c(c: Rgb) -> Color {
    Color::from_rgb_u8(c.0, c.1, c.2)
}

// ---------------------------------------------------------------- the scenes

/// How a layer goes: not at all, along the width one way or the other, or up.
const STILL: i32 = 0;
const LEFT: i32 = 1;
const RIGHT: i32 = 2;
const UP: i32 = 3;

struct Canvas {
    w: usize,
    h: usize,
    /// Red, green, blue and how much of it covers what lies under it, already multiplied.
    dots: Vec<[f32; 4]>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Canvas {
        Canvas { w, h, dots: vec![[0.0; 4]; w * h] }
    }

    fn put(&mut self, x: usize, y: usize, c: Rgb, a: f32) {
        if a <= 0.0 {
            return;
        }
        let d = &mut self.dots[y * self.w + x];
        let a = a.min(1.0);
        for (k, v) in [c.0, c.1, c.2].into_iter().enumerate() {
            d[k] = v as f32 / 255.0 * a + d[k] * (1.0 - a);
        }
        d[3] = a + d[3] * (1.0 - a);
    }

    /// `f` tells the colour and the cover at a point, both sides going from 0 to 1.
    fn paint(&mut self, f: impl Fn(f32, f32) -> (Rgb, f32)) {
        for y in 0..self.h {
            for x in 0..self.w {
                let (c, a) = f((x as f32 + 0.5) / self.w as f32, (y as f32 + 0.5) / self.h as f32);
                self.put(x, y, c, a);
            }
        }
    }

    fn sky(&mut self, stops: &[(f32, u32)]) {
        let all: Vec<(f32, Rgb)> = stops.iter().map(|s| (s.0, hex(s.1))).collect();
        self.paint(|_, y| {
            let i = all.iter().rposition(|s| s.0 <= y).unwrap_or(0);
            let next = all.get(i + 1).unwrap_or(&all[i]);
            let t = if next.0 > all[i].0 { (y - all[i].0) / (next.0 - all[i].0) } else { 0.0 };
            (mix(all[i].1, next.1, t.clamp(0.0, 1.0)), 1.0)
        });
    }

    fn disc(&mut self, x: f32, y: f32, r: f32, c: Rgb, a: f32) {
        let (px, py, r) = (x * self.w as f32, y * self.h as f32, r * self.h as f32);
        for iy in (py - r - 1.0).max(0.0) as usize..((py + r + 2.0).max(0.0) as usize).min(self.h) {
            for ix in (px - r - 1.0).max(0.0) as usize..((px + r + 2.0).max(0.0) as usize).min(self.w) {
                let d = ((ix as f32 + 0.5 - px).powi(2) + (iy as f32 + 0.5 - py).powi(2)).sqrt();
                self.put(ix, iy, c, a * (r - d + 0.5).clamp(0.0, 1.0));
            }
        }
    }

    /// A branch that parts in two again and again.
    fn coral(&mut self, x: f32, y: f32, way: f32, long: f32, thick: f32, more: u32) {
        let ratio = self.h as f32 / self.w as f32;
        for s in 0..=24 {
            let t = s as f32 / 24.0;
            self.disc(x + way.cos() * long * t * ratio, y + way.sin() * long * t, thick * (1.0 - 0.2 * t), mix(hex(0x7A4A4C), hex(0xE08A78), 1.0 - more as f32 / 4.0), 1.0);
        }
        if more > 0 {
            let (x, y) = (x + way.cos() * long * ratio, y + way.sin() * long);
            let lean = if more % 2 == 0 { 0.1 } else { -0.08 };
            self.coral(x, y, way - 0.5 + lean, long * 0.8, thick * 0.84, more - 1);
            self.coral(x, y, way + 0.5 + lean, long * 0.76, thick * 0.84, more - 1);
        }
    }

    /// Everything under a line; `line` gives its height for a place along the width.
    fn below(&mut self, line: impl Fn(f32) -> f32, c: Rgb, a: f32, crest: Option<(Rgb, f32)>) {
        for x in 0..self.w {
            let top = line((x as f32 + 0.5) / self.w as f32) * self.h as f32;
            for y in top.max(0.0) as usize..self.h {
                self.put(x, y, c, a * (y as f32 + 1.0 - top).clamp(0.0, 1.0));
            }
            if let Some((c, a)) = crest {
                for y in (top - 2.0).max(0.0) as usize..((top + 3.0).max(0.0) as usize).min(self.h) {
                    self.put(x, y, c, a * (1.3 - (y as f32 + 0.5 - top).abs()).clamp(0.0, 1.0));
                }
            }
        }
    }

    fn stars(&mut self, n: usize, low: f32, c: Rgb, again: usize) {
        for i in 0..n {
            // Scattered with no order that the eye would find.
            let stir = |k: u32| {
                let mut v = (i as u32 + 1).wrapping_mul(0x9E37_79B1) ^ k;
                v = (v ^ (v >> 15)).wrapping_mul(0x85EB_CA77);
                v = (v ^ (v >> 13)).wrapping_mul(0xC2B2_AE3D);
                ((v ^ (v >> 16)) & 0xffff) as f32 / 65536.0
            };
            let (x, y) = (stir(17), stir(4099) * low);
            let (r, a) = (0.0016 + (i % 3) as f32 * 0.0011, 0.3 + (i % 5) as f32 * 0.13);
            // One at the edge is seen at the other edge too.
            for k in -1..=again as i32 {
                self.disc((x + k as f32) / again as f32, y, r, c, a);
            }
        }
    }

    fn image(&self, fade: impl Fn(f32) -> f32) -> SharedPixelBuffer<Rgba8Pixel> {
        let mut out = SharedPixelBuffer::<Rgba8Pixel>::new(self.w as u32, self.h as u32);
        for (i, (px, d)) in out.make_mut_slice().iter_mut().zip(&self.dots).enumerate() {
            let (x, y) = (i % self.w, i / self.w);
            let f = fade((y as f32 + 0.5) / self.h as f32) * 255.0;
            // A grain too fine to be seen keeps the soft tones from standing in steps.
            let g = ((x * 7 + y * 13) % 8) as f32 / 8.0 - 0.44;
            let v = |k: usize| (d[k] * f + g * d[3]).round().clamp(0.0, 255.0) as u8;
            let a = (d[3] * f).round().clamp(0.0, 255.0) as u8;
            *px = Rgba8Pixel { r: v(0).min(a), g: v(1).min(a), b: v(2).min(a), a };
        }
        out
    }

    /// Upside down: the foot comes to the head.
    fn flip(&mut self) {
        let rows: Vec<[f32; 4]> = self.dots.chunks(self.w).rev().flatten().copied().collect();
        self.dots = rows;
    }

    fn over(&mut self, top: &Canvas) {
        for y in 0..self.h {
            for x in 0..self.w {
                let t = top.dots[y.min(top.h - 1) * top.w + x.min(top.w - 1)];
                let d = &mut self.dots[y * self.w + x];
                (0..4).for_each(|k| d[k] = t[k] + d[k] * (1.0 - t[3]));
            }
        }
    }
}

/// A wave that comes round again twice in a layer that is two windows wide... `n` crests in one window.
fn wave(base: f32, high: f32, n: f32, start: f32) -> impl Fn(f32) -> f32 {
    move |x| base + high * (x * n * TAU + start).sin() + high * 0.3 * (x * n * 2.0 * TAU - start * 1.6).sin()
}

/// What stands still, and two layers over it. A layer that goes along is two windows wide (or high)
/// and the same in both, so it can go round without an end.
struct Scene {
    base: Canvas,
    one: (Canvas, i32),
    two: (Canvas, i32),
}

fn scene(id: &str, w: usize, h: usize) -> Scene {
    let mut base = Canvas::new(w, h);
    let wide = || Canvas::new(w * 2, h);
    let (mut one, mut two) = (wide(), wide());
    // In a layer two windows wide a place counts for twice as much.
    let run = |f: Box<dyn Fn(f32) -> f32>| move |x: f32| f(x * 2.0);
    let mut ways = (LEFT, RIGHT);
    match id {
        "dawn" => {
            base.sky(&[(0.0, 0xF6EFE3), (0.6, 0xEFE2CD), (1.0, 0xE6D3B5)]);
            base.disc(0.62, 0.2, 0.2, hex(0xE9B96A), 0.12);
            base.disc(0.62, 0.2, 0.075, hex(0xE9B96A), 0.6);
            one.below(run(Box::new(wave(0.62, 0.018, 2.0, 0.0))), hex(0xC9D6DD), 0.6, Some((hex(0x9A7429), 0.4)));
            two.below(run(Box::new(wave(0.75, 0.015, 2.0, 2.0))), hex(0xA9BDC8), 0.55, None);
            two.below(run(Box::new(wave(0.87, 0.012, 1.0, 4.0))), hex(0x8FA6B3), 0.5, None);
        }
        "dunes" => {
            base.sky(&[(0.0, 0x0F0B14), (0.55, 0x2A1A1C), (1.0, 0x3D2416)]);
            base.stars(70, 0.45, hex(0xF4E3C4), 1);
            base.disc(0.62, 0.2, 0.17, hex(0xF2D39A), 0.06);
            // The crescent: a disc with another one cut out of it.
            let (x, y, r) = (0.62 * w as f32, 0.2 * h as f32, 0.07 * h as f32);
            for iy in 0..h / 2 {
                for ix in 0..w {
                    let d = |cx: f32, cy: f32| ((ix as f32 + 0.5 - cx).powi(2) + (iy as f32 + 0.5 - cy).powi(2)).sqrt();
                    let a = (r - d(x, y) + 0.5).clamp(0.0, 1.0) * (d(x + r * 0.45, y - r * 0.25) - r * 0.85 + 0.5).clamp(0.0, 1.0);
                    base.put(ix, iy, hex(0xF2D39A), a);
                }
            }
            one.below(run(Box::new(wave(0.62, 0.045, 1.0, 0.4))), hex(0x5A3420), 0.9, None);
            two.below(run(Box::new(wave(0.75, 0.035, 1.0, 2.4))), hex(0x7A4626), 1.0, Some((hex(0xE0A060), 0.5)));
            two.below(run(Box::new(wave(0.88, 0.026, 1.0, 4.6))), hex(0x9A5C30), 1.0, None);
        }
        "aurora" => {
            base.sky(&[(0.0, 0x03121A), (1.0, 0x061F26)]);
            base.stars(46, 0.6, hex(0xDFFCF2), 1);
            for (y, high, start) in [(0.3f32, 1.0f32, 0.0f32), (0.45, 0.65, 2.0)] {
                one.paint(move |x, v| {
                    let x = x * 2.0;
                    let line = y + 0.07 * (x * TAU + start).sin() + 0.03 * (x * 2.0 * TAU - start).sin();
                    let d = v - line;
                    // A curtain: sharp at its foot and long above it.
                    let a = if d > 0.0 { (-(d / 0.02).powi(2)).exp() } else { (d / 0.14).exp() } * 0.5 * high;
                    (mix(hex(0x2BE3A8), hex(0x7B6CF0), ((x * TAU).sin() * 0.5 + 0.5).powi(2)), a)
                });
            }
            let peaks = [0.78, 0.72, 0.79, 0.68, 0.77, 0.71, 0.78, 0.69, 0.77, 0.715, 0.785, 0.735, 0.78];
            let line = move |x: f32| {
                let at = (x * 2.0).fract() * 12.0;
                let i = at as usize;
                peaks[i] + (peaks[(i + 1).min(12)] - peaks[i]) * at.fract()
            };
            two.below(line, hex(0x020B10), 1.0, None);
            ways = (LEFT, STILL);
        }
        "reef" => {
            base.sky(&[(0.0, 0x0B4552), (0.5, 0x062C37), (1.0, 0x03161D)]);
            for x in [0.1f32, 0.29, 0.49, 0.69, 0.87] {
                base.paint(move |u, v| {
                    let (l, r) = (x + v * 0.075, x + 0.04 + v * 0.14);
                    let edge = ((u - l) / 0.012).clamp(0.0, 1.0) * ((r - u) / 0.012).clamp(0.0, 1.0);
                    (hex(0xBFF3FF), 0.2 * edge * (1.0 - v / 0.78).max(0.0))
                });
            }
            for (bx, tall) in [(0.05f32, 0.036f32), (0.085, 0.05), (0.125, 0.034), (0.87, 0.034), (0.91, 0.052), (0.955, 0.038)] {
                base.coral(bx, 0.97, -TAU / 4.0, tall, 0.012, 4);
            }
            base.below(wave(0.955, 0.01, 1.0, 1.0), hex(0x02121A), 1.0, None);
            one = Canvas::new(w, h * 2);
            for (x, y, r) in [(0.17f32, 0.1f32, 0.012f32), (0.19, 0.35, 0.008), (0.81, 0.2, 0.013), (0.83, 0.7, 0.008), (0.56, 0.5, 0.009), (0.42, 0.85, 0.006), (0.67, 0.3, 0.008), (0.31, 0.65, 0.01)] {
                for k in 0..2 {
                    let (cx, cy, r) = (x * w as f32, (y + k as f32) * h as f32, r * h as f32);
                    for iy in (cy - r - 2.0).max(0.0) as usize..((cy + r + 3.0) as usize).min(h * 2) {
                        for ix in (cx - r - 2.0).max(0.0) as usize..((cx + r + 3.0) as usize).min(w) {
                            let d = ((ix as f32 + 0.5 - cx).powi(2) + (iy as f32 + 0.5 - cy).powi(2)).sqrt();
                            one.put(ix, iy, hex(0xBFF3FF), 0.5 * (1.1 - (d - r).abs()).clamp(0.0, 1.0));
                        }
                    }
                }
            }
            ways = (UP, STILL);
        }
        "galaxy" => {
            base.paint(|x, y| (mix(hex(0x0B0820), hex(0x05040F), (x + y) / 2.0), 1.0));
            for (cx, cy, rx, ry, col, a) in [(0.5f32, 0.47f32, 0.46f32, 0.25f32, 0xB06CFFu32, 0.5f32), (0.66, 0.35, 0.24, 0.19, 0xFF7AC8, 0.38), (0.31, 0.58, 0.21, 0.15, 0xFF7AC8, 0.26)] {
                base.paint(move |x, y| {
                    let (dx, dy) = (x - cx, y - cy);
                    let (dx, dy) = (dx * 0.97 + dy * 0.24, dy * 0.97 - dx * 0.24);
                    let d = ((dx / rx).powi(2) + (dy / ry).powi(2)).sqrt().min(1.0);
                    (hex(col), a * (1.0 - d).powi(2) * (1.0 + 0.6 * d))
                });
            }
            one.stars(110, 1.0, hex(0xF3EAFF), 2);
            ways = (LEFT, STILL);
        }
        "sadu" => {
            base.sky(&[(0.0, 0x1C0A0D), (1.0, 0x2C0F13)]);
            let ratio = w as f32 / h as f32;
            // Diamonds in the cloth, each with a light of its own.
            base.paint(move |x, y| {
                let (gx, gy) = (x * ratio / 0.2, y / 0.25);
                let d = ((gx.fract() - 0.5).abs() * 0.2 / 0.036 + (gy.fract() - 0.5).abs() * 0.25 / 0.028).max(0.0);
                let shine = ((gx as i32 * 5 + gy as i32 * 3) % 7) as f32 / 7.0;
                (hex(0xE3B04B), if d < 1.0 && y < 0.8 { 0.05 + 0.16 * shine } else { 0.0 })
            });
            // The woven band. The same number of threads in each window, so that it closes.
            let n = (ratio / 0.075).round().max(4.0);
            one.paint(move |x, y| {
                let x = (x * 2.0).fract() * n;
                let u = (x.fract() - 0.5).abs() * 2.0;
                let (a, b, e) = (0.82, 0.89, 0.935);
                if y < a {
                    (hex(0), 0.0)
                } else if y < b {
                    let v = 1.0 - (y - a) / (b - a);
                    (if u + v < 0.55 { hex(0xE3B04B) } else if u + v < 1.05 { hex(0x1A0B0C) } else { hex(0x7A1A22) }, 1.0)
                } else if y < e {
                    let v = ((y - b) / (e - b) - 0.5).abs() * 2.0;
                    (if u + v < 0.4 { hex(0xB8282F) } else if u + v < 0.85 { hex(0x1A0B0C) } else { hex(0xF1E6D0) }, 1.0)
                } else {
                    (if (0.95..0.958).contains(&y) { hex(0xE3B04B) } else { hex(0x7A1A22) }, 1.0)
                }
            });
            ways = (RIGHT, STILL);
        }
        _ => {
            base.sky(&[(0.0, 0x0A1724), (1.0, 0x05090F)]);
            base.disc(0.62, 0.2, 0.16, hex(0xF1DDA6), 0.06);
            base.disc(0.62, 0.2, 0.065, hex(0xF1DDA6), 0.85);
            one.below(run(Box::new(wave(0.58, 0.024, 2.0, 0.0))), hex(0x12263A), 0.8, Some((hex(0xD6B36A), 0.6)));
            two.below(run(Box::new(wave(0.72, 0.02, 2.0, 2.0))), hex(0x0F2031), 0.9, None);
            two.below(run(Box::new(wave(0.85, 0.016, 1.0, 4.0))), hex(0x0B1826), 1.0, None);
        }
    }
    Scene { base, one: (one, ways.0), two: (two, ways.1) }
}

fn light(c: Rgb) -> f32 {
    let f = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.0) + 0.7152 * f(c.1) + 0.0722 * f(c.2)
}

/// How far two colours stand from each other; from 4.5 on, small words can be read.
fn apart(a: Rgb, b: Rgb) -> f32 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// How much of a scene may be seen behind a page before its quietest words are hard to read.
fn much(s: &Canvas, w: &World) -> f32 {
    let muted = w.tones().muted;
    let foot = &s.dots[s.dots.len() / 2..];
    let clear = |m: f32| {
        let hard = foot.iter().step_by(7).filter(|d| apart(muted, mix(w.ground, ((d[0] * 255.0) as u8, (d[1] * 255.0) as u8, (d[2] * 255.0) as u8), m)) < 4.2).count();
        hard * 7 * 20 < foot.len()
    };
    (4..=12).rev().map(|i| i as f32 * 0.05).find(|m| clear(*m)).unwrap_or(0.15)
}

/// The foot of a scene, clearer the lower it goes, to lie behind a page.
fn horizon(world: &World, w: usize, h: usize) -> SharedPixelBuffer<Rgba8Pixel> {
    let s = scene(world.id, w, h);
    let mut all = s.base;
    all.over(&s.one.0);
    all.over(&s.two.0);
    // What is woven closely would be a crowd behind the posters.
    let much = much(&all, world).min(if world.id == "sadu" { 0.16 } else { 1.0 });
    all.image(|y| ((y - 0.42) / 0.5).clamp(0.0, 1.0).powf(1.3) * much)
}

// ---------------------------------------------------------------- choosing

#[derive(Default)]
pub struct Worlds {
    now: Option<usize>,
    drawn: bool,
    size: (u32, u32),
    clock: Timer,
}

pub fn wire(ui: &crate::MainWindow, app: &mut App) {
    ui.on_world_pick(|i| later(move |app| app.world_pick(i as usize)));
    ui.on_worlds_enter(|| later(|app| app.worlds_enter()));
    app.world_apply();
    // The hour is looked at now and then, for those who want another world by day.
    app.worlds.clock.start(TimerMode::Repeated, Duration::from_secs(60), || {
        crate::with_app(|app| app.world_apply());
    });
}

fn at(theme: usize) -> usize {
    if theme < WORLDS.len() { theme } else { 0 }
}

/// «الفجر» from six until six when it goes by the hour, and what was chosen at night.
fn for_hour(chosen: usize, by_day: bool, hour: i32) -> usize {
    let chosen = at(chosen);
    match by_day {
        false => chosen,
        true if (6..18).contains(&hour) => DAWN,
        true if chosen == DAWN => 0,
        true => chosen,
    }
}

pub fn name(theme: usize) -> &'static str {
    WORLDS[at(theme)].name
}

impl App {
    pub fn world_apply(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let hour = crate::mine::local(crate::mine::now()).hour;
        let world = for_hour(self.settings.theme as usize, self.settings.theme_by_day, hour);
        // A picture of the size of the window, made again only when that changes a lot.
        let size = ui.window().size();
        let small = ((size.width / 2).clamp(320, 900), (size.height / 2).clamp(320, 900));
        let sized = self.worlds.size.0.abs_diff(small.0) + self.worlds.size.1.abs_diff(small.1) < 40;
        if self.worlds.now == Some(world) && sized {
            return;
        }
        let changed = self.worlds.now != Some(world);
        (self.worlds.now, self.worlds.size) = (Some(world), small);
        let w = &WORLDS[world];
        let t = w.tones();
        let sea = ui.global::<Sea>();
        sea.set_ground(c(t.ground));
        sea.set_raised(c(t.raised));
        sea.set_card(c(t.card));
        sea.set_panel(c(t.panel));
        sea.set_lifted(c(t.lifted));
        sea.set_gold(c(t.gold));
        sea.set_gold_light(c(t.gold_light));
        sea.set_ink(c(t.ink));
        sea.set_title(c(t.title));
        sea.set_foam(c(t.foam));
        sea.set_fog(c(t.fog));
        sea.set_soft(c(t.soft));
        sea.set_muted(c(t.muted));
        sea.set_haze(c(t.haze));
        sea.set_face_tone(c(t.face));
        sea.set_deep(c(t.deep));
        sea.set_dusk(c(t.dusk));
        sea.set_bad(c(t.bad));
        sea.set_bad_light(c(t.bad_light));
        sea.set_care(c(t.care));
        sea.set_good(c(if w.light { hex(0x2C6B47) } else { hex(0x8FCFAE) }));
        // On dark glass a pale world is written as the sea is.
        let n = if w.light { WORLDS[0].tones() } else { t };
        let night = ui.global::<Night>();
        night.set_ground(c(n.ground));
        night.set_raised(c(n.raised));
        night.set_card(c(n.card));
        night.set_gold(c(n.gold));
        night.set_gold_light(c(n.gold_light));
        night.set_ink(c(n.ink));
        night.set_title(c(n.title));
        night.set_soft(c(n.soft));
        night.set_muted(c(n.muted));
        let own = w.light || w.id == "sea";
        night.set_glass(c(if own { hex(0x21364A) } else { mix(t.card, t.gold, 0.16) }));
        night.set_glass_low(c(if own { hex(0x0F1C28) } else { t.raised }));
        // The sea itself stays as calm as it has always been.
        let with = (1..SCENES).contains(&world);
        if with {
            self.rt.spawn_blocking(move || {
                let made = horizon(&WORLDS[world], small.0 as usize, small.1 as usize);
                on_screen(move |app| {
                    if let (Some(ui), true) = (app.ui.upgrade(), app.worlds.now == Some(world)) {
                        ui.global::<Sea>().set_horizon(Image::from_rgba8_premultiplied(made));
                        ui.global::<Sea>().set_with_horizon(true);
                    }
                });
            });
        }
        // The one before does not stay under the new colours.
        if changed {
            sea.set_with_horizon(false);
        }
        sea.set_pale(w.light);
        tablet::pale(w.light);
        self.worlds_show();
    }

    /// The dark that the glass of a sheet is deepened with.
    pub fn world_glass(&self) -> ([f32; 3], bool) {
        let w = &WORLDS[self.worlds.now.unwrap_or(0)];
        let g = if w.light || w.id == "sea" { (7, 14, 22) } else { w.ground };
        ([g.0 as f32, g.1 as f32, g.2 as f32], w.light)
    }

    fn worlds_enter(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        if !self.worlds.drawn {
            self.worlds.drawn = true;
            self.rt.spawn_blocking(|| {
                let whole = |_: f32| 1.0;
                let made: Vec<_> = WORLDS[..SCENES]
                    .iter()
                    .map(|w| {
                        let mut s = scene(w.id, 360, 200);
                        // The name lies at the foot, so the woven band goes above it.
                        if w.id == "sadu" {
                            s.one.0.flip();
                        }
                        (s.base.image(whole), (s.one.0.image(whole), s.one.1), (s.two.0.image(whole), s.two.1))
                    })
                    .collect();
                on_screen(move |app| {
                    let Some(ui) = app.ui.upgrade() else { return };
                    let cards = made.into_iter().zip(WORLDS).map(|((base, one, two), w)| {
                        let (t, i) = (w.tones(), Image::from_rgba8_premultiplied);
                        WorldCard { name: w.name.into(), about: w.about.into(), base: i(base), one: i(one.0), one_way: one.1, two: i(two.0), two_way: two.1, tint: c(w.gold), ground: c(w.ground), ink: c(t.title), soft: c(t.fog) }
                    });
                    ui.set_worlds(ModelRc::new(VecModel::from(cards.collect::<Vec<_>>())));
                });
            });
            let blank = WORLDS[..SCENES].iter().map(|w| WorldCard { name: w.name.into(), about: w.about.into(), tint: c(w.gold), ground: c(w.ground), ink: c(w.tones().title), soft: c(w.tones().fog), ..Default::default() });
            ui.set_worlds(ModelRc::new(VecModel::from(blank.collect::<Vec<_>>())));
            ui.set_swatches(ModelRc::new(VecModel::from(WORLDS[SCENES..].iter().map(|w| Swatch { name: w.name.into(), ground: c(w.ground), card: c(w.card), gold: c(w.gold), moon: c(w.moon), ink: c(w.tones().ink) }).collect::<Vec<_>>())));
        }
        self.worlds_show();
    }

    fn worlds_show(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_world_now(at(self.settings.theme as usize) as i32);
    }

    fn world_pick(&mut self, i: usize) {
        if i >= WORLDS.len() {
            return;
        }
        self.settings.theme = i as u32;
        // Chosen by hand in the middle of the day, it has to be seen.
        let by_hour = self.settings.theme_by_day && self.worlds.now == Some(DAWN) && i != DAWN;
        self.save_settings();
        self.world_apply();
        self.worlds_show();
        self.show_settings();
        if by_hour {
            self.toast(&format!("يظهر «{}» مساءً، لأن الثيم يتبع الوقت", WORLDS[i].name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything that is written can be read, in every world.
    #[test]
    fn all_can_be_read() {
        for w in WORLDS {
            let t = w.tones();
            for (what, a, b, least) in [
                ("ink", t.ink, t.card, 7.0),
                ("title", t.title, t.card, 7.0),
                ("fog", t.fog, t.raised, 6.0),
                ("soft", t.soft, t.raised, 5.0),
                ("muted", t.muted, t.raised, 4.5),
                ("gold", t.gold, t.raised, 4.5),
                ("gold on card", t.gold, t.card, 4.0),
                ("on gold", t.ground, t.gold, 4.5),
                ("light", t.gold_light, t.card, 5.0),
                ("bad", t.bad, t.raised, 4.5),
                ("care", t.care, t.raised, 4.5),
            ] {
                assert!(apart(a, b) >= least, "{} {what}: {:.2}", w.id, apart(a, b));
            }
        }
    }

    #[test]
    fn by_the_hour() {
        assert_eq!([for_hour(3, false, 9), for_hour(3, true, 9), for_hour(3, true, 18), for_hour(DAWN, true, 5), for_hour(99, false, 0)], [3, DAWN, 3, 0, 0]);
    }

    /// Where a layer goes round, its two halves are the same.
    #[test]
    fn scenes_close() {
        for w in &WORLDS[..SCENES] {
            let s = scene(w.id, 120, 80);
            assert!(s.base.dots.iter().all(|d| d[3] > 0.99));
            println!("{} {}", w.id, much(&s.base, w));
            for (l, way) in [&s.one, &s.two] {
                let same = |a: [f32; 4], b: [f32; 4]| (0..4).all(|k| (a[k] - b[k]).abs() < 0.02);
                if *way == LEFT || *way == RIGHT {
                    assert!((0..80).all(|y| (0..120).all(|x| same(l.dots[y * 240 + x], l.dots[y * 240 + x + 120]))), "{}", w.id);
                } else if *way == UP {
                    assert!((0..120 * 80).all(|i| same(l.dots[i], l.dots[i + 120 * 80])), "{}", w.id);
                }
            }
        }
    }
}
