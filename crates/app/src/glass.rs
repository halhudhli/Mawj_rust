//! The glass of a sheet that rises over a page: the page itself, blurred and deepened, cut along a
//! wave at its top. It is made once, when the sheet opens, and then costs no more than a picture.

use mawj_player::peek::Peek;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// Where the sheet stands in the window, in the interface's own lengths.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub window: (f32, f32),
    /// The dark of the chosen world, and whether its pages are pale.
    pub ground: [f32; 3],
    pub pale: bool,
}

const CORNER: f32 = 30.0;
const WAVE: f32 = 290.0;

/// The height of the wave's line at `x`. Its middle is a crest, where the moon comes up.
pub fn edge(x: f32, width: f32) -> f32 {
    let line = 22.0 - 11.0 * ((x - width / 2.0) / WAVE * std::f32::consts::TAU).cos();
    let side = CORNER - x.min(width - x).clamp(0.0, CORNER);
    line + CORNER - (CORNER * CORNER - side * side).max(0.0).sqrt()
}

/// The same line as a drawing: open for the gold, closed for a sheet without glass.
pub fn drawing(width: f32, height: f32) -> (String, String) {
    let n = (width / 6.0).ceil() as usize;
    let line: Vec<String> = (0..=n).map(|i| width * i as f32 / n as f32).map(|x| format!("{x:.1} {:.1}", edge(x, width))).collect();
    let line = format!("M{}", line.join("L"));
    let whole = format!("{line}L{width:.1} {height:.1}L0 {height:.1}Z");
    (line, whole)
}

fn blur(from: &[[f32; 3]], w: usize, h: usize, by: usize) -> Vec<[f32; 3]> {
    // Two passes along each side come close enough to a true blur.
    let pass = |from: &[[f32; 3]], w: usize, h: usize| {
        let mut out = vec![[0.0; 3]; w * h];
        for y in 0..h {
            let row = &from[y * w..(y + 1) * w];
            let at = |i: isize| row[i.clamp(0, w as isize - 1) as usize];
            let mut sum = [0.0; 3];
            for i in -(by as isize)..=by as isize {
                (0..3).for_each(|c| sum[c] += at(i)[c]);
            }
            for x in 0..w {
                // Turned on its side, so that the next pass goes the other way.
                out[x * h + y] = sum.map(|s| s / (2 * by + 1) as f32);
                (0..3).for_each(|c| sum[c] += at((x + by + 1) as isize)[c] - at(x as isize - by as isize)[c]);
            }
        }
        out
    };
    let a = pass(from, w, h);
    let b = pass(&a, h, w);
    let c = pass(&b, w, h);
    pass(&c, h, w)
}

pub fn make(p: &Peek, at: Place) -> Option<Image> {
    let (gw, gh) = (p.width / 2, p.height / 2);
    if gw < 8 || gh < 8 || at.width < 50.0 || at.height < 50.0 {
        return None;
    }
    let dot = |x: usize, y: usize| {
        let i = (y * p.width + x) * 4;
        [p.dots[i] as f32, p.dots[i + 1] as f32, p.dots[i + 2] as f32]
    };
    let mut small = Vec::with_capacity(gw * gh);
    for y in 0..gh {
        for x in 0..gw {
            let four = [dot(2 * x, 2 * y), dot(2 * x + 1, 2 * y), dot(2 * x, 2 * y + 1), dot(2 * x + 1, 2 * y + 1)];
            small.push([0, 1, 2].map(|c| four.iter().map(|d| d[c]).sum::<f32>() / 4.0));
        }
    }
    let soft = blur(&small, gw, gh, (gw / 80).max(1));
    let (w, h) = (at.width as usize, at.height as usize);
    let mut out = SharedPixelBuffer::<Rgba8Pixel>::new(w as u32, h as u32);
    let (sx, sy) = (gw as f32 / at.window.0, gh as f32 / at.window.1);
    let cut: Vec<f32> = (0..w).map(|x| edge(x as f32 + 0.5, at.width)).collect();
    for (y, row) in out.make_mut_slice().chunks_exact_mut(w).enumerate() {
        let v = ((at.y + y as f32) * sy - 0.5).clamp(0.0, gh as f32 - 1.001);
        let (vi, vf) = (v as usize, v.fract());
        for (x, px) in row.iter_mut().enumerate() {
            let deep = y as f32 + 0.5 - cut[x];
            let cover = (deep + 0.5).clamp(0.0, 1.0);
            if cover == 0.0 {
                continue;
            }
            let u = ((at.x + x as f32) * sx - 0.5).clamp(0.0, gw as f32 - 1.001);
            let (ui, uf) = (u as usize, u.fract());
            let i = vi * gw + ui;
            let c = [0, 1, 2].map(|c| {
                let top = soft[i][c] * (1.0 - uf) + soft[i + 1][c] * uf;
                let low = soft[i + gw][c] * (1.0 - uf) + soft[i + gw + 1][c] * uf;
                top * (1.0 - vf) + low * vf
            });
            // Richer colour, less light: what is written on it has to be read over a white poster too.
            let light = c.iter().fold(0.0f32, |a, b| a.max(*b)) / 255.0;
            let dim = 0.58 - 0.2 * light - if at.pale { 0.22 * light } else { 0.0 };
            let grey = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
            // A little brighter just under the edge, as thick glass is.
            let rim = 20.0 * (1.0 - deep / 70.0).clamp(0.0, 1.0).powi(2);
            let grain = ((x * 7 + y * 13) % 5) as f32 * 0.3 - 0.6;
            let done = [0, 1, 2].map(|k| {
                let rich = (grey + (c[k] - grey) * 1.45).clamp(0.0, 255.0);
                let v = rich * dim + at.ground[k] + rim + grain;
                (v.clamp(0.0, 255.0) * cover) as u8
            });
            *px = Rgba8Pixel { r: done[0], g: done[1], b: done[2], a: (cover * 255.0) as u8 };
        }
    }
    Some(Image::from_rgba8_premultiplied(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_over_any_page() {
        let page = |c: u8| Peek { width: 200, height: 120, dots: [c, c, c, 255].repeat(200 * 120) };
        let at = Place { x: 100.0, y: 80.0, width: 600.0, height: 400.0, window: (800.0, 480.0), ground: [7.0, 14.0, 22.0], pale: false };
        for c in [0, 128, 255] {
            let i = make(&page(c), at).unwrap().to_rgba8_premultiplied().unwrap();
            let d = i.as_slice();
            assert_eq!(d[0].a, 0);
            let middle = d[200 * 600 + 300];
            // Never so light that white words on it are lost.
            assert!(middle.a == 255 && middle.r < 125);
        }
        assert!(make(&Peek { width: 4, height: 4, dots: vec![0; 64] }, at).is_none());
        assert!(edge(300.0, 600.0) < edge(155.0, 600.0));
    }
}
