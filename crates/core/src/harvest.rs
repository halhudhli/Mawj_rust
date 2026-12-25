//! «الحصاد»: what someone has watched, added up. Hours, evenings, months, the faces and lands that
//! came up most, and what was left half way.

use crate::films::{self, many, side, Films};
use crate::model::text;
use crate::net::Net;
use crate::translate::foreign;
use crate::watching::Progress;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use tokio::sync::mpsc;

/// A film or an episode that the account knows as watched.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Watched {
    pub content_id: String,
    pub content_type: String,
    pub title: String,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub watched_at: i64,
}

impl Watched {
    /// Some of them were written in seconds.
    fn at(&self) -> i64 {
        if self.watched_at < 100_000_000_000 { self.watched_at * 1000 } else { self.watched_at }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Face {
    pub film: u64,
    pub name: String,
    pub photo: Option<String>,
}

/// What is known of a work, as far as it is counted here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Facts {
    pub film: u64,
    pub name: String,
    pub year: Option<i32>,
    pub minutes: Option<i64>,
    pub genres: Vec<String>,
    pub lands: Vec<String>,
    pub cast: Vec<Face>,
    pub directors: Vec<Face>,
    pub houses: Vec<String>,
    pub poster: Option<String>,
    pub background: Option<String>,
}

/// Asked for by the id of the work; the answers come one by one.
pub fn learn(net: &Net, f: &Films, works: Vec<(String, bool)>) -> mpsc::UnboundedReceiver<(String, Option<Facts>)> {
    let (tx, rx) = mpsc::unbounded_channel();
    let gate = std::sync::Arc::new(tokio::sync::Semaphore::new(5));
    for (id, series) in works {
        let (net, f, tx, gate) = (net.clone(), f.clone(), tx.clone(), gate.clone());
        tokio::spawn(async move {
            let _turn = gate.acquire_owned().await;
            // The page was left, or another profile came.
            if tx.is_closed() {
                return;
            }
            let _ = tx.send((id.clone(), facts(&net, &f, &id, series).await.ok()));
        });
    }
    rx
}

async fn facts(net: &Net, f: &Films, id: &str, series: bool) -> Result<Facts, String> {
    let (film, series) = f.number(net, id, series).await?;
    let v = f.ask(net, &format!("{}/{film}", side(series)), &format!("&language={}&append_to_response=credits", f.language)).await?;
    let mut out = read(f, film, series, &v);
    // A name that is only known in its own script is asked for once more, in English.
    if out.cast.iter().chain(&out.directors).any(|p| foreign(&p.name)) {
        if let Ok(v) = f.ask(net, &format!("{}/{film}/credits", side(series)), "&language=en").await {
            let latin: HashMap<u64, String> = ["cast", "crew"].iter().flat_map(|k| many(&v, k)).filter_map(|p| Some((p.get("id")?.as_u64()?, text(p, "name")?))).collect();
            for p in out.cast.iter_mut().chain(&mut out.directors).filter(|p| foreign(&p.name)) {
                if let Some(n) = latin.get(&p.film).filter(|n| !foreign(n)) {
                    p.name = n.clone();
                }
            }
        }
    }
    Ok(out)
}

fn read(f: &Films, film: u64, series: bool, v: &Value) -> Facts {
    let face = |p: &Value| Some(Face { film: p.get("id")?.as_u64()?, name: text(p, "name")?, photo: f.picture(text(p, "profile_path"), "w185") });
    let credits = v.get("credits").unwrap_or(&Value::Null);
    let mut houses: Vec<String> = many(v, "networks").chain(many(v, "production_companies")).filter_map(|h| text(h, "name")).collect();
    houses.dedup();
    houses.truncate(3);
    Facts {
        film,
        name: text(v, if series { "name" } else { "title" }).map(films::tidy).filter(|n| !foreign(n)).or_else(|| text(v, if series { "original_name" } else { "original_title" })).unwrap_or_default(),
        year: text(v, if series { "first_air_date" } else { "release_date" }).and_then(|d| d.get(..4)?.parse().ok()),
        minutes: v.get("runtime").and_then(Value::as_i64).or_else(|| v.get("episode_run_time")?.as_array()?.first()?.as_i64()).filter(|m| *m > 0),
        genres: many(v, "genres").filter_map(|g| text(g, "name")).take(4).collect(),
        lands: many(v, "production_countries").filter_map(|c| text(c, "iso_3166_1").as_deref().and_then(films::land).map(String::from).or_else(|| text(c, "name"))).take(3).collect(),
        cast: many(credits, "cast").filter_map(face).take(6).collect(),
        directors: if series { many(v, "created_by").filter_map(face).take(2).collect() } else { many(credits, "crew").filter(|p| text(p, "job").as_deref() == Some("Director")).filter_map(face).take(2).collect() },
        houses,
        poster: f.picture(text(v, "poster_path"), "w342"),
        background: f.picture(text(v, "backdrop_path"), "w1280"),
    }
}

/// One film or episode, with when it was last watched and how long.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub id: String,
    pub series: bool,
    pub place: Option<(i32, i32)>,
    pub name: String,
    pub at: i64,
    /// None when only the account says so.
    pub minutes: Option<f64>,
    pub done: bool,
}

