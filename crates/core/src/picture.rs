//! Pictures are cut to the exact size they are shown at, with their corners already rounded, away
//! from the screen's thread. The screen then only copies pixels, which keeps scrolling smooth.

use fast_image_resize as fir;

pub struct Pixels {
    pub width: u32,
    pub height: u32,
    /// RGBA, colours multiplied by alpha.
    pub rgba: Vec<u8>,
}

/// Fills `width`×`height` like a cover picture, never enlarging past the source by more than needed.
pub fn cover(bytes: &[u8], width: u32, height: u32, radius: f32) -> Result<Pixels, String> {
    let (width, height) = (width.clamp(1, 4096), height.clamp(1, 4096));
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let src = reader.decode().map_err(|e| e.to_string())?.into_rgba8();
    let (sw, sh) = src.dimensions();
    let src = fir::images::Image::from_vec_u8(sw, sh, src.into_raw(), fir::PixelType::U8x4).map_err(|e| e.to_string())?;
    let mut dst = fir::images::Image::new(width, height, fir::PixelType::U8x4);
    let options = fir::ResizeOptions::new()
        .resize_alg(fir::ResizeAlg::Convolution(fir::FilterType::Hamming))
        .fit_into_destination(Some((0.5, 0.35)));
    fir::Resizer::new().resize(&src, &mut dst, &options).map_err(|e| e.to_string())?;
    let mut rgba = dst.into_vec();
    for p in rgba.chunks_exact_mut(4) {
        if p[3] != 255 {
            let a = p[3] as u16;
            for c in &mut p[..3] {
                *c = (*c as u16 * a / 255) as u8;
            }
        }
    }
    round_corners(&mut rgba, width, height, radius);
    Ok(Pixels { width, height, rgba })
}

/// The shore of island number `n`, as points in a place of 1 by 1.
pub fn shore(n: usize) -> Vec<(f32, f32)> {
    // Each has its own bays: how deep, how many, and where they begin.
    const BAYS: [[(f32, f32, f32); 3]; 5] = [
        [(0.045, 3.0, 0.4), (0.035, 5.0, 1.9), (0.012, 11.0, 0.2)],
        [(0.05, 2.0, 2.2), (0.03, 4.0, 0.7), (0.014, 9.0, 1.4)],
        [(0.04, 4.0, 1.1), (0.035, 3.0, 2.8), (0.012, 13.0, 0.9)],
        [(0.055, 3.0, 3.6), (0.025, 6.0, 0.3), (0.012, 10.0, 2.1)],
        [(0.04, 5.0, 0.1), (0.04, 2.0, 1.2), (0.014, 12.0, 1.7)],
    ];
    let bays = BAYS[n % BAYS.len()];
    (0..96)
        .map(|i| {
            let a = i as f32 / 96.0 * std::f32::consts::TAU;
            let r = 0.9 - bays.iter().map(|(d, k, from)| d * (1.0 + (a * k + from).sin()) / 1.0).sum::<f32>() * 0.9;
            // Fuller than an ellipse, so that a name has its room.
            let full = |v: f32| v.signum() * v.abs().powf(0.62);
            (0.5 + 0.55 * r * full(a.cos()), 0.5 + 0.55 * r * full(a.sin()))
        })
        .collect()
}

/// The same as a path to be drawn, `width` by `height`.
pub fn shore_path(n: usize, width: f32, height: f32) -> String {
    let mut out = String::new();
    for (i, (x, y)) in shore(n).into_iter().enumerate() {
        out += &format!("{}{:.1} {:.1}", if i == 0 { "M" } else { "L" }, x * width, y * height);
    }
    out + "Z"
}

/// Cuts a picture to the shore of island number `n` and lets the night fall on it.
pub fn island(p: &mut Pixels, n: usize) {
    const FINE: u32 = 4;
    let line: Vec<(f32, f32)> = shore(n).into_iter().map(|(x, y)| (x * p.width as f32, y * p.height as f32)).collect();
    // A name is written over it: the brighter the picture, the deeper the night.
    let light = p.rgba.chunks_exact(4).step_by(7).map(|d| d[0] as f32 * 0.3 + d[1] as f32 * 0.6 + d[2] as f32 * 0.1).sum::<f32>() / (p.rgba.len() / 28).max(1) as f32;
    let keep = (46.0 / light.max(1.0)).clamp(0.26, 0.55);
    let mut seen = vec![0f32; p.width as usize];
    for y in 0..p.height {
        seen.fill(0.0);
        for part in 0..FINE {
            let at = y as f32 + (part as f32 + 0.5) / FINE as f32;
            let mut cross: Vec<f32> = line.iter().zip(line.iter().cycle().skip(1)).filter(|(a, b)| (a.1 <= at) != (b.1 <= at)).map(|(a, b)| a.0 + (at - a.1) / (b.1 - a.1) * (b.0 - a.0)).collect();
            cross.sort_by(f32::total_cmp);
            for c in cross.chunks_exact(2) {
                for x in c[0].floor().max(0.0) as usize..(c[1].ceil().max(0.0) as usize).min(seen.len()) {
                    seen[x] += (c[1].min(x as f32 + 1.0) - c[0].max(x as f32)).max(0.0) / FINE as f32;
                }
            }
        }
        for (x, k) in seen.iter().enumerate() {
            let at = (y as usize * p.width as usize + x) * 4;
            for (c, night) in p.rgba[at..at + 3].iter_mut().zip([12.0, 21.0, 31.0]) {
                *c = ((*c as f32 * keep + night * (1.0 - keep)) * k.min(1.0)) as u8;
            }
            p.rgba[at + 3] = (255.0 * k.min(1.0)) as u8;
        }
    }
}

