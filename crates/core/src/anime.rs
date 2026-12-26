//! «الأنمي»: the seasons as AniList knows them, when each episode comes, and what the rest of the app calls a work.

use crate::cache::DiskCache;
use crate::films::{kept, many, Films};
use crate::model::{text, Title};
use crate::net::{Body, Net};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

pub const ANILIST: &str = "https://graphql.anilist.co";
const ARM: &str = "https://arm.haglund.dev/api/v2";
const KEEP: Duration = Duration::from_secs(6 * 3600);

/// What the pages of anime are made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shelf {
    Now,
    Next,
    Rising,
    Loved,
    Best,
    Films,
}

pub const SHELVES: &[(Shelf, &str)] = &[(Shelf::Now, "هذا الموسم"), (Shelf::Next, "الموسم القادم"), (Shelf::Rising, "الرائج"), (Shelf::Loved, "الأكثر شعبية"), (Shelf::Best, "الأعلى تقييماً"), (Shelf::Films, "أفلام أنمي")];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Anime {
    pub id: u64,
    pub film: bool,
    pub name: String,
    /// As it is written in Japan, in Latin letters.
    pub other: String,
    pub poster: Option<String>,
    pub banner: Option<String>,
    pub about: Option<String>,
    pub score: Option<f32>,
    pub year: Option<i64>,
    pub genres: Vec<String>,
    pub episodes: Option<i64>,
    /// When the next episode comes, in seconds, and its number.
    pub next: Option<(i64, i64)>,
}

impl Anime {
    pub fn title(&self) -> Title {
        Title {
            id: format!("anilist:{}", self.id),
            kind: if self.film { "movie" } else { "series" }.into(),
            name: self.name.clone(),
            poster: self.poster.clone(),
            background: self.banner.clone().or(self.poster.clone()),
            description: self.about.clone(),
            year: self.year.map(|y| y.to_string()),
            rating: self.score.map(|s| format!("{s:.1}")),
            genres: self.genres.clone(),
            ..Default::default()
        }
    }
}

const FIELDS: &str = "id format episodes averageScore genres title { romaji english } startDate { year } coverImage { extraLarge large } bannerImage description(asHtml: false) nextAiringEpisode { airingAt episode }";

pub fn read(m: &Value) -> Option<Anime> {
    let title = m.get("title")?;
    let other = text(title, "romaji").unwrap_or_default();
    let cover = m.get("coverImage").unwrap_or(&Value::Null);
    let next = m.get("nextAiringEpisode").and_then(|n| Some((n.get("airingAt")?.as_i64()?, n.get("episode")?.as_i64()?)));
    Some(Anime {
        id: m.get("id")?.as_u64()?,
        film: text(m, "format").as_deref() == Some("MOVIE"),
        name: text(title, "english").or_else(|| Some(other.clone()).filter(|o| !o.is_empty()))?,
        other,
        poster: text(cover, "extraLarge").or_else(|| text(cover, "large")),
        banner: text(m, "bannerImage"),
        about: text(m, "description").map(|d| plain(&d)),
        score: m.get("averageScore").and_then(Value::as_f64).map(|s| s as f32 / 10.0),
        year: m.get("startDate").and_then(|d| d.get("year")?.as_i64()),
        genres: m.get("genres").and_then(Value::as_array).into_iter().flatten().filter_map(|g| g.as_str().map(String::from)).collect(),
        episodes: m.get("episodes").and_then(Value::as_i64),
        next,
    })
}

fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The season of a month, and the year it counts for.
pub fn season(year: i64, month: i64, later: i64) -> (&'static str, i64) {
    let at = (month - 1) / 3 + later;
    (["WINTER", "SPRING", "SUMMER", "FALL"][at.rem_euclid(4) as usize], year + at.div_euclid(4))
}

pub async fn ask(net: &Net, pass: Option<&str>, query: &str, with: Value) -> Result<Value, String> {
    let bearer = pass.map(|p| format!("Bearer {p}")).unwrap_or_default();
    let mut headers = vec![("accept", "application/json")];
    if pass.is_some() {
        headers.push(("authorization", bearer.as_str()));
    }
    let base = std::env::var("MAWJ_ANILIST").unwrap_or(ANILIST.into());
    let (status, v) = net.talk("POST", &base, &headers, Body::Json(&json!({ "query": query, "variables": with }))).await?;
    match v.get("data").filter(|d| !d.is_null()) {
        Some(d) => Ok(d.clone()),
        None => Err(v.pointer("/errors/0/message").and_then(Value::as_str).map_or(format!("HTTP {status}"), String::from)),
    }
}

