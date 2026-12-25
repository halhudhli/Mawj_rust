//! What the owner says of works: a rating, a note, lists of their own, and what to be told of.
//! It stays on this tablet, apart for each profile.

use crate::cache::write_whole;
use crate::model::Title;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Opinion {
    pub title: Title,
    /// Halves of a star, from 1 to 10.
    pub score: u8,
    pub note: String,
    pub at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct List {
    pub id: u32,
    pub name: String,
    pub items: Vec<Title>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reminder {
    pub title: Title,
    /// The day it is told of, as 2026-12-22.
    pub day: String,
    pub text: String,
}

/// Someone whose news or birthday is wanted.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fan {
    /// The number TMDB knows them by.
    pub film: u64,
    pub name: String,
    pub photo: Option<String>,
    pub born: Option<String>,
    pub follow: bool,
    pub birthday: bool,
    /// A work to suggest on the birthday.
    pub pick: String,
    /// The works that were known at the last look, and the day of it.
    pub seen: Vec<String>,
    pub looked: String,
    /// The alarms that were set for them.
    pub alarms: Vec<i32>,
    pub birthday_on: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Diary {
    pub fans: Vec<Fan>,
    /// By the key of the work.
    pub opinions: BTreeMap<String, Opinion>,
    pub notes: BTreeMap<String, String>,
    /// Where a work was seen, when that was not here.
    pub elsewhere: BTreeMap<String, String>,
    pub lists: Vec<List>,
    pub reminders: Vec<Reminder>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Diaries {
    pub all: BTreeMap<String, Diary>,
}

const FILE: &str = "diary.json";

impl Diaries {
    pub fn load(dir: &Path) -> Diaries {
        std::fs::read(dir.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        write_whole(&dir.join(FILE), &serde_json::to_vec(self)?)
    }
}

impl Diary {
    pub fn listed(&self, key: &str) -> usize {
        self.lists.iter().filter(|l| l.items.iter().any(|t| t.key() == key)).count()
    }

    /// Puts the work in the list, or takes it out again. Gives back whether it is in now.
    pub fn toggle(&mut self, list: usize, t: &Title) -> bool {
        let Some(l) = self.lists.get_mut(list) else { return false };
        let before = l.items.len();
        l.items.retain(|x| x.key() != t.key());
        let added = l.items.len() == before;
        if added {
            l.items.insert(0, t.clone());
        }
        added
    }

    pub fn new_list(&mut self, name: &str) -> Option<usize> {
        let name: String = name.trim().chars().take(40).collect();
        if name.is_empty() || self.lists.iter().any(|l| l.name == name) {
            return None;
        }
        let id = self.lists.iter().map(|l| l.id).max().unwrap_or(0) + 1;
        self.lists.push(List { id, name, items: Vec::new() });
        Some(self.lists.len() - 1)
    }
}

/// 9 halves as «4.5».
pub fn stars(score: u8) -> String {
    if score % 2 == 0 { format!("{}", score / 2) } else { format!("{}.5", score / 2) }
}

/// How long the rest of a series takes at so many episodes a day: the days, and minutes of each.
pub fn plan(left: usize, minutes: i64, a_day: usize) -> (usize, i64) {
    let a_day = a_day.max(1);
    (left.div_ceil(a_day), a_day as i64 * minutes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_and_plans() {
        let mut d = Diary::default();
        let t = Title { id: "tt1".into(), kind: "movie".into(), ..Default::default() };
        let at = d.new_list(" سهرة الخميس ").unwrap();
        assert!(d.new_list("سهرة الخميس").is_none() && d.new_list("  ").is_none());
        assert!(d.toggle(at, &t) && d.listed("movie:tt1") == 1);
        assert!(!d.toggle(at, &t) && d.listed("movie:tt1") == 0);
        assert_eq!((stars(9), stars(10), stars(1)), ("4.5".into(), "5".into(), "0.5".into()));
        assert_eq!(plan(11, 50, 3), (4, 150));
        assert_eq!(plan(0, 50, 0), (0, 50));
    }
}
