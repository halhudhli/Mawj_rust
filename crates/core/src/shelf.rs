//! What the owner changed about add-ons and rows on this tablet. The account's own lists stay as they are.

use crate::account::RowChoice;
use crate::addon::{arrange, Manifest, RowRequest};
use crate::cache::write_whole;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    pub url: String,
    pub on: bool,
    /// Added here, and not by the account.
    pub own: bool,
}

/// One profile's changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    /// In the owner's order. An add-on of the account that is not here yet comes after them.
    lines: Vec<Line>,
    /// Add-ons of the account that were removed here.
    gone: Vec<String>,
    /// Rows switched on or off here.
    rows: HashMap<String, bool>,
    /// Row keys in the owner's order.
    order: Vec<String>,
}

impl Own {
    /// Every add-on, whether it is on or not.
    pub fn lines(&self, given: &[String]) -> Vec<Line> {
        let mut out: Vec<Line> = self.lines.iter().filter(|l| l.own || given.contains(&l.url)).cloned().collect();
        for url in given {
            if !self.gone.contains(url) && !out.iter().any(|l| l.url == *url) {
                out.push(Line { url: url.clone(), on: true, own: false });
            }
        }
        out
    }

    pub fn has_gone(&self, given: &[String]) -> bool {
        given.iter().any(|u| self.gone.contains(u))
    }

    pub fn bring_back(&mut self) {
        self.gone.clear();
    }

    pub fn add(&mut self, given: &[String], url: &str) {
        self.gone.retain(|g| g != url);
        self.lines = self.lines(given);
        match self.lines.iter_mut().find(|l| l.url == url) {
            Some(l) => l.on = true,
            None => self.lines.push(Line { url: url.into(), on: true, own: true }),
        }
    }

    pub fn switch(&mut self, given: &[String], url: &str, on: bool) {
        self.lines = self.lines(given);
        if let Some(l) = self.lines.iter_mut().find(|l| l.url == url) {
            l.on = on;
        }
    }

    pub fn remove(&mut self, given: &[String], url: &str) {
        self.lines = self.lines(given);
        self.lines.retain(|l| l.url != url);
        if given.iter().any(|u| u == url) && !self.gone.iter().any(|g| g == url) {
            self.gone.push(url.into());
        }
    }

    pub fn carry(&mut self, given: &[String], from: usize, to: usize) {
        self.lines = self.lines(given);
        if from < self.lines.len() && to < self.lines.len() {
            let l = self.lines.remove(from);
            self.lines.insert(to, l);
        }
    }

    pub fn switch_row(&mut self, key: &str, on: bool) {
        self.rows.insert(key.into(), on);
    }

    /// `part` are rows of one add-on, or all of them, in their new order; they share out among
    /// themselves the places they had in `all`.
    pub fn order_rows(&mut self, all: &[String], part: &[String]) {
        let mut next = part.iter();
        self.order = all.iter().map(|k| if part.contains(k) { next.next().unwrap_or(k) } else { k }.clone()).collect();
    }

    /// Every row with its name and place, and whether it is shown.
    pub fn plan(&self, rows: Vec<RowRequest>, choices: &[RowChoice]) -> Vec<(RowRequest, bool)> {
        let mut out: Vec<(RowRequest, bool)> = arrange(rows, choices).into_iter().map(|(r, on)| { let on = self.rows.get(&r.key).copied().unwrap_or(on); (r, on) }).collect();
        if !self.order.is_empty() {
            let at: HashMap<&str, usize> = self.order.iter().enumerate().map(|(i, k)| (k.as_str(), i)).collect();
            out.sort_by_key(|(r, _)| at.get(r.key.as_str()).copied().unwrap_or(usize::MAX));
        }
        out
    }
}

/// All the profiles' changes.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Shelves(HashMap<String, Own>);

