//! Days and hours: reading what the services write, and counting from today.

use std::time::{SystemTime, UNIX_EPOCH};

/// This moment in seconds.
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// «2026-12-22» as days after the first of 1970.
pub fn day(iso: &str) -> Option<i64> {
    let mut parts = iso.get(..10)?.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    Some(era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468)
}

/// «2026-12-22T19:30:00.000Z», or with «+03:00» at its end, in seconds. A day alone is its beginning.
pub fn moment(iso: &str) -> Option<i64> {
    let days = day(iso)?;
    let Some(clock) = iso.get(11..) else { return Some(days * 86_400) };
    let n = |r: std::ops::Range<usize>| clock.get(r).and_then(|p| p.parse::<i64>().ok());
    let mut at = days * 86_400 + n(0..2)? * 3_600 + n(3..5)? * 60 + n(6..8).unwrap_or(0);
    if let Some(i) = clock.rfind(['+', '-']).filter(|i| *i >= 5) {
        let zone = &clock[i + 1..];
        let hours = zone.get(..2).and_then(|h| h.parse::<i64>().ok())?;
        let minutes = zone.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches(':').parse::<i64>().or_else(|_| zone.get(2..4).unwrap_or("0").parse()).unwrap_or(0);
        let away = hours * 3_600 + minutes * 60;
        at += if clock.as_bytes()[i] == b'+' { -away } else { away };
    }
    Some(at)
}

pub const WEEK: [&str; 7] = ["الأحد", "الاثنين", "الثلاثاء", "الأربعاء", "الخميس", "الجمعة", "السبت"];

/// 0 is Sunday, with which the week begins here.
pub fn weekday(day: i64) -> usize {
    (day + 4).rem_euclid(7) as usize
}

/// How far a day is from today, in words.
pub fn until(days: i64) -> String {
    match days {
        ..=0 => "اليوم".into(),
        1 => "غداً".into(),
        2 => "بعد يومين".into(),
        3..=10 => format!("بعد {days} أيام"),
        _ => format!("بعد {days} يوماً"),
    }
}

/// The day and the month of the year of the Hijra by Umm al-Qura's average reckoning; it may be a day off.
pub fn hijri(day: i64) -> (i64, i64, i64) {
    // The tabular calendar, counted from its first day.
    let n = day + 2_440_588 - 1_948_440 + 10_632;
    let cycle = (n - 1) / 10_631;
    let l = n - 10_631 * cycle + 354;
    let j = ((10_985 - l) / 5_316) * ((50 * l) / 17_719) + (l / 5_670) * ((43 * l) / 15_238);
    let l = l - ((30 - j) / 15) * ((17_719 * j) / 50) - (j / 16) * ((15_238 * j) / 43) + 29;
    let m = (24 * l) / 709;
    (30 * cycle + j - 30, m, l - (709 * m) / 24)
}

pub const HIJRI: [&str; 12] = ["محرم", "صفر", "ربيع الأول", "ربيع الآخر", "جمادى الأولى", "جمادى الآخرة", "رجب", "شعبان", "رمضان", "شوال", "ذو القعدة", "ذو الحجة"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_hours() {
        assert_eq!(day("1970-01-01"), Some(0));
        for d in [-1, 0, 59, 11_016, 20_813, 40_000] {
            assert_eq!(day(&crate::details::day_of(d)), Some(d));
        }
        assert_eq!(moment("2026-12-22T19:30:00.000Z"), Some(day("2026-12-22").unwrap() * 86_400 + 70_200));
        assert_eq!(moment("2026-12-22T19:30:00+03:00"), moment("2026-12-22T16:30:00Z"));
        assert_eq!(moment("2026-12-22T19:30:00-0500"), moment("2026-12-23T00:30:00Z"));
        assert_eq!(moment("no day at all"), None);
        // The 26th of December 2026 is a Saturday.
        assert_eq!(WEEK[weekday(day("2026-12-26").unwrap())], "السبت");
        // The first of Ramadan 1447 was the 18th of February 2026, give or take the moon.
        let (y, m, d) = hijri(day("2026-02-18").unwrap());
        assert!((y, m) == (1447, 9) && d <= 2 || (y, m) == (1447, 8) && d >= 29, "{y} {m} {d}");
    }
}