/// One page of a shelf, and whether another follows.
pub async fn shelf(net: &Net, disk: &DiskCache, which: Shelf, page: u32) -> Result<(Vec<Anime>, bool), String> {
    let today = crate::details::today();
    let (y, m) = (today[..4].parse().unwrap_or(2026), today[5..7].parse().unwrap_or(1));
    let of = |later| {
        let (s, y) = season(y, m, later);
        format!("season: {s}, seasonYear: {y}, format_in: [TV, TV_SHORT, ONA, MOVIE], sort: [POPULARITY_DESC]")
    };
    let choice = match which {
        Shelf::Now => of(0),
        Shelf::Next => of(1),
        Shelf::Rising => "sort: [TRENDING_DESC]".into(),
        Shelf::Loved => "sort: [POPULARITY_DESC]".into(),
        Shelf::Best => "sort: [SCORE_DESC]".into(),
        Shelf::Films => "format: MOVIE, sort: [POPULARITY_DESC]".into(),
    };
    kept(disk, &format!("anime:1:{choice}:{page}"), KEEP, async {
        let v = ask(net, None, &format!("query {{ Page(page: {page}, perPage: 48) {{ pageInfo {{ hasNextPage }} media(type: ANIME, isAdult: false, {choice}) {{ {FIELDS} }} }} }}"), json!({})).await?;
        let p = v.get("Page").ok_or("إجابة غير مفهومة")?;
        Ok((many(p, "media").filter_map(read).collect(), p.pointer("/pageInfo/hasNextPage").and_then(Value::as_bool).unwrap_or(false)))
    })
    .await
}

/// Season marks that other places do not write.
fn bare(name: &str) -> String {
    let low = name.to_lowercase();
    let cut = [" season ", " part ", " cour ", " 2nd ", " 3rd ", " 4th ", " final season", " the final"].iter().filter_map(|w| low.find(w)).min().unwrap_or(name.len());
    let name = name.get(..cut).unwrap_or(name).trim().trim_end_matches(':');
    name.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ' || "IVX".contains(c) && name.len() > 6).trim().to_string()
}

/// The number the rest of the app knows it by: first from a table of numbers, then by its name.
pub async fn known(net: &Net, films: Option<&Films>, a: &Title, other: &str) -> Option<Title> {
    let id = a.id.strip_prefix("anilist:")?;
    let series = a.kind != "movie";
    let said = |id: String| Title { id, ..a.clone() };
    if let Ok((200, v)) = net.talk("GET", &format!("{ARM}/ids?source=anilist&id={id}&include=imdb,themoviedb"), &[], Body::None).await {
        if let Some(i) = text(&v, "imdb").filter(|i| i.starts_with("tt")) {
            return Some(said(i));
        }
        if let Some(n) = v.get("themoviedb").and_then(Value::as_u64) {
            return Some(said(format!("tmdb:{n}")));
        }
    }
    let f = films?;
    for name in [a.name.clone(), other.to_string(), bare(&a.name), bare(other)] {
        if name.is_empty() {
            continue;
        }
        if let Some(n) = f.find(net, &name, a.year.as_deref(), series, true).await {
            return Some(said(format!("tmdb:{n}")));
        }
    }
    None
}

impl Films {
    /// The number of a work by its name; `drawn` asks for animation only.
    pub async fn find(&self, net: &Net, name: &str, year: Option<&str>, series: bool, drawn: bool) -> Option<u64> {
        let v = self.ask(net, &format!("search/{}", crate::films::side(series)), &format!("&language=en&query={}", crate::addon::encode(name))).await.ok()?;
        let fits = |r: &&Value| !drawn || r.get("genre_ids").and_then(Value::as_array).is_some_and(|g| g.iter().any(|x| x.as_u64() == Some(16)));
        let same = |r: &&Value| year.is_some_and(|y| text(r, "release_date").or_else(|| text(r, "first_air_date")).is_some_and(|d| d.starts_with(y)));
        let all: Vec<&Value> = many(&v, "results").filter(fits).collect();
        all.iter().find(|r| same(r)).or(all.first()).and_then(|r| r.get("id")?.as_u64())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seasons_and_names() {
        assert_eq!((season(2026, 12, 0), season(2026, 12, 1), season(2026, 1, 0)), (("FALL", 2026), ("WINTER", 2027), ("WINTER", 2026)));
        assert_eq!(bare("Jujutsu Kaisen Season 3"), "Jujutsu Kaisen");
        assert_eq!(bare("Mob Psycho 100 III"), "Mob Psycho");
        assert_eq!(bare("Attack on Titan Final Season Part 2"), "Attack on Titan");
        let a = read(&json!({"id":5,"format":"TV","averageScore":84,"title":{"romaji":"Umi","english":null},"coverImage":{"large":"https://p"},"description":"<b>Sea</b><br>\n story","nextAiringEpisode":{"airingAt":99,"episode":4}})).unwrap();
        assert_eq!((a.name.as_str(), a.score, a.next, a.about.as_deref()), ("Umi", Some(8.4), Some((99, 4)), Some("Sea story")));
        assert_eq!(a.title().id, "anilist:5");
    }
}
