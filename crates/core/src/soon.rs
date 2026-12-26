//! «قريباً»: what comes and when — the next episodes of what is followed, all that is shown these days,
//! films on their way to cinemas and to homes, and anime at its hour.

use crate::anime;
use crate::cache::DiskCache;
use crate::films::{kept, many, own_number, side, Films};
use crate::model::{text, Title};
use crate::net::{Body, Net};
use crate::when;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

const KEEP: Duration = Duration::from_secs(5 * 3600);
/// How many days the open schedule reaches.
pub const DAYS: i64 = 14;

/// Something that comes on a day, and at an hour when that is known.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Coming {
    pub title: Title,
    pub place: Option<(i32, i32)>,
    /// Days after the first of 1970, where the owner is.
    pub day: i64,
    /// Seconds after the first of 1970.
    pub at: Option<i64>,
    /// «في السينما», «على المنصات», or nothing.
    pub note: String,
    pub anime: bool,
    pub followed: bool,
}

impl Coming {
    pub fn line(&self) -> String {
        match self.place {
            Some((s, e)) if s > 0 => format!("م{s} ح{e}"),
            Some((_, e)) => format!("ح{e}"),
            None => self.note.clone(),
        }
    }
}

/// Productions the owner left out of the open schedule.
fn left_out(land: Option<&str>, tongue: Option<&str>) -> bool {
    const LANDS: &[&str] = &["CN", "TW", "HK", "MO", "IN", "SA", "AE", "EG", "KW", "QA", "BH", "OM", "JO", "LB", "SY", "IQ", "MA", "DZ", "TN", "LY", "SD", "YE", "PS", "MR"];
    const TONGUES: &[&str] = &["zh", "cn", "chinese", "mandarin", "cantonese", "hi", "hindi", "ta", "tamil", "te", "telugu", "ml", "malayalam", "kn", "kannada", "bn", "bengali", "mr", "marathi", "pa", "punjabi", "gu", "gujarati", "ar", "arabic"];
    land.is_some_and(|l| LANDS.contains(&l.to_uppercase().as_str())) || tongue.is_some_and(|t| TONGUES.contains(&t.to_lowercase().as_str()))
}

/// The next part of each of these works; `away` is how far the owner's clock is from Greenwich, in seconds.
pub async fn followed(net: &Net, disk: &DiskCache, f: &Films, works: Vec<Title>, today: i64) -> Vec<Coming> {
    let gate = Arc::new(tokio::sync::Semaphore::new(6));
    let asked: Vec<_> = works
        .into_iter()
        .map(|t| {
            let (net, disk, f, gate) = (net.clone(), disk.clone(), f.clone(), gate.clone());
            tokio::spawn(async move {
                let _turn = gate.acquire().await;
                next(&net, &disk, &f, t).await
            })
        })
        .collect();
    let mut out = Vec::new();
    for a in asked {
        if let Ok(Some(c)) = a.await {
            if c.day >= today {
                out.push(c);
            }
        }
    }
    sorted(out)
}

async fn next(net: &Net, disk: &DiskCache, f: &Films, t: Title) -> Option<Coming> {
    let series = t.kind != "movie";
    let key = format!("next:1:{}:{}", series, t.id);
    let found: (Option<(String, i32, i32)>, Option<String>) = kept(disk, &key, KEEP, async {
        let n = match own_number(&t.id) {
            Some(n) => n,
            None => f.number(net, &t.id, series).await?.0,
        };
        let v = f.ask(net, &format!("{}/{n}", side(series)), "").await?;
        let next = v.get("next_episode_to_air").and_then(|n| Some((text(n, "air_date")?, n.get("season_number")?.as_i64()? as i32, n.get("episode_number")?.as_i64()? as i32)));
        Ok((next, text(&v, "release_date")))
    })
    .await
    .ok()?;
    let mut c = Coming { title: t, followed: true, ..Default::default() };
    if series {
        let (day, s, e) = found.0?;
        (c.day, c.place) = (when::day(&day)?, Some((s, e)));
    } else {
        (c.day, c.note) = (when::day(&found.1?)?, "عرض الفيلم".into());
    }
    Some(c)
}

pub fn sorted(mut all: Vec<Coming>) -> Vec<Coming> {
    all.sort_by_key(|c| (c.at.map_or(c.day, |a| a.div_euclid(86_400).max(c.day)), c.at.unwrap_or(i64::MAX)));
    all
}

