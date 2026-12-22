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
}