/// Pictures of the same size as one that moves (GIF), `each` thousandths of a second long.
pub fn moving(all: Vec<Vec<u8>>, width: u32, height: u32, each: u32) -> Result<Vec<u8>, String> {
    use image::codecs::gif::{GifEncoder, Repeat};
    let mut out = Vec::new();
    {
        let mut gif = GifEncoder::new_with_speed(&mut out, 12);
        gif.set_repeat(Repeat::Infinite).map_err(|e| e.to_string())?;
        for dots in all {
            let one = image::RgbaImage::from_raw(width, height, dots).ok_or("wrong size")?;
            gif.encode_frame(image::Frame::from_parts(one, 0, 0, image::Delay::from_numer_denom_ms(each, 1))).map_err(|e| e.to_string())?;
        }
    }
    Ok(out)
}

/// A JPEG no longer than `most` on either side, to be sent and looked at.
pub fn small(bytes: &[u8], most: u32) -> Result<Vec<u8>, String> {
    let src = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let src = if src.width().max(src.height()) > most { src.resize(most, most, image::imageops::FilterType::Triangle) } else { src };
    let mut out = std::io::Cursor::new(Vec::new());
    src.into_rgb8().write_to(&mut out, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// The whole of a logo inside `width`×`height`, with nothing cut off. One drawn in dark ink on
/// nothing would vanish on our dark page, so it is given a light plate.
pub fn contain(bytes: &[u8], width: u32, height: u32) -> Result<Pixels, String> {
    let (width, height) = (width.clamp(1, 1024), height.clamp(1, 1024));
    let src = match drawing(bytes) {
        Some(tree) => draw(&tree?, width, height)?,
        None => {
            let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
            let mut limits = image::Limits::default();
            limits.max_alloc = Some(128 << 20);
            reader.limits(limits);
            reader.decode().map_err(|e| e.to_string())?.into_rgba8()
        }
    };
    let (sw, sh) = (src.width().max(1), src.height().max(1));
    let (mut light, mut solid, mut clear) = (0u64, 0u64, 0u64);
    for p in src.pixels() {
        if p[3] > 128 {
            light += p[0] as u64 * 3 + p[1] as u64 * 6 + p[2] as u64;
            solid += 10;
        } else {
            clear += 10;
        }
    }
    let plate = solid > 0 && clear * 12 > solid && light / solid < 52;
    let room = if plate { 0.78 } else { 1.0 };
    let k = (width as f32 * room / sw as f32).min(height as f32 * room / sh as f32);
    let (w, h) = (((sw as f32 * k) as u32).clamp(1, width), ((sh as f32 * k) as u32).clamp(1, height));
    let src = fir::images::Image::from_vec_u8(sw, sh, src.into_raw(), fir::PixelType::U8x4).map_err(|e| e.to_string())?;
    let mut dst = fir::images::Image::new(w, h, fir::PixelType::U8x4);
    let options = fir::ResizeOptions::new().resize_alg(fir::ResizeAlg::Convolution(fir::FilterType::Hamming));
    fir::Resizer::new().resize(&src, &mut dst, &options).map_err(|e| e.to_string())?;
    let small = dst.into_vec();
    let ground: [u8; 4] = if plate { [238, 242, 246, 255] } else { [0; 4] };
    let mut rgba = ground.repeat((width * height) as usize);
    let (left, top) = ((width - w) / 2, (height - h) / 2);
    for y in 0..h {
        for x in 0..w {
            let from = ((y * w + x) * 4) as usize;
            let to = (((y + top) * width + x + left) * 4) as usize;
            let a = small[from + 3] as u16;
            for c in 0..3 {
                rgba[to + c] = ((small[from + c] as u16 * a + ground[c] as u16 * (255 - a)) / 255) as u8;
            }
            rgba[to + 3] = if plate { 255 } else { a as u8 };
        }
    }
    if plate {
        round_corners(&mut rgba, width, height, width.min(height) as f32 * 0.2);
    }
    Ok(Pixels { width, height, rgba })
}

/// As high as asked and only as wide as it has to be.
pub fn snug(bytes: &[u8], most: u32, height: u32) -> Result<Pixels, String> {
    let ratio = match drawing(bytes) {
        Some(tree) => tree.map(|t| t.size().width() / t.size().height())?,
        None => {
            let (w, h) = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?.into_dimensions().map_err(|e| e.to_string())?;
            w as f32 / h.max(1) as f32
        }
    };
    contain(bytes, ((ratio * height as f32).round() as u32).clamp(1, most), height)
}

/// A picture that is told in lines and curves (SVG), when this is one.
fn drawing(bytes: &[u8]) -> Option<Result<resvg::usvg::Tree, String>> {
    let head = &bytes[..bytes.len().min(1024)];
    if bytes.len() > 4 << 20 || !head.windows(4).any(|w| w == b"<svg") && !head.trim_ascii_start().starts_with(b"<?xml") {
        return None;
    }
    // It may not bring in anything that lies outside of it.
    let mut o = resvg::usvg::Options::default();
    o.image_href_resolver.resolve_string = Box::new(|_, _| None);
    Some(resvg::usvg::Tree::from_data(bytes, &o).map_err(|e| e.to_string()))
}

fn draw(tree: &resvg::usvg::Tree, width: u32, height: u32) -> Result<image::RgbaImage, String> {
    use resvg::tiny_skia::{Pixmap, Transform};
    let k = (width as f32 / tree.size().width()).min(height as f32 / tree.size().height());
    let (w, h) = (((tree.size().width() * k).round() as u32).clamp(1, width), ((tree.size().height() * k).round() as u32).clamp(1, height));
    let mut map = Pixmap::new(w, h).ok_or("empty")?;
    resvg::render(tree, Transform::from_scale(k, k), &mut map.as_mut());
    let dots = map.pixels().iter().flat_map(|p| {
        let p = p.demultiply();
        [p.red(), p.green(), p.blue(), p.alpha()]
    });
    image::RgbaImage::from_raw(w, h, dots.collect()).ok_or_else(|| "empty".into())
}

fn round_corners(rgba: &mut [u8], w: u32, h: u32, radius: f32) {
    let r = radius.min(w.min(h) as f32 / 2.0);
    if r < 1.0 {
        return;
    }
    let n = r.ceil() as u32;
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (r - x as f32 - 0.5, r - y as f32 - 0.5);
            if dx <= 0.0 || dy <= 0.0 {
                continue;
            }
            let k = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if k >= 1.0 {
                continue;
            }
            for (px, py) in [(x, y), (w - 1 - x, y), (x, h - 1 - y), (w - 1 - x, h - 1 - y)] {
                let at = ((py * w + px) * 4) as usize;
                for c in &mut rgba[at..at + 4] {
                    *c = (*c as f32 * k) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn islands_stay_in_their_place() {
        for n in 0..5 {
            assert!(shore(n).iter().all(|(x, y)| (0.0..=1.0).contains(x) && (0.0..=1.0).contains(y)), "{n}");
            let mut p = Pixels { width: 214, height: 124, rgba: vec![255; 214 * 124 * 4] };
            island(&mut p, n);
            let a = |x: usize, y: usize| p.rgba[(y * 214 + x) * 4 + 3];
            assert_eq!((a(107, 62), a(0, 0), a(213, 123)), (255, 0, 0));
        }
    }

    #[test]
    fn a_logo_is_kept_whole_and_seen() {
        let png = |c: [u8; 4]| {
            let mut out = Vec::new();
            let i = image::RgbaImage::from_fn(40, 20, |x, _| if x < 20 { image::Rgba(c) } else { image::Rgba([0; 4]) });
            i.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
            out
        };
        let at = |p: &Pixels, x: u32, y: u32| p.rgba[((y * p.width + x) * 4) as usize..][..4].to_vec();
        let gold = contain(&png([214, 179, 106, 255]), 80, 80).unwrap();
        assert_eq!((at(&gold, 10, 40)[0], at(&gold, 40, 5)[3], at(&gold, 70, 40)[3]), (214, 0, 0));
        // Black on nothing gets its plate.
        let black = contain(&png([0, 0, 0, 255]), 80, 80).unwrap();
        assert_eq!((at(&black, 40, 5)[0], at(&black, 20, 40)[0]), (238, 0));
    }

    #[test]
    fn cover_cuts_and_rounds() {
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(300, 200, image::Rgb([200, 100, 50])))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let p = cover(&png, 80, 120, 12.0).unwrap();
        assert_eq!(p.rgba.len(), 80 * 120 * 4);
        assert_eq!(&p.rgba[..4], &[0, 0, 0, 0]);
        let mid = ((60 * 80 + 40) * 4) as usize;
        assert_eq!(p.rgba[mid + 3], 255);
        assert!((p.rgba[mid] as i32 - 200).abs() < 3);
        assert!(cover(b"not a picture", 10, 10, 0.0).is_err());
    }

    #[test]
    fn a_drawing_is_a_picture_too() {
        let svg = br##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="40" height="10"><rect width="40" height="10" fill="#ff8800"/><image href="/etc/passwd"/></svg>"##;
        let p = snug(svg, 92, 20).unwrap();
        assert_eq!((p.width, p.height, &p.rgba[..4]), (80, 20, &[255, 136, 0, 255][..]));
        assert!(snug(b"<?xml no", 92, 20).is_err() && snug(b"<html>", 92, 20).is_err());
    }
}
