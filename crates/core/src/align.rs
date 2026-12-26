//! «الضبط التلقائي»: finds how far a subtitle is from what is said, by laying the times of its lines over the
//! times in which someone speaks — known from another subtitle that belongs to the film itself, or heard in its sound.

/// Lines as (start, end) in seconds.
pub type Times = Vec<(f64, f64)>;

const STEP: f64 = 0.05;

/// The times of the lines of an SRT file.
pub fn times(text: &str) -> Times {
    let clock = |t: &str| -> Option<f64> {
        let t = t.split_whitespace().next()?.replace(',', ".");
        t.split(':').try_fold(0.0, |s, p| p.parse::<f64>().ok().map(|p| s * 60.0 + p))
    };
    text.lines().filter_map(|l| l.split_once("-->")).filter_map(|(a, b)| Some((clock(a)?, clock(b)?))).filter(|(a, b)| b > a && b - a < 20.0).collect()
}

fn grid(t: &Times, from: f64, cells: usize, scale: f64) -> Vec<f32> {
    let mut out = vec![0.0f32; cells];
    for (a, b) in t {
        let (a, b) = ((a * scale - from) / STEP, (b * scale - from) / STEP);
        for c in out.iter_mut().take((b.max(0.0) as usize).min(cells)).skip(a.max(0.0) as usize) {
            *c = 1.0;
        }
    }
    out
}

/// What was found: seconds to add to the subtitle's times, how fast it runs beside the film, and how sure it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub delay: f64,
    pub scale: f64,
    /// How far the best place stands above the others, in their own spread.
    pub sure: f64,
}

/// Films run at 24 pictures a second and television at 25, and subtitles are made for either.
const SCALES: [f64; 5] = [1.0, 24.0 / 23.976, 23.976 / 24.0, 25.0 / 23.976, 23.976 / 25.0];

/// `heard` says, for each twentieth of a second from `from` on, how likely someone is speaking.
/// `most` is how far away it is looked for.
pub fn lay(words: &Times, heard: &[f32], from: f64, most: f64) -> Option<Found> {
    let n = heard.len();
    let reach = (most / STEP) as usize;
    if n < 400 {
        return None;
    }
    let mean = heard.iter().sum::<f32>() / n as f32;
    let voice: Vec<f32> = heard.iter().map(|h| h - mean).collect();
    if voice.iter().all(|v| v.abs() < 0.01) {
        return None;
    }
    let mut best: Option<Found> = None;
    for scale in SCALES {
        // The subtitle's own grid begins `reach` before the sound's, so every place is inside it.
        let whole = grid(words, from - most, n + 2 * reach, scale);
        if whole.iter().filter(|c| **c > 0.0).count() < 60 {
            continue;
        }
        let edge = whole.iter().sum::<f32>() / whole.len() as f32;
        let whole: Vec<f32> = whole.iter().map(|c| c - edge).collect();
        // The delay of place `i` is `most - i * STEP`: the subtitle's line at t is heard at t + delay.
        let score: Vec<f32> = (0..=2 * reach).map(|i| voice.iter().zip(&whole[i..i + n]).map(|(a, b)| a * b).sum::<f32>()).collect();
        let (at, top) = score.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
        let m = score.iter().sum::<f32>() / score.len() as f32;
        let spread = (score.iter().map(|s| (s - m) * (s - m)).sum::<f32>() / score.len() as f32).sqrt().max(1e-6);
        let sure = f64::from((top - m) / spread);
        // Another speed has to be clearly better, for in a short stretch they look alike.
        if best.is_none_or(|b| sure > b.sure * 1.12) {
            best = Some(Found { delay: ((most - at as f64 * STEP) * 100.0).round() / 100.0, scale, sure });
        }
    }
    best
}

/// The lines of a subtitle that belongs to the film, as if they had been heard.
pub fn as_heard(t: &Times, from: f64, until: f64) -> Vec<f32> {
    grid(t, from, ((until - from) / STEP).max(0.0) as usize, 1.0)
}