/// What this device saw and what the account knows, each thing once.
pub fn marks(progress: &[Progress], watched: &[Watched]) -> Vec<Mark> {
    let mut all: HashMap<(String, Option<(i32, i32)>), Mark> = HashMap::new();
    for p in progress.iter().filter(|p| p.position > 0 && p.last_watched > 0) {
        let place = p.season.zip(p.episode);
        let minutes = if p.done() { p.duration } else { p.position } as f64 / 60_000.0;
        all.insert((p.content_id.clone(), place), Mark { id: p.content_id.clone(), series: p.content_type != "movie", place, name: String::new(), at: p.last_watched, minutes: Some(minutes), done: p.done() });
    }
    for w in watched.iter().filter(|w| !w.content_id.is_empty()) {
        let place = w.season.zip(w.episode);
        // A whole series marked at once is told again by its episodes.
        if w.content_type != "movie" && place.is_none() {
            continue;
        }
        let m = all.entry((w.content_id.clone(), place)).or_insert_with(|| Mark { id: w.content_id.clone(), series: w.content_type != "movie", place, name: String::new(), at: w.at(), minutes: None, done: true });
        (m.name, m.done) = (w.title.clone(), true);
    }
    let mut out: Vec<Mark> = all.into_values().collect();
    out.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| (&a.id, a.place).cmp(&(&b.id, b.place))));
    out
}

