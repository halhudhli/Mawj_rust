//! «قائمتي»: the titles the owner keeps, here and in the account.

use crate::model::{text, Title};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub title: Title,
    pub added_at: i64,
    /// Kept on this tablet only, so far.
    pub local: bool,
    /// Taken out here while the account still has it.
    pub removed: bool,
}

impl Kept {
    pub fn from_account(v: &Value) -> Option<Kept> {
        Some(Kept {
            title: Title {
                id: text(v, "content_id")?,
                kind: text(v, "content_type")?,
                name: text(v, "name")?,
                poster: text(v, "poster"),
                background: text(v, "background"),
                logo: text(v, "logo"),
                description: text(v, "description"),
                year: text(v, "release_info"),
                rating: v.get("imdb_rating").and_then(Value::as_f64).filter(|r| *r > 0.0).map(|r| format!("{r:.1}")),
                runtime: None,
                genres: v.get("genres").and_then(Value::as_array).map(|a| a.iter().filter_map(|g| g.as_str().map(str::to_string)).collect()).unwrap_or_default(),
            },
            added_at: v.get("added_at").and_then(Value::as_i64).unwrap_or(0),
            local: false,
            removed: false,
        })
    }

    pub fn to_account(&self) -> Value {
        let t = &self.title;
        json!({
            "content_id": t.id, "content_type": t.kind, "name": t.name, "poster": t.poster, "poster_shape": "POSTER",
            "background": t.background, "logo": t.logo, "description": t.description, "release_info": t.year,
            "imdb_rating": t.rating.as_ref().and_then(|r| r.parse::<f32>().ok()), "genres": t.genres, "addon_base_url": null, "added_at": self.added_at,
        })
    }
}

fn same(a: &Title, b: &Title) -> bool {
    a.id == b.id && a.kind == b.kind
}

pub fn has(all: &[Kept], t: &Title) -> bool {
    all.iter().any(|k| !k.removed && same(&k.title, t))
}

pub fn add(all: &mut Vec<Kept>, t: &Title, now: i64) {
    match all.iter_mut().find(|k| same(&k.title, t)) {
        Some(k) => k.removed = false,
        None => all.push(Kept { title: t.clone(), added_at: now, local: true, removed: false }),
    }
}

pub fn remove(all: &mut Vec<Kept>, t: &Title) {
    all.retain(|k| !(k.local && same(&k.title, t)));
    for k in all.iter_mut().filter(|k| same(&k.title, t)) {
        k.removed = true;
    }
}

/// The account's list, with what was changed here and has not reached it yet.
pub fn joined(account: Vec<Kept>, here: Vec<Kept>) -> Vec<Kept> {
    let mut out = account;
    for h in here {
        match out.iter_mut().find(|k| same(&k.title, &h.title)) {
            Some(k) => k.removed = h.removed,
            None if h.local => out.push(h),
            None => {}
        }
    }
    out
}

/// The newest first.
pub fn shown(all: &[Kept], kind: Option<&str>) -> Vec<Title> {
    let mut list: Vec<&Kept> = all.iter().filter(|k| !k.removed && kind.is_none_or(|w| k.title.kind == w)).collect();
    list.sort_by_key(|k| std::cmp::Reverse(k.added_at));
    list.into_iter().map(|k| k.title.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: &str) -> Title {
        Title { id: id.into(), kind: "movie".into(), name: id.into(), ..Default::default() }
    }

    #[test]
    fn changes_here_survive_the_account() {
        let from: Vec<Kept> = [("a", 1), ("b", 2)].iter().filter_map(|(i, n)| Kept::from_account(&json!({"content_id": i, "content_type": "movie", "name": i, "added_at": n, "imdb_rating": 7.25}))).collect();
        assert_eq!(from[0].title.rating.as_deref(), Some("7.2"));
        let mut here = from.clone();
        remove(&mut here, &t("a"));
        add(&mut here, &t("c"), 9);
        let all = joined(from, here);
        assert_eq!(shown(&all, None).iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["c", "b"]);
        assert!(has(&all, &t("c")) && !has(&all, &t("a")));
        let mut all = all;
        remove(&mut all, &t("c"));
        assert_eq!(all.len(), 2);
        assert!(shown(&all, Some("series")).is_empty());
    }
}