fn plain_name(n: &str) -> String {
    n.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// One of a work, though several places tell of it: the first to tell wins, and what it lacks is filled in.
pub fn joined(all: Vec<Coming>) -> Vec<Coming> {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<Coming> = Vec::new();
    for c in all {
        let names = [format!("{}:{}", c.title.kind, c.title.id), format!("{}:{}", c.title.kind, plain_name(&c.title.name))];
        match names.iter().find_map(|n| at.get(n)).copied() {
            Some(i) => {
                let o = &mut out[i];
                o.title.poster = o.title.poster.take().or(c.title.poster);
                o.title.background = o.title.background.take().or(c.title.background);
                if !o.title.id.starts_with("tt") && c.title.id.starts_with("tt") {
                    o.title.id = c.title.id;
                }
                o.anime |= c.anime;
                if o.day == c.day {
                    o.at = o.at.or(c.at);
                }
            }
            None => {
                for n in names {
                    at.insert(n, out.len());
                }
                out.push(c);
            }
        }
    }
    out
}

/// Everything on show from `today` on; it comes part by part, through `told`.
pub async fn open(net: &Net, disk: &DiskCache, f: Option<&Films>, trakt: Option<&str>, today: i64, away: i64, told: impl Fn(Vec<Coming>)) {
    let day = |at: i64| (at + away).div_euclid(86_400);
    let (films, drawn, simkl) = tokio::join!(async { films_coming(net, disk, f, today).await.unwrap_or_default() }, async { drawn(net, disk, today).await.unwrap_or_default() }, async { from_simkl(net, disk, today).await });
    let zoned = |mut c: Vec<Coming>| {
        for x in &mut c {
            if let Some(a) = x.at {
                x.day = day(a);
            }
        }
        c.retain(|x| x.day >= today && x.day < today + DAYS);
        c
    };
    // Simkl says nothing of what a work is or where it is from: it only gives an hour, or a picture, to what the others tell of.
    let (simkl, mut all) = (zoned(simkl), Vec::<Coming>::new());
    let mut add = |list: Vec<Coming>| {
        if !list.is_empty() {
            all.extend(list);
            let known: std::collections::HashSet<String> = all.iter().flat_map(|c| [c.title.id.clone(), plain_name(&c.title.name)]).collect();
            let more = simkl.iter().filter(|c| known.contains(&c.title.id) || known.contains(&plain_name(&c.title.name))).cloned();
            told(sorted(joined(all.iter().cloned().chain(more).collect())));
        }
    };
    add(films);
    add(zoned(drawn));
    if let Some(key) = trakt {
        add(zoned(from_trakt(net, disk, key, today).await.unwrap_or_default()));
    }
    // One question for each day and land; the service allows about two in a second.
    for ahead in 0..DAYS.min(8) {
        add(zoned(from_tvmaze(net, disk, &crate::details::day_of(today + ahead)).await));
    }
}

async fn films_coming(net: &Net, disk: &DiskCache, f: Option<&Films>, today: i64) -> Result<Vec<Coming>, String> {
    let f = f.ok_or("no key")?;
    let mut out = Vec::new();
    for (kinds, note) in [("4", "على المنصات"), ("2%7C3", "في السينما")] {
        let list: Vec<(String, Title)> = kept(disk, &format!("soon:films:{kinds}:{today}:{}", f.language), KEEP, async {
            let more = format!("&language={}&region=US&with_release_type={kinds}&release_date.gte={}&release_date.lte={}&sort_by=popularity.desc", f.language, crate::details::day_of(today), crate::details::day_of(today + DAYS - 1));
            let v = f.ask(net, "discover/movie", &more).await?;
            Ok(many(&v, "results").filter(|t| !left_out(None, text(t, "original_language").as_deref())).filter_map(|t| Some((text(t, "release_date")?, f.brief(t, false, &Default::default())?))).filter(|t| t.1.poster.is_some()).take(16).collect())
        })
        .await?;
        out.extend(list.into_iter().filter_map(|(d, title)| Some(Coming { title, day: when::day(&d)?, note: note.into(), ..Default::default() })).filter(|c| c.day >= today && c.day < today + DAYS));
    }
    Ok(out)
}

/// The hours of anime, from AniList.
async fn drawn(net: &Net, disk: &DiskCache, today: i64) -> Result<Vec<Coming>, String> {
    let list: Vec<(anime::Anime, i64, i64)> = kept(disk, &format!("soon:anime:{today}"), KEEP, async {
        let mut out = Vec::new();
        for page in 1..=5 {
            let q = "query ($p: Int, $a: Int, $b: Int) { Page(page: $p, perPage: 50) { pageInfo { hasNextPage } airingSchedules(airingAt_greater: $a, airingAt_lesser: $b, sort: TIME) { airingAt episode media { id isAdult popularity format episodes averageScore genres countryOfOrigin title { romaji english } startDate { year } coverImage { extraLarge large } bannerImage } } } }";
            let v = anime::ask(net, None, q, json!({ "p": page, "a": today * 86_400 - 86_400, "b": (today + DAYS) * 86_400 })).await?;
            let p = v.get("Page").ok_or("no page")?;
            for s in many(p, "airingSchedules") {
                let Some(m) = s.get("media") else { continue };
                let known = m.get("popularity").and_then(Value::as_i64).unwrap_or(0) >= 2500 && m.get("isAdult").and_then(Value::as_bool) != Some(true) && text(m, "countryOfOrigin").as_deref() == Some("JP");
                if let (true, Some(a), Some(at), Some(e)) = (known, anime::read(m), s.get("airingAt").and_then(Value::as_i64), s.get("episode").and_then(Value::as_i64)) {
                    out.push((a, at, e));
                }
            }
            if p.pointer("/pageInfo/hasNextPage").and_then(Value::as_bool) != Some(true) {
                break;
            }
        }
        Ok(out)
    })
    .await?;
    Ok(list.into_iter().map(|(a, at, e)| Coming { title: a.title(), place: Some((0, e as i32)), at: Some(at), anime: true, ..Default::default() }).collect())
}

/// The open files of Simkl need no key.
async fn from_simkl(net: &Net, disk: &DiskCache, today: i64) -> Vec<Coming> {
    #[derive(Serialize, Deserialize)]
    struct Line(String, Title, Option<(i32, i32)>);
    let list: Vec<Line> = kept(disk, &format!("soon:simkl:{today}"), KEEP, async {
        let v: Value = serde_json::from_str(&net.text("https://data.simkl.in/calendar/tv.json").await?).map_err(|e| e.to_string())?;
        let mut out: Vec<Line> = v
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| {
                let ids = x.get("ids")?;
                let id = text(ids, "imdb").filter(|i| i.starts_with("tt")).or_else(|| text(ids, "tmdb").map(|t| format!("tmdb:{t}")))?;
                let e = x.get("episode");
                let n = |k: &str| e.and_then(|e| e.get(k)?.as_i64()).map(|n| n as i32);
                let title = Title { id, kind: "series".into(), name: text(x, "title")?, poster: text(x, "poster").map(|p| format!("https://simkl.in/posters/{p}_m.jpg")), ..Default::default() };
                Some(Line(text(x, "date")?, title, n("season").zip(n("episode"))))
            })
            .collect();
        out.retain(|l| when::moment(&l.0).is_some_and(|m| m.div_euclid(86_400) >= today - 1 && m.div_euclid(86_400) <= today + DAYS));
        Ok(out)
    })
    .await
    .unwrap_or_default();
    // It says nothing of the land, so only what another place knows the land of is shown; the others are left to it.
    list.into_iter().filter_map(|l| Some(Coming { at: Some(when::moment(&l.0)?), title: l.1, place: l.2, ..Default::default() })).filter(|c| c.title.name.chars().all(|c| !crate::translate::foreign(&c.to_string()))).collect()
}

