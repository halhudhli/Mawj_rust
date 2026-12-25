//! Everything the title page shows: the story, the people, the seasons and their episodes.

use crate::addon::{encode, Manifest, DEFAULT_ADDONS};
use crate::cache::DiskCache;
use crate::model::{text, Title};
use crate::net::Net;
use crate::translate::foreign;
use serde_json::Value;
use std::collections::HashSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Person {
    pub name: String,
    pub role: Option<String>,
    pub photo: Option<String>,
    /// The number TMDB knows them by.
    #[serde(default)]
    pub film: Option<u64>,
    /// One of those who made the work, not of those who play in it.
    #[serde(default)]
    pub maker: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Episode {
    pub id: String,
    pub season: i32,
    pub number: i32,
    pub title: String,
    pub picture: Option<String>,
    /// ISO date and time, as add-ons send it.
    pub released: Option<String>,
    pub overview: Option<String>,
    pub rating: Option<f32>,
    pub minutes: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub title: Title,
    pub age: Option<String>,
    pub country: Option<String>,
    pub directors: Vec<String>,
    pub cast: Vec<Person>,
    /// In viewing order; season 0 holds the specials and comes last.
    pub episodes: Vec<Episode>,
    /// The numbers IMDb and TMDB know it by.
    pub imdb: Option<String>,
    pub film: Option<u64>,
    /// Its name in Arabic, where it has one.
    pub arabic: Option<String>,
    pub facts: Vec<(String, String)>,
}

impl Details {
    pub fn seasons(&self) -> Vec<i32> {
        let mut out: Vec<i32> = Vec::new();
        for e in &self.episodes {
            if !out.contains(&e.season) {
                out.push(e.season);
            }
        }
        out
    }

    /// The episode to watch after this one, if it has already been released.
    pub fn after(&self, season: i32, number: i32, now: &str) -> Option<&Episode> {
        self.episodes
            .iter()
            .filter(|e| e.season > 0)
            .find(|e| (e.season, e.number) > (season, number))
            .filter(|e| e.is_out(now))
    }
}

impl Episode {
    pub fn is_out(&self, now: &str) -> bool {
        self.released.as_deref().is_none_or(|r| r.get(..10) <= now.get(..10))
    }
}

/// Names arrive as a list, a list of objects or one line with commas.
fn names(v: Option<&Value>) -> Vec<Person> {
    match v {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|e| match e {
                Value::Object(_) => Some(Person {
                    name: text(e, "name")?,
                    role: text(e, "character"),
                    photo: text(e, "photo").filter(|p| p.starts_with("http")),
                    ..Default::default()
                }),
                Value::String(s) if !s.trim().is_empty() => Some(Person { name: s.trim().into(), ..Default::default() }),
                _ => None,
            })
            .collect(),
        Some(Value::String(s)) => s
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "N/A")
            .map(|s| Person { name: s.into(), ..Default::default() })
            .collect(),
        _ => Vec::new(),
    }
}

fn merged(lists: [Vec<Person>; 3]) -> Vec<Person> {
    let mut out: Vec<Person> = Vec::new();
    for p in lists.into_iter().flatten() {
        match out.iter_mut().find(|o| o.name.eq_ignore_ascii_case(&p.name)) {
            Some(o) => {
                o.role = o.role.take().or(p.role);
                o.photo = o.photo.take().or(p.photo);
            }
            None => out.push(p),
        }
    }
    out
}

fn linked(meta: &Value, wanted: &[&str]) -> Vec<Person> {
    let Some(links) = meta.get("links").and_then(Value::as_array) else { return Vec::new() };
    links
        .iter()
        .filter(|l| text(l, "category").is_some_and(|c| wanted.contains(&c.to_lowercase().as_str())))
        .filter_map(|l| Some(Person { name: text(l, "name")?, ..Default::default() }))
        .collect()
}