impl Shelves {
    pub fn load(dir: &Path) -> Shelves {
        std::fs::read(dir.join("addons.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) {
        let _ = write_whole(&dir.join("addons.json"), &serde_json::to_vec(self).unwrap_or_default());
    }

    pub fn of(&self, who: &str) -> Own {
        self.0.get(who).cloned().unwrap_or_default()
    }

    pub fn put(&mut self, who: &str, own: Own) {
        self.0.insert(who.into(), own);
    }
}

/// What an add-on does, in words.
pub fn does(m: &Manifest) -> String {
    let has = |n: &str| m.resources.iter().any(|r| r.name == n);
    let all = [(!m.catalogs.is_empty(), "كتالوجات"), (has("meta"), "تفاصيل"), (has("stream"), "مصادر"), (has("subtitles"), "ترجمة")];
    all.iter().filter(|a| a.0).map(|a| a.1).collect::<Vec<_>>().join(" · ")
}

/// Why something did not come, said to the owner.
pub fn why(error: &str) -> String {
    let code = error.strip_prefix("HTTP ").and_then(|c| c.parse::<u16>().ok());
    match code {
        Some(429) => "الخادم مشغول بكثرة الطلبات (429)".into(),
        Some(404) => "غير موجود في الخادم (404)".into(),
        Some(c @ (401 | 403)) => format!("رفض الخادم الطلب ({c})"),
        Some(c @ 500..) => format!("عطل في خادم الإضافة ({c})"),
        Some(c) => format!("ردّ الخادم بخطأ ({c})"),
        None if error.contains("timed out") || error.contains("slow") => "لم يرد الخادم في الوقت المحدد".into(),
        None if error.contains("sending request") || error.contains("connect") => "تعذّر الوصول إلى الخادم".into(),
        None if error.contains("line ") || error.contains("no metas") || error.contains("manifest") || error.contains("decoding") => "ردّ الخادم غير مفهوم".into(),
        None => error.into(),
    }
}

/// «3 صفوف»: one, two, a few, many.
pub fn count(n: usize, one: &str, two: &str, few: &str, many: &str) -> String {
    match (n, n % 100) {
        (1, _) => one.into(),
        (2, _) => two.into(),
        (_, 3..=10) => format!("{n} {few}"),
        _ => format!("{n} {many}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given() -> Vec<String> {
        ["a", "b", "c"].map(String::from).to_vec()
    }

    #[test]
    fn the_account_gives_and_the_owner_changes() {
        let mut o = Own::default();
        let names = |o: &Own, g: &[String]| o.lines(g).iter().map(|l| format!("{}{}", l.url, if l.on { "" } else { "-" })).collect::<Vec<_>>().join(" ");
        assert_eq!(names(&o, &given()), "a b c");
        o.switch(&given(), "b", false);
        o.carry(&given(), 2, 0);
        o.add(&given(), "mine");
        assert_eq!(names(&o, &given()), "c a b- mine");
        o.remove(&given(), "a");
        assert_eq!(names(&o, &given()), "c b- mine");
        // The account dropped one and gained another.
        assert_eq!(names(&o, &["c".to_string(), "new".into()]), "c mine new");
        assert!(o.has_gone(&given()));
        o.bring_back();
        assert_eq!(names(&o, &given()), "c b- mine a");
    }

    #[test]
    fn rows_keep_the_places_of_their_addon() {
        let row = |k: &str| RowRequest { key: k.into(), title: k.into(), kind: "movie".into(), url: k.into(), from: String::new() };
        let mut o = Own::default();
        let all: Vec<String> = ["x1", "y1", "x2", "y2"].map(String::from).to_vec();
        o.order_rows(&all, &["x2".to_string(), "x1".into()]);
        o.switch_row("y1", false);
        let p = o.plan(["y2", "x1", "new", "y1", "x2"].map(row).to_vec(), &[]);
        assert_eq!(p.iter().map(|(r, on)| format!("{}{}", r.key, if *on { "" } else { "-" })).collect::<Vec<_>>(), ["x2", "y1-", "x1", "y2", "new"]);
        assert_eq!((count(1, "صف", "صفان", "صفوف", "صفاً"), count(7, "", "", "صفوف", ""), count(14, "", "", "", "صفاً")), ("صف".into(), "7 صفوف".into(), "14 صفاً".into()));
    }
}
