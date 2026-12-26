//! «متابعة المشاهدة»: what was left half-way, and the next episode of what was finished.

use crate::details::Details;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A title counts as watched from here on, as in the original app.
const DONE: f64 = 0.90;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub content_id: String,
    pub content_type: String,
    #[serde(default)]
    pub video_id: String,
    #[serde(default)]
    pub season: Option<i32>,
    #[serde(default)]
    pub episode: Option<i32>,
    #[serde(default)]
    pub position: i64,
    #[serde(default)]
    pub duration: i64,
    #[serde(default)]
    pub last_watched: i64,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        if self.duration > 0 { (self.position as f64 / self.duration as f64).clamp(0.0, 1.0) as f32 } else { 0.0 }
    }

    pub fn done(&self) -> bool {
        self.duration > 0 && self.position as f64 / self.duration as f64 >= DONE
    }
}

/// How many whole days have passed since anything of this work was watched; none when nothing of it was.
pub fn days_since(all: &[Progress], id: &str, now: i64) -> Option<i64> {
    let last = all.iter().filter(|p| p.content_id == id).map(|p| p.last_watched).max().filter(|l| *l > 0)?;
    Some((now - last).max(0) / 86_400_000)
}

/// Puts one record in its place, replacing the older one of the same film or episode.
pub fn record(all: &mut Vec<Progress>, new: Progress) {
    all.retain(|p| !(p.content_id == new.content_id && p.season == new.season && p.episode == new.episode));
    all.push(new);
}

/// What the account and the tablet know, together: for each film or episode, whichever is newer.
pub fn joined(theirs: Vec<Progress>, ours: Vec<Progress>) -> Vec<Progress> {
    // Someone's whole history may come from elsewhere, so each is looked up and not searched for.
    let mut at: HashMap<(String, Option<i32>, Option<i32>), usize> = HashMap::new();
    let mut all: Vec<Progress> = Vec::with_capacity(theirs.len() + ours.len());
    for p in theirs.into_iter().chain(ours) {
        match at.entry((p.content_id.clone(), p.season, p.episode)) {
            std::collections::hash_map::Entry::Occupied(o) => {
                let old = &mut all[*o.get()];
                if old.last_watched < p.last_watched {
                    *old = p;
                }
            }
            std::collections::hash_map::Entry::Vacant(v) => {
                v.insert(all.len());
                all.push(p);
            }
        }
    }
    all
}

/// The newest record of each title, newest first, without what is finished for good.
pub fn recent(all: &[Progress], limit: usize) -> Vec<Progress> {
    let mut newest: HashMap<&str, &Progress> = HashMap::new();
    for p in all {
        let slot = newest.entry(&p.content_id).or_insert(p);
        if p.last_watched > slot.last_watched {
            *slot = p;
        }
    }
    let mut out: Vec<Progress> = newest
        .into_values()
        .filter(|p| if p.done() { p.season.is_some() } else { p.position > 0 })
        .cloned()
        .collect();
    out.sort_by_key(|p| std::cmp::Reverse(p.last_watched));
    out.truncate(limit);
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct Continue {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub picture: Option<String>,
    pub place: Option<(i32, i32)>,
    pub fraction: f32,
    pub minutes_left: Option<i64>,
    /// The previous episode was finished and this one has not been started.
    pub next: bool,
}

pub fn card(p: &Progress, d: &Details, now: &str) -> Option<Continue> {
    let mut place = p.season.zip(p.episode);
    let next = p.done();
    if next {
        let (s, e) = place?;
        let n = d.after(s, e, now)?;
        place = Some((n.season, n.number));
    }
    let shot = place.and_then(|at| d.episodes.iter().find(|e| (e.season, e.number) == at)).and_then(|e| e.picture.clone());
    Some(Continue {
        kind: p.content_type.clone(),
        id: p.content_id.clone(),
        name: d.title.name.clone(),
        picture: shot.or_else(|| d.title.background.clone()).or_else(|| d.title.poster.clone()),
        place,
        fraction: if next { 0.0 } else { p.fraction() },
        minutes_left: (!next && p.duration > 0).then(|| ((p.duration - p.position) / 60_000).max(1)),
        next,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(id: &str, place: Option<(i32, i32)>, pos: i64, at: i64) -> Progress {
        Progress {
            content_id: id.into(),
            content_type: if place.is_some() { "series" } else { "movie" }.into(),
            season: place.map(|p| p.0),
            episode: place.map(|p| p.1),
            position: pos,
            duration: 6_000_000,
            last_watched: at,
            ..Default::default()
        }
    }

    #[test]
    fn keeps_the_newest_and_moves_on_after_a_finished_episode() {
        let all = [
            p("film", None, 3_000_000, 5),
            p("seen", None, 5_900_000, 9),
            p("show", Some((1, 1)), 1_000_000, 1),
            p("show", Some((1, 2)), 5_990_000, 7),
            p("opened", None, 0, 8),
        ];
        let r = recent(&all, 9);
        assert_eq!(r.iter().map(|x| x.content_id.as_str()).collect::<Vec<_>>(), ["show", "film"]);
        let d = crate::details::parse(
            r#"{"meta":{"id":"show","type":"series","name":"S","background":"b","videos":[
            {"id":"a","name":"2","season":1,"episode":2},{"id":"b","name":"3","season":1,"episode":3,"thumbnail":"https://t"}]}}"#,
        )
        .unwrap();
        let c = card(&r[0], &d, "2026-01-01").unwrap();
        assert!(c.next && c.place == Some((1, 3)) && c.picture.as_deref() == Some("https://t"));
        let both = joined(vec![p("film", None, 9, 1)], vec![p("film", None, 5, 3), p("film", None, 7, 2)]);
        assert_eq!(both.iter().map(|p| p.position).collect::<Vec<_>>(), [5]);
        let c = card(&r[1], &d, "2026-01-01").unwrap();
        assert_eq!(c.minutes_left, Some(50));
        assert_eq!(c.picture.as_deref(), Some("b"));
    }
}