fn whole(v: &Value, key: &str) -> Option<i32> {
    match v.get(key)? {
        Value::Number(n) => n.as_i64().and_then(|n| i32::try_from(n).ok()),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

pub fn parse(body: &str) -> Result<Details, String> {
    let root: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let meta = root.get("meta").or_else(|| root.get("data").and_then(|d| d.get("meta"))).unwrap_or(&root);
    let title = Title::from_json(meta).ok_or("no title in the answer")?;
    let extra = meta.get("app_extras").cloned().unwrap_or(Value::Null);
    let mut seen = HashSet::new();
    let mut episodes: Vec<Episode> = meta
        .get("videos")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| {
            Some(Episode {
                id: text(v, "id")?,
                title: text(v, "title").or_else(|| text(v, "name"))?,
                season: whole(v, "season")?,
                number: whole(v, "episode").or_else(|| whole(v, "number"))?,
                picture: text(v, "thumbnail").filter(|p| p.starts_with("http")),
                released: text(v, "released").or_else(|| text(v, "firstAired")),
                overview: text(v, "overview").or_else(|| text(v, "description")),
                rating: text(v, "rating").and_then(|r| r.parse().ok()).filter(|r| *r > 0.0),
                minutes: None,
            })
        })
        .filter(|e| seen.insert((e.season, e.number)))
        .collect();
    episodes.sort_by_key(|e| (e.season <= 0, e.season, e.number));
    Ok(Details {
        age: text(meta, "ageRating").or_else(|| text(&extra, "certificationLocal")).or_else(|| text(&extra, "certification")),
        country: text(meta, "country"),
        directors: merged([names(meta.get("director")), names(extra.get("directors")), linked(meta, &["director", "directors"])])
            .into_iter()
            .map(|p| p.name)
            .collect(),
        cast: merged([names(extra.get("cast")), names(meta.get("cast")), linked(meta, &["cast", "actor", "actors"])]),
        imdb: Some(title.id.clone()).filter(|i| i.starts_with("tt")).or_else(|| text(meta, "imdb_id")).filter(|i| i.starts_with("tt")),
        film: crate::films::own_number(&title.id).or_else(|| text(meta, "moviedb_id").and_then(|n| n.parse().ok())),
        title,
        episodes,
        ..Default::default()
    })
}

/// Asks the add-ons that describe this title, one after another, until one answers. A copy newer
/// than `max_age` is used as it is; an old one still serves when nothing answers.
pub async fn fetch(net: &Net, disk: &DiskCache, addons: &[Manifest], kind: &str, id: &str, max_age: Duration) -> Result<Details, String> {
    let key = format!("details:{kind}:{id}");
    let kept = |age| disk.get_newer(&key, age).and_then(|b| String::from_utf8(b).ok()).and_then(|b| parse(&b).ok());
    if let Some(d) = kept(max_age) {
        return Ok(d);
    }
    let mut places: Vec<String> = addons.iter().filter(|m| m.describes(kind, id)).map(|m| m.address("meta", kind, id)).collect();
    if id.starts_with("tt") {
        let known = format!("{}/meta/{}/{}.json", DEFAULT_ADDONS[0].trim_end_matches("/manifest.json"), encode(kind), encode(id));
        if !places.contains(&known) {
            places.push(known);
        }
    }
    let mut why = "لا توجد إضافة تعرّف بهذا العمل".to_string();
    for (i, place) in places.iter().enumerate() {
        match net.text(place).await {
            Ok(body) => match parse(&body) {
                Ok(d) => {
                    if let Some((better, body)) = readable(net, &d, &body, kind, &places[i + 1..]).await {
                        disk.put(&key, body.as_bytes());
                        return Ok(better);
                    }
                    disk.put(&key, body.as_bytes());
                    return Ok(d);
                }
                Err(e) => why = e,
            },
            Err(e) => why = e,
        }
    }
    kept(Duration::MAX).ok_or(why)
}

/// A story in a script the owner does not read may be told in Arabic or English by another add-on.
/// Gives back the page with those words put in, and its body to keep.
async fn readable(net: &Net, d: &Details, body: &str, kind: &str, others: &[String]) -> Option<(Details, String)> {
    let strange = |d: &Details| (foreign(&d.title.name), d.title.description.as_deref().is_some_and(foreign));
    let (mut name, mut about) = strange(d);
    if !name && !about {
        return None;
    }
    let mut root: Value = serde_json::from_str(body).ok()?;
    let at = ["/meta", "/data/meta"].into_iter().find(|p| root.pointer(p).is_some()).unwrap_or("");
    let mut others = others.to_vec();
    if let Some(id) = root.pointer(at).and_then(|m| text(m, "imdb_id")).filter(|i| i.starts_with("tt")) {
        let known = format!("{}/meta/{}/{}.json", DEFAULT_ADDONS[0].trim_end_matches("/manifest.json"), encode(kind), encode(&id));
        if !others.contains(&known) {
            others.push(known);
        }
    }
    let mut found = false;
    for place in others.iter().take(3) {
        let Ok(Ok(o)) = tokio::time::timeout(Duration::from_secs(5), net.text(place)).await.unwrap_or(Err(String::new())).map(|b| parse(&b)) else { continue };
        let meta = root.pointer_mut(at)?;
        let (n, a) = strange(&o);
        if name && !n {
            meta["name"] = o.title.name.into();
            (name, found) = (false, true);
        }
        if let (true, false, Some(t)) = (about, a, o.title.description) {
            meta["description"] = t.into();
            (about, found) = (false, true);
        }
        if !name && !about {
            break;
        }
    }
    let body = found.then(|| root.to_string())?;
    Some((parse(&body).ok()?, body))
}

/// Today as 2026-12-22 (UTC).
pub fn today() -> String {
    day_of(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() / 86_400).unwrap_or(0) as i64)
}

/// The day so many days after the first of 1970.
pub fn day_of(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOW: &str = r#"{"meta":{"id":"tt1","type":"series","name":"S","cast":["A","B"],"director":"D, E",
      "app_extras":{"cast":[{"name":"a","character":"Hero","photo":"https://x/a.jpg"}],"certification":"16+"},
      "videos":[{"id":"tt1:0:1","name":"Special","season":0,"number":1},
        {"id":"tt1:2:1","name":"Later","season":2,"number":1,"released":"2999-01-01T00:00:00.000Z"},
        {"id":"tt1:1:2","name":"Two","season":1,"episode":2,"rating":"0"},
        {"id":"tt1:1:1","title":"One","season":"1","episode":1,"rating":8.4,"released":"2020-01-01T00:00:00.000Z"},
        {"id":"x","name":"no place"}]}}"#;

    #[test]
    fn reads_a_series() {
        let d = parse(SHOW).unwrap();
        assert_eq!(d.seasons(), [1, 2, 0]);
        assert_eq!(d.episodes[0].title, "One");
        assert_eq!(d.episodes[0].rating, Some(8.4));
        assert_eq!(d.episodes[1].rating, None);
        assert_eq!(d.cast.len(), 2);
        assert_eq!(d.cast[0].role.as_deref(), Some("Hero"));
        assert_eq!(d.directors, ["D", "E"]);
        assert_eq!(d.age.as_deref(), Some("16+"));
        let now = today();
        assert_eq!(d.after(1, 1, &now).map(|e| e.number), Some(2));
        assert_eq!(d.after(1, 2, &now), None);
        assert!(now.as_str() > "2026-01-01" && now.len() == 10);
    }
}