/// A moment on the clock of the wall.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Local {
    pub year: i32,
    pub month: i32,
    pub day: i32,
    pub hour: i32,
    /// Days since 1970, here and not in Greenwich.
    pub days: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Harvest {
    pub works: usize,
    pub films: usize,
    pub episodes: usize,
    pub hours: f64,
    /// The work that took the most time: its id, whether a series, minutes and how many of it.
    pub top: Option<(String, bool, f64, usize)>,
    /// The nearest genre, and its part of the time in a hundred.
    pub genre: Option<(String, u32)>,
    /// The longest evening: minutes, and the day it began.
    pub evening: Option<(f64, i32, i32)>,
    /// Hours along the time: twelve months, or thirty days.
    pub tide: Vec<f64>,
    pub actors: Vec<(Face, usize)>,
    pub directors: Vec<(Face, usize)>,
    pub houses: Vec<(String, usize)>,
    pub lands: Vec<(String, usize)>,
    pub decades: Vec<(i32, usize)>,
    pub clock: [u32; 24],
    /// In a hundred, between midnight and five.
    pub night: u32,
    /// The last months in which something was watched, oldest first: month, genre.
    pub moods: Vec<(i32, String)>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Span {
    All,
    Month,
    Year,
}

fn tally<T: PartialEq + Clone>(all: impl Iterator<Item = T>) -> Vec<(T, usize)> {
    let mut out: Vec<(T, usize)> = Vec::new();
    for x in all {
        match out.iter_mut().find(|o| o.0 == x) {
            Some(o) => o.1 += 1,
            None => out.push((x, 1)),
        }
    }
    out.sort_by_key(|o| std::cmp::Reverse(o.1));
    out
}

pub fn gather(marks: &[Mark], known: &HashMap<String, Facts>, span: Span, now: i64, local: &dyn Fn(i64) -> Local) -> Harvest {
    let today = local(now);
    let inside = |l: &Local| match span {
        Span::All => true,
        Span::Month => today.days - l.days < 30,
        Span::Year => l.year == today.year,
    };
    let list: Vec<(&Mark, Local, f64)> = marks
        .iter()
        .map(|m| (m, local(m.at)))
        .filter(|(m, l)| inside(l) && (m.at > 0 || span == Span::All))
        .map(|(m, l)| {
            let usual = known.get(&m.id).and_then(|f| f.minutes).unwrap_or(if m.series { 45 } else { 110 });
            (m, l, m.minutes.unwrap_or(usual as f64))
        })
        .collect();
    let mut h = Harvest { hours: list.iter().map(|m| m.2).sum::<f64>() / 60.0, ..Default::default() };
    // Every work once, with its time and its parts.
    let mut works: Vec<(&str, bool, f64, usize)> = Vec::new();
    for (m, _, minutes) in &list {
        match works.iter_mut().find(|w| w.0 == m.id) {
            Some(w) => (w.2, w.3) = (w.2 + minutes, w.3 + 1),
            None => works.push((&m.id, m.series, *minutes, 1)),
        }
    }
    h.works = works.len();
    h.films = list.iter().filter(|m| !m.0.series && m.0.done).count();
    h.episodes = list.iter().filter(|m| m.0.series && m.0.done).count();
    h.top = works.iter().max_by(|a, b| a.2.total_cmp(&b.2)).map(|w| (w.0.to_string(), w.1, w.2, w.3));
    let facts: Vec<(&Facts, f64)> = works.iter().filter_map(|w| Some((known.get(w.0)?, w.2))).collect();
    let mut genres: Vec<(&str, f64)> = Vec::new();
    for (f, minutes) in &facts {
        for g in &f.genres {
            match genres.iter_mut().find(|x| x.0 == g) {
                Some(x) => x.1 += minutes,
                None => genres.push((g, *minutes)),
            }
        }
    }
    let told: f64 = facts.iter().filter(|f| !f.0.genres.is_empty()).map(|f| f.1).sum();
    h.genre = genres.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|g| (g.0.to_string(), (g.1 * 100.0 / told.max(1.0)).round() as u32));
    // Only what was seen here tells the hour: an account marks whole seasons in one moment.
    let mut evenings: HashMap<i64, (f64, i64)> = HashMap::new();
    for (m, l, minutes) in list.iter().filter(|m| m.0.minutes.is_some()) {
        h.clock[l.hour.clamp(0, 23) as usize] += 1;
        // What ends after midnight belongs to the evening before.
        let e = evenings.entry(if l.hour < 6 { l.days - 1 } else { l.days }).or_insert((0.0, m.at));
        *e = (e.0 + minutes, e.1.min(m.at));
    }
    h.evening = evenings.into_iter().max_by(|a, b| a.1 .0.total_cmp(&b.1 .0).then(a.0.cmp(&b.0))).filter(|e| e.1 .0 >= 60.0).map(|(day, (minutes, at))| {
        let l = local(at);
        let l = if l.days != day { local(at - 7 * 3_600_000) } else { l };
        (minutes, l.day, l.month)
    });
    let marked: u32 = h.clock.iter().sum();
    h.night = h.clock[..5].iter().sum::<u32>() * 100 / marked.max(1);
    let months = |l: &Local| l.year * 12 + l.month;
    let many_points = if span == Span::Month { 30 } else { 12 };
    h.tide = vec![0.0; many_points];
    for (m, l, minutes) in &list {
        let back = if span == Span::Month { today.days - l.days } else { i64::from(months(&today) - months(l)) };
        if m.at > 0 && (0..many_points as i64).contains(&back) {
            h.tide[many_points - 1 - back as usize] += minutes / 60.0;
        }
    }
    if span == Span::Year {
        // From January, and not from the same month of the last year.
        h.tide.drain(..12 - today.month.clamp(1, 12) as usize);
    }
    h.actors = people(facts.iter().flat_map(|f| f.0.cast.iter().take(4)));
    h.directors = people(facts.iter().flat_map(|f| f.0.directors.iter()));
    h.houses = tally(facts.iter().flat_map(|f| f.0.houses.iter().cloned()));
    h.lands = tally(facts.iter().flat_map(|f| f.0.lands.iter().cloned()));
    h.decades = tally(facts.iter().filter_map(|f| Some(f.0.year? / 10 * 10)));
    h.decades.sort();
    let mut by_month: Vec<(i32, i32, Vec<&str>)> = Vec::new();
    for (m, l, _) in list.iter().filter(|m| m.0.at > 0) {
        let Some(f) = known.get(&m.id) else { continue };
        let at = months(l);
        let slot = match by_month.iter().position(|x| x.0 == at) {
            Some(i) => i,
            None => {
                by_month.push((at, l.month, Vec::new()));
                by_month.len() - 1
            }
        };
        by_month[slot].2.extend(f.genres.iter().map(String::as_str));
    }
    by_month.sort_by_key(|m| m.0);
    h.moods = by_month.into_iter().rev().filter_map(|(_, month, g)| Some((month, tally(g.into_iter()).first()?.0.to_string()))).take(6).collect();
    h.moods.reverse();
    h
}

