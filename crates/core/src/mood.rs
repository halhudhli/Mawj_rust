//! «بوصلة المزاج»: gathers, from the rows already on the page, the titles that fit a mood.

use crate::model::{Section, Title};
use std::collections::HashSet;

pub const MOODS: &[(&str, &[&str])] = &[
    ("هادئ", &["drama", "romance", "family", "documentary"]),
    ("مشوّق", &["thriller", "action", "mystery", "crime"]),
    ("يضحك", &["comedy", "animation"]),
    ("مؤثر", &["drama", "romance", "war"]),
    ("يدعو للتفكير", &["science fiction", "sci-fi", "mystery", "history", "documentary"]),
];

pub fn matches(sections: &[Section], mood: usize, limit: usize) -> Vec<Title> {
    let Some((_, wanted)) = MOODS.get(mood) else { return Vec::new() };
    let mut seen = HashSet::new();
    sections
        .iter()
        .flat_map(|s| &s.items)
        .filter(|t| t.genres.iter().any(|g| wanted.iter().any(|w| g.to_lowercase().contains(w))))
        .filter(|t| seen.insert(t.key()))
        .take(limit)
        .cloned()
        .collect()
}