async fn from_trakt(net: &Net, disk: &DiskCache, key: &str, today: i64) -> Result<Vec<Coming>, String> {
    #[derive(Serialize, Deserialize)]
    struct Line(String, Title, (i32, i32), bool);
    let list: Vec<Line> = kept(disk, &format!("soon:trakt:2:{today}"), KEEP, async {
        let url = format!("{}/calendars/all/shows/{}/{DAYS}?extended=full", crate::trakt::api(), crate::details::day_of(today));
        let (status, v) = net.talk("GET", &url, &[("trakt-api-key", key), ("trakt-api-version", "2")], Body::None).await?;
        if status != 200 {
            return Err(format!("HTTP {status}"));
        }
        Ok(v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| {
                let show = x.get("show")?;
                let (land, tongue) = (text(show, "country"), text(show, "language"));
                if left_out(land.as_deref(), tongue.as_deref()) || show.get("votes").and_then(Value::as_i64).unwrap_or(0) < 40 {
                    return None;
                }
                let e = x.get("episode")?;
                let sorts: Vec<&str> = many(show, "genres").filter_map(Value::as_str).collect();
                if sorts.iter().any(|g| ["talk-show", "news", "reality", "game-show", "soap", "sports", "sporting-event", "home-and-garden", "special-interest", "variety"].contains(g)) {
                    return None;
                }
                let drawn = sorts.contains(&"anime");
                Some(Line(text(x, "first_aired")?, crate::trakt::title(show, true)?, (e.get("season")?.as_i64()? as i32, e.get("number")?.as_i64()? as i32), drawn))
            })
            .collect())
    })
    .await?;
    Ok(list.into_iter().filter_map(|l| Some(Coming { at: Some(when::moment(&l.0)?), title: l.1, place: Some(l.2), anime: l.3, ..Default::default() })).collect())
}