fn people<'a>(all: impl Iterator<Item = &'a Face>) -> Vec<(Face, usize)> {
    let mut out: Vec<(Face, usize)> = Vec::new();
    for p in all {
        match out.iter_mut().find(|o| o.0.film == p.film) {
            Some(o) => o.1 += 1,
            None => out.push((p.clone(), 1)),
        }
    }
    out.sort_by_key(|o| std::cmp::Reverse(o.1));
    out
}

/// A name for the taste, in two parts: what it is about, and how it is watched.
pub fn taste(h: &Harvest) -> Option<String> {
    let g = h.genre.as_ref()?.0.as_str();
    let has = |w: &[&str]| w.iter().any(|w| g.contains(w));
    let about = if has(&["رعب"]) {
        "ليالي الرعب"
    } else if has(&["جريمة", "غموض"]) {
        "دروب الغموض"
    } else if has(&["كوميد"]) {
        "موجة ضحك"
    } else if has(&["رسوم", "أنمي", "متحركة"]) {
        "عوالم مرسومة"
    } else if has(&["خيال", "فانتازيا"]) {
        "عوالم الخيال"
    } else if has(&["حركة", "مغامر", "إثارة"]) {
        "إيقاع الإثارة"
    } else if has(&["دراما"]) {
        "بحر الدراما"
    } else if has(&["وثائقي"]) {
        "دفتر المعرفة"
    } else {
        "شاشة بلا حدود"
    };
    let how = if h.night >= 25 {
        "بعد منتصف الليل"
    } else if h.lands.len() >= 12 {
        "من حول العالم"
    } else if h.episodes > h.films * 6 {
        "حلقة بعد حلقة"
    } else if h.films * 2 > h.episodes {
        "في صالة السينما"
    } else {
        "بذوق متوازن"
    };
    Some(format!("{about}، {how}"))
}

/// Works that were begun and left for two weeks or more, the latest first: how far, and how many days ago.
pub fn left(progress: &[Progress], watched: &[Watched], now: i64) -> Vec<(String, bool, f32, i64)> {
    let mut newest: HashMap<&str, &Progress> = HashMap::new();
    for p in progress {
        let slot = newest.entry(&p.content_id).or_insert(p);
        if p.last_watched > slot.last_watched {
            *slot = p;
        }
    }
    let mut out: Vec<(&Progress, i64)> = newest
        .into_values()
        .filter(|p| !p.done() && p.fraction() > 0.02 && !watched.iter().any(|w| w.content_id == p.content_id && w.season == p.season && w.episode == p.episode))
        .map(|p| (p, (now - p.last_watched) / 86_400_000))
        .filter(|p| p.1 >= 14 && p.0.last_watched > 0)
        .collect();
    out.sort_by_key(|p| p.1);
    out.into_iter().map(|(p, days)| (p.content_id.clone(), p.content_type != "movie", p.fraction(), days)).collect()
}

