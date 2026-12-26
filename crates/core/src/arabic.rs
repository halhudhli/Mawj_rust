//! Arabic names for what add-ons send in English. Anything unknown stays as it came.

pub fn genre(name: &str) -> &str {
    match name.trim().to_lowercase().as_str() {
        "action" => "أكشن",
        "adventure" => "مغامرة",
        "animation" => "رسوم متحركة",
        "anime" => "أنمي",
        "biography" => "سيرة ذاتية",
        "comedy" => "كوميديا",
        "crime" => "جريمة",
        "documentary" => "وثائقي",
        "drama" => "دراما",
        "family" => "عائلي",
        "fantasy" => "فانتازيا",
        "history" => "تاريخي",
        "horror" => "رعب",
        "music" | "musical" => "موسيقى",
        "mystery" => "غموض",
        "romance" => "رومانسي",
        "sci-fi" | "science fiction" => "خيال علمي",
        "sport" => "رياضة",
        "thriller" => "إثارة وتشويق",
        "war" => "حرب",
        "western" => "غرب أمريكي",
        "reality-tv" => "تلفزيون الواقع",
        "talk-show" => "برنامج حواري",
        "game-show" => "مسابقات",
        "short" => "قصير",
        "news" => "أخبار",
        _ => name,
    }
}

pub fn kind(kind: &str) -> &str {
    match kind {
        "movie" => "أفلام",
        "series" => "مسلسلات",
        "anime" => "أنمي",
        "tv" | "channel" => "قنوات",
        other => other,
    }
}

pub fn catalog(name: &str) -> &str {
    match name.trim().to_lowercase().as_str() {
        "top" | "top rated" | "imdbrating" => "الأعلى تقييماً",
        "popular" => "الأكثر شعبية",
        "trending" => "الرائج الآن",
        "featured" => "مختارات مميزة",
        "for you" => "مقترح لك",
        "new" | "new releases" => "أحدث الإصدارات",
        "latest" => "المضاف حديثاً",
        "now playing" => "يعرض الآن",
        "upcoming" => "قريباً",
        "recommended" => "موصى به",
        "most watched" => "الأكثر مشاهدة",
        "box office" => "شباك التذاكر",
        _ => genre(name),
    }
}

pub fn row_title(name: &str, k: &str) -> String {
    format!("{} · {}", catalog(name), kind(k))
}

/// "142 min" → «٢ س ٢٢ د» written with the digits the rest of the page uses.
pub fn runtime(raw: &str) -> Option<String> {
    let mins: u32 = raw.split_whitespace().next()?.trim_end_matches("min").parse().ok()?;
    match (mins / 60, mins % 60) {
        (0, 0) => None,
        (0, m) => Some(format!("{m} د")),
        (h, 0) => Some(format!("{h} س")),
        (h, m) => Some(format!("{h} س {m} د")),
    }
}

/// "2021–" means it is still running; "2021-2024" becomes a span with the longer dash.
pub fn years(raw: &str) -> String {
    let parts: Vec<&str> = raw.split(['–', '-']).map(str::trim).collect();
    match parts[..] {
        [from, ""] => format!("منذ {from}"),
        [from, to] if from.len() == 4 && to.len() == 4 => format!("{from}–{to}"),
        _ => raw.trim().to_string(),
    }
}

pub fn seasons(n: usize) -> String {
    match n {
        1 => "موسم واحد".into(),
        2 => "موسمان".into(),
        3..=10 => format!("{n} مواسم"),
        _ => format!("{n} موسماً"),
    }
}

pub fn days(n: i64) -> String {
    match n {
        1 => "يوم واحد".into(),
        2 => "يومان".into(),
        _ if matches!(n % 100, 3..=10) => format!("{n} أيام"),
        _ if n % 100 < 3 => format!("{n} يوم"),
        _ => format!("{n} يوماً"),
    }
}

pub const MONTHS: [&str; 12] = ["يناير", "فبراير", "مارس", "أبريل", "مايو", "يونيو", "يوليو", "أغسطس", "سبتمبر", "أكتوبر", "نوفمبر", "ديسمبر"];

/// 2025-03-01 as «1 مارس 2025».
pub fn day(iso: &str) -> String {
    let part = |a, b| iso.get(a..b).and_then(|p| p.parse::<usize>().ok());
    match (part(0, 4), part(5, 7).and_then(|m| MONTHS.get(m.wrapping_sub(1))), part(8, 10)) {
        (Some(y), Some(m), Some(d)) => format!("{d} {m} {y}"),
        _ => iso.into(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn counted_days() {
        assert_eq!([3, 11, 100, 105].map(super::days), ["3 أيام", "11 يوماً", "100 يوم", "105 أيام"]);
    }

    #[test]
    fn names() {
        assert_eq!(super::row_title("Popular", "movie"), "الأكثر شعبية · أفلام");
        assert_eq!(super::row_title("My list", "x"), "My list · x");
        assert_eq!(super::runtime("142 min").as_deref(), Some("2 س 22 د"));
        assert_eq!(super::runtime("N/A"), None);
        assert_eq!(super::years("2021–"), "منذ 2021");
        assert_eq!(super::years("2021-2024"), "2021–2024");
        assert_eq!(super::seasons(2), "موسمان");
    }
}