/// Where someone speaks in a stretch of sound: one channel, 16 bits, `rate` samples a second.
pub fn voices(sound: &[i16], rate: u32) -> Vec<f32> {
    let size = (f64::from(rate) * STEP) as usize;
    if size == 0 || sound.len() < size * 20 {
        return Vec::new();
    }
    // Speech lives between 250 and 3400: one filter takes the drums away and another the hiss.
    let (dt, low, high) = (1.0 / rate as f32, 250.0f32, 3400.0f32);
    let (rl, rh) = (1.0 / (2.0 * std::f32::consts::PI * low), 1.0 / (2.0 * std::f32::consts::PI * high));
    let (al, ah) = (rl / (rl + dt), dt / (rh + dt));
    let (mut x0, mut y, mut z) = (0.0f32, 0.0f32, 0.0f32);
    let mut loud: Vec<f32> = Vec::with_capacity(sound.len() / size);
    for part in sound.chunks_exact(size) {
        let mut sum = 0.0;
        for s in part {
            let x = f32::from(*s) / 32768.0;
            y = al * (y + x - x0);
            x0 = x;
            z += ah * (y - z);
            sum += z * z;
        }
        loud.push((sum / size as f32 + 1e-9).log10() * 10.0);
    }
    // What is loud beside its own neighbourhood of a few seconds, not beside the whole film.
    let wide = (4.0 / STEP) as usize;
    (0..loud.len())
        .map(|i| {
            let near = &loud[i.saturating_sub(wide)..(i + wide).min(loud.len())];
            let (lo, hi) = near.iter().fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(*x), h.max(*x)));
            if hi - lo < 6.0 || loud[i] < -62.0 { 0.0 } else { ((loud[i] - lo) / (hi - lo)).clamp(0.0, 1.0).powi(2) }
        })
        .collect()
}

/// A subtitle with other times.
pub fn moved(text: &str, scale: f64, delay: f64) -> String {
    let clock = |t: f64| {
        let ms = (t.max(0.0) * 1000.0).round() as u64;
        format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
    };
    text.lines()
        .map(|l| match l.split_once("-->").map(|(a, b)| times(&format!("{a}-->{b}"))) {
            Some(t) if !t.is_empty() => format!("{} --> {}", clock(t[0].0 * scale + delay), clock(t[0].1 * scale + delay)),
            _ => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines of odd lengths at odd times, the same each run.
    fn talk(n: usize) -> Times {
        let (mut t, mut seed) = (3.0, 7u64);
        let mut next = |a: f64, b: f64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            a + (seed >> 40) as f64 / (1u64 << 24) as f64 * (b - a)
        };
        (0..n)
            .map(|_| {
                let a = t + next(0.3, 5.0);
                t = a + next(0.8, 3.5);
                (a, t)
            })
            .collect()
    }

    #[test]
    fn a_shift_is_found() {
        let real = talk(300);
        for off in [-12.4, 0.0, 3.35, 41.0] {
            let late: Times = real.iter().map(|(a, b)| (a - off, b - off)).collect();
            let f = lay(&late, &as_heard(&real, 300.0, 540.0), 300.0, 60.0).unwrap();
            assert!((f.delay - off).abs() < 0.11 && f.scale == 1.0 && f.sure > 5.0, "{off}: {f:?}");
        }
        // Another film's subtitle fits nowhere.
        let other: Times = talk(700).split_off(350).iter().map(|(a, b)| (a - 1100.0, b - 1100.0)).collect();
        let f = lay(&other, &as_heard(&real, 300.0, 540.0), 300.0, 60.0).unwrap();
        assert!(f.sure < 5.0, "{f:?}");
    }

    #[test]
    fn another_speed_is_found() {
        let real = talk(600);
        let fast: Times = real.iter().map(|(a, b)| (a * 23.976 / 25.0, b * 23.976 / 25.0)).collect();
        let f = lay(&fast, &as_heard(&real, 1200.0, 1500.0), 1200.0, 60.0).unwrap();
        assert!((f.scale - 25.0 / 23.976).abs() < 1e-6 && f.delay.abs() < 0.2, "{f:?}");
    }

    #[test]
    fn speech_is_heard() {
        // A voice at 400 in the talk's own times, over a low drone.
        let real = talk(90);
        let rate = 8000;
        let sound: Vec<i16> = (0..rate * 200).map(|i| {
            let t = i as f64 / rate as f64;
            let on = real.iter().any(|(a, b)| t >= *a && t < *b);
            let v = 0.2 * (t * 60.0 * 6.283).sin() + if on { 0.3 * (t * 400.0 * 6.283).sin() * (t * 4.0 * 6.283).sin().abs() } else { 0.0 };
            (v * 20000.0) as i16
        }).collect();
        let heard = voices(&sound, rate);
        assert_eq!(heard.len(), 4000);
        let late: Times = real.iter().map(|(a, b)| (a + 5.5, b + 5.5)).collect();
        let f = lay(&late, &heard, 0.0, 30.0).unwrap();
        assert!((f.delay + 5.5).abs() < 0.2 && f.sure > 5.0, "{f:?}");
        assert_eq!(moved("1\n00:00:01,000 --> 00:00:02,000\nHi", 1.0, 1.5), "1\n00:00:02,500 --> 00:00:03,500\nHi");
    }
}