/// What the month holds, in words, for the companion to tell it.
pub fn told(marks: &[Mark], known: &HashMap<String, Facts>, since: i64) -> String {
    let name = |m: &Mark| known.get(&m.id).map(|f| f.name.clone()).filter(|n| !n.is_empty()).or(Some(m.name.clone()).filter(|n| !n.is_empty()));
    let list = || marks.iter().filter(|m| m.at >= since);
    let films: Vec<String> = list().filter(|m| !m.series && m.done).filter_map(name).take(60).collect();
    let shows = tally(list().filter(|m| m.series && m.done).filter_map(name));
    let begun: Vec<String> = tally(list().filter(|m| !m.done).filter_map(name)).into_iter().map(|x| x.0).filter(|n| !shows.iter().any(|s| s.0 == *n)).take(30).collect();
    let or = |s: String| if s.is_empty() { "لا يوجد".to_string() } else { s };
    format!(
        "الأفلام المكتملة: {}\nالمسلسلات وعدد حلقاتها المكتملة: {}\nما بدأ ولم يكتمل: {}",
        or(films.join("، ")),
        or(shows.iter().take(40).map(|(n, c)| format!("{n} ({c})")).collect::<Vec<_>>().join("، ")),
        or(begun.join("، "))
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const DAY: i64 = 86_400_000;

    fn local(ms: i64) -> Local {
        let days = ms.div_euclid(DAY);
        // Months of thirty days are enough here.
        Local { year: 2000 + (days / 360) as i32, month: (days % 360 / 30 + 1) as i32, day: (days % 30 + 1) as i32, hour: (ms.rem_euclid(DAY) / 3_600_000) as i32, days }
    }

    fn p(id: &str, kind: &str, place: Option<(i32, i32)>, minutes: i64, of: i64, at: i64) -> Progress {
        Progress { content_id: id.into(), content_type: kind.into(), season: place.map(|x| x.0), episode: place.map(|x| x.1), position: minutes * 60_000, duration: of * 60_000, last_watched: at, ..Default::default() }
    }

    #[test]
    fn adds_up() {
        let now = 100 * DAY + 20 * 3_600_000;
        let progress = [
            p("a", "movie", None, 100, 100, now),
            p("s", "series", Some((1, 1)), 50, 50, now - 40 * DAY),
            // After midnight, so of the same evening as the one before it.
            p("s", "series", Some((1, 2)), 50, 50, now - 40 * DAY + 5 * 3_600_000),
            p("b", "movie", None, 20, 100, now - 20 * DAY),
        ];
        let watched = [Watched { content_id: "s".into(), content_type: "series".into(), title: "S".into(), season: Some(1), episode: Some(3), watched_at: (now - 41 * DAY) / 1000 }, Watched { content_id: "a".into(), content_type: "movie".into(), watched_at: 5, title: "A".into(), ..Default::default() }];
        let all = marks(&progress, &watched);
        assert_eq!(all.len(), 5);
        let face = |film| Face { film, name: format!("N{film}"), photo: None };
        let known = HashMap::from([
            ("a".to_string(), Facts { name: "ألف".into(), genres: vec!["دراما".into()], lands: vec!["كندا".into()], year: Some(1994), cast: vec![face(1), face(2)], ..Default::default() }),
            ("s".to_string(), Facts { name: "سين".into(), minutes: Some(40), genres: vec!["جريمة".into()], year: Some(1999), cast: vec![face(2)], ..Default::default() }),
        ]);
        let h = gather(&all, &known, Span::All, now, &local);
        assert_eq!((h.works, h.films, h.episodes), (3, 1, 3));
        assert_eq!((h.hours * 60.0).round(), 260.0);
        assert_eq!(h.top.as_ref().unwrap().0, "s");
        assert_eq!(h.genre, Some(("جريمة".into(), 58)));
        assert_eq!(h.evening.map(|e| e.0), Some(100.0));
        assert_eq!((h.actors[0].0.film, h.actors[0].1), (2, 2));
        assert_eq!(h.decades, [(1990, 2)]);
        assert_eq!(h.tide.len(), 12);
        assert!((h.tide.iter().sum::<f64>() - h.hours).abs() < 0.01);
        let m = gather(&all, &known, Span::Month, now, &local);
        assert_eq!((m.works, m.tide.len()), (2, 30));
        assert_eq!(m.tide[29], 100.0 / 60.0);
        assert_eq!(taste(&h).unwrap(), "دروب الغموض، بعد منتصف الليل");
        assert_eq!(left(&progress, &watched, now), [("b".to_string(), false, 0.2, 20)]);
        assert!(told(&all, &known, now - 60 * DAY).contains("سين (3)"));
        assert_eq!(gather(&[], &known, Span::Year, now, &local).works, 0);
    }
}
