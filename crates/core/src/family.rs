//! What a household asks of one app: a profile for the children with its own lock and its own hours,
//! watching that leaves no trace, and works put in ranks. It stays on this tablet.

use crate::cache::write_whole;
use crate::isles::Source;
use crate::model::Title;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

/// The highest first.
pub const RANKS: usize = 5;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kids {
    /// The code is not kept, only what it makes.
    lock: String,
    /// Minutes a day; 0 is without end.
    pub limit: u32,
    day: String,
    /// Seconds watched on that day, and minutes that were added to it.
    used: u32,
    extra: u32,
    /// Works a grown-up has opened with the code.
    pub opened: Vec<String>,
}

fn lock(salt: &str, pin: &str) -> String {
    let mut sum: Vec<u8> = format!("{salt}{pin}").into_bytes();
    for _ in 0..2000 {
        sum = Sha256::digest(&sum).to_vec();
    }
    format!("{salt}:{}", sum.iter().map(|b| format!("{b:02x}")).collect::<String>())
}

impl Kids {
    pub fn new(pin: &str) -> Kids {
        Kids { lock: lock(&format!("{:x}", crate::when::now()), pin), ..Default::default() }
    }

    pub fn opens(&self, pin: &str) -> bool {
        self.lock.split_once(':').is_some_and(|(salt, _)| lock(salt, pin) == self.lock)
    }

    fn turn(&mut self, today: &str) {
        if self.day != today {
            (self.day, self.used, self.extra) = (today.into(), 0, 0);
        }
    }

    /// Seconds that are left today; nothing when there is no limit.
    pub fn left(&self, today: &str) -> Option<u32> {
        let (used, extra) = if self.day == today { (self.used, self.extra) } else { (0, 0) };
        (self.limit > 0).then(|| ((self.limit + extra) * 60).saturating_sub(used))
    }

    pub fn watched(&mut self, today: &str, seconds: u32) {
        self.turn(today);
        self.used += seconds;
    }

    pub fn more(&mut self, today: &str, minutes: u32) {
        self.turn(today);
        self.extra += minutes;
    }
}

/// Whether an age mark is one for children. No mark at all is not.
pub fn for_kids(age: &str) -> bool {
    let a = age.trim().trim_start_matches('+').trim_end_matches('+').to_uppercase();
    matches!(a.as_str(), "G" | "PG" | "TV-Y" | "TV-Y7" | "TV-Y7-FV" | "TV-G" | "TV-PG" | "U" | "TP" | "AL" | "ALL" | "0" | "3" | "4" | "6" | "7")
}