async fn from_tvmaze(net: &Net, disk: &DiskCache, day: &str) -> Vec<Coming> {
    #[derive(Serialize, Deserialize)]
    struct Line(String, Title, (i32, i32), bool);
    let list: Vec<Line> = kept(disk, &format!("soon:tvmaze:{day}"), KEEP, async {
        let mut out = Vec::new();
        let mut heard = false;
        for place in ["schedule/web?".to_string(), "schedule?country=US&".into(), "schedule?country=GB&".into(), "schedule?country=KR&".into(), "schedule?country=TR&".into()] {
            tokio::time::sleep(Duration::from_millis(400)).await;
            let Ok(body) = net.text(&format!("https://api.tvmaze.com/{place}date={day}")).await else { continue };
            heard = true;
            let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            out.extend(v.as_array().into_iter().flatten().filter_map(|e| {
                let show = e.get("show").or_else(|| e.pointer("/_embedded/show"))?;
                let sort = text(show, "type").unwrap_or_default();
                if ["News", "Talk Show", "Sports", "Game Show", "Panel Show", "Variety", "Reality"].contains(&sort.as_str()) || show.get("weight").and_then(Value::as_i64).unwrap_or(0) < 60 {
                    return None;
                }
                let house = show.get("network").filter(|n| !n.is_null()).or_else(|| show.get("webChannel"));
                let land = house.and_then(|h| text(h.get("country")?, "code"));
                let tongue = text(show, "language");
                if left_out(land.as_deref(), tongue.as_deref()) {
                    return None;
                }
                let drawn = many(show, "genres").any(|g| g.as_str() == Some("Anime"));
                let title = Title {
                    id: show.pointer("/externals/imdb").and_then(Value::as_str).map(String::from).unwrap_or_else(|| format!("name:{}", text(show, "name").unwrap_or_default())),
                    kind: "series".into(),
                    name: text(show, "name")?,
                    poster: show.get("image").and_then(|i| text(i, "original").or_else(|| text(i, "medium"))),
                    ..Default::default()
                };
                Some(Line(text(e, "airstamp")?, title, (e.get("season")?.as_i64()? as i32, e.get("number")?.as_i64()? as i32), drawn))
            }));
        }
        if heard { Ok(out) } else { Err("no answer".into()) }
    })
    .await
    .unwrap_or_default();
    list.into_iter().filter_map(|l| Some(Coming { at: Some(when::moment(&l.0)?), title: l.1, place: Some(l.2), anime: l.3, ..Default::default() })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_of_each_in_time() {
        let c = |id: &str, name: &str, day: i64, at: Option<i64>, poster: Option<&str>| Coming { title: Title { id: id.into(), kind: "series".into(), name: name.into(), poster: poster.map(String::from), ..Default::default() }, day, at, ..Default::default() };
        let all = sorted(joined(vec![c("name:Dark", "Dark", 5, Some(5 * 86_400 + 9), None), c("tt2", "Silo", 4, None, None), c("tt1", "DARK!", 5, None, Some("p"))]));
        assert_eq!(all.iter().map(|c| (c.title.id.as_str(), c.title.poster.is_some())).collect::<Vec<_>>(), [("tt2", false), ("tt1", true)]);
        assert!(left_out(Some("in"), None) && left_out(None, Some("Hindi")) && !left_out(Some("KR"), Some("Korean")));
        assert_eq!((Coming { place: Some((2, 6)), ..Default::default() }.line(), Coming { place: Some((0, 6)), ..Default::default() }.line()), ("م2 ح6".into(), "ح6".into()));
    }
}