/// The four shelves of the children's island, each with its lists.
pub fn shelves() -> [(&'static str, Vec<Source>); 4] {
    let film = |more: &str| Source::Films { path: "discover/movie".into(), more: format!("&certification_country=US&certification.lte=PG&include_adult=false&sort_by=popularity.desc&vote_count.gte=80{more}"), key: "results".into(), series: Some(false) };
    let show = |more: &str| Source::Films { path: "discover/tv".into(), more: format!("&include_adult=false&sort_by=popularity.desc&vote_count.gte=20{more}"), key: "results".into(), series: Some(true) };
    [
        ("الكل", vec![film("&with_genres=10751"), show("&with_genres=10762")]),
        ("رسوم متحركة", vec![film("&with_genres=16,10751"), show("&with_genres=16,10762")]),
        ("طبيعة وعلوم", vec![film("&with_genres=99&without_genres=10402,80,10752").replace_count("20"), show("&with_genres=99,10751").replace_count("3")]),
        ("أغانٍ", vec![film("&with_genres=10402,10751")]),
    ]
}

trait Fewer {
    fn replace_count(self, n: &str) -> Self;
}

impl Fewer for Source {
    fn replace_count(self, n: &str) -> Source {
        match self {
            Source::Films { path, more, key, series } => {
                let more = more.split('&').map(|p| if p.starts_with("vote_count.gte=") { format!("vote_count.gte={n}") } else { p.to_string() }).collect::<Vec<_>>().join("&");
                Source::Films { path, more, key, series }
            }
            s => s,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Room {
    pub kids: Option<Kids>,
    /// Works and the rank each was given, from 0.
    pub ranks: Vec<(usize, Title)>,
    /// The profile's code may be given by a finger instead.
    pub finger: bool,
    /// A picture from the tablet stands for this profile here.
    pub face: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Family {
    pub rooms: BTreeMap<String, Room>,
    /// Nothing is written down while it is on.
    pub private: bool,
}

impl Family {
    pub fn load(dir: &Path) -> Family {
        std::fs::read(dir.join("family.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        write_whole(&dir.join("family.json"), &serde_json::to_vec(self)?)
    }

    pub fn room(&mut self, who: &str) -> &mut Room {
        self.rooms.entry(who.into()).or_default()
    }

    pub fn kids(&self, who: &str) -> Option<&Kids> {
        self.rooms.get(who)?.kids.as_ref()
    }
}

impl Room {
    /// Gives a work a rank; the same one again takes it away.
    pub fn rank(&mut self, t: &Title, to: usize) {
        let had = self.ranks.iter().position(|r| r.1.id == t.id);
        let old = had.map(|i| self.ranks.remove(i).0);
        if old != Some(to) && to < RANKS {
            self.ranks.push((to, t.clone()));
        }
    }
}

/// Works that two or more of those present have kept and none of them has watched: the most wanted first.
/// Each present one is given by what they kept and what they have watched.
pub fn together(present: &[(Vec<Title>, std::collections::HashSet<String>)]) -> Vec<(Title, Vec<usize>)> {
    let mut out: Vec<(Title, Vec<usize>)> = Vec::new();
    for (i, (kept, _)) in present.iter().enumerate() {
        for t in kept.iter().filter(|t| !present.iter().any(|p| p.1.contains(&t.id))) {
            match out.iter_mut().find(|o| o.0.id == t.id) {
                Some(o) if !o.1.contains(&i) => o.1.push(i),
                Some(_) => {}
                None => out.push((t.clone(), vec![i])),
            }
        }
    }
    let enough = if present.len() > 1 { 2 } else { 1 };
    out.retain(|o| o.1.len() >= enough);
    out.sort_by_key(|o| std::cmp::Reverse(o.1.len()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: &str) -> Title {
        Title { id: id.into(), name: id.into(), kind: "movie".into(), ..Default::default() }
    }

    #[test]
    fn a_day_of_children() {
        let mut k = Kids::new("1234");
        assert!(k.opens("1234") && !k.opens("1235") && !k.opens(""));
        assert!(!serde_json::to_string(&k).unwrap().contains("1234\""));
        assert!(!Kids::default().opens(""));
        assert_eq!(k.left("2026-12-26"), None);
        k.limit = 30;
        assert_eq!(k.left("2026-12-26"), Some(1800));
        k.watched("2026-12-26", 1750);
        assert_eq!(k.left("2026-12-26"), Some(50));
        k.watched("2026-12-26", 100);
        assert_eq!(k.left("2026-12-26"), Some(0));
        k.more("2026-12-26", 30);
        assert_eq!(k.left("2026-12-26"), Some(1750));
        assert_eq!(k.left("2026-12-27"), Some(1800));
    }

    #[test]
    fn ages() {
        assert!(["G", "PG", "TV-Y7", "U", "+6"].into_iter().all(for_kids));
        assert!(!["PG-13", "PG12", "R", "TV-14", "TV-MA", "18+", "15", "", "NR"].into_iter().any(for_kids));
        let s = shelves();
        let Source::Films { more, .. } = &s[2].1[1] else { panic!() };
        assert!(more.contains("&vote_count.gte=3&") && !more.contains("gte=20"), "{more}");
    }

    #[test]
    fn ranks_and_company() {
        let mut r = Room::default();
        r.rank(&t("a"), 0);
        r.rank(&t("b"), 2);
        r.rank(&t("a"), 1);
        r.rank(&t("b"), 2);
        assert_eq!(r.ranks, [(1, t("a"))]);
        let set = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect();
        let all = together(&[(vec![t("a"), t("b"), t("c")], set(&["z"])), (vec![t("b"), t("c"), t("d")], set(&["c"])), (vec![t("b"), t("a")], set(&[]))]);
        assert_eq!(all, [(t("b"), vec![0, 1, 2]), (t("a"), vec![0, 2])]);
        assert_eq!(together(&[(vec![t("a")], set(&[]))]).len(), 1);
    }
}
