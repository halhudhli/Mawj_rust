//! What can be made of someone's career: two of them side by side, the way from one to another,
//! the lands the works come from, the years in pictures, and what is still to come.

use crate::addon::encode;
use crate::films::{self, many, Films};
use crate::model::{text, Title};
use crate::net::Net;
use crate::person::{Human, Places, Work};
use crate::translate::{arabic, foreign};
use serde_json::Value;
use std::collections::HashMap;

/// Someone a search found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hit {
    pub film: u64,
    pub name: String,
    pub photo: Option<String>,
    pub known: String,
}

/// A photo, and the year it was taken in.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Still {
    pub picture: String,
    pub large: String,
    pub year: String,
}

/// One stop on the way from one to another: someone, or the work two of them share.
#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    Someone(Hit),
    Shared(Work),
}

/// So many of the best known works are looked through on each side.
const WIDE: usize = 22;

pub async fn look(net: &Net, f: &Films, name: &str) -> Result<Vec<Hit>, String> {
    let v = f.ask(net, "search/person", &format!("&language={}&query={}", f.language, encode(name.trim()))).await?;
    let mut hits = read_hits(f, &v);
    if hits.iter().any(|h| foreign(&h.name)) {
        // Names only told in their own script are written in English.
        let en = f.ask(net, "search/person", &format!("&language=en&query={}", encode(name.trim()))).await.unwrap_or(Value::Null);
        let latin: HashMap<u64, String> = many(&en, "results").filter_map(|p| Some((p.get("id")?.as_u64()?, text(p, "name")?))).filter(|n| !foreign(&n.1)).collect();
        for h in &mut hits {
            if let Some(n) = latin.get(&h.film).filter(|_| foreign(&h.name)) {
                h.name = n.clone();
            }
        }
    }
    Ok(hits)
}

fn read_hits(f: &Films, v: &Value) -> Vec<Hit> {
    let known = |p: &Value| many(p, "known_for").filter_map(|w| text(w, "title").or_else(|| text(w, "name"))).map(films::tidy).take(2).collect::<Vec<_>>().join("، ");
    // Many share a name; one without a face or a work is nobody's search.
    many(v, "results").filter_map(|p| Some(Hit { film: p.get("id")?.as_u64()?, name: text(p, "name")?, photo: f.picture(text(p, "profile_path"), "w185"), known: known(p) })).filter(|h| h.photo.is_some() || !h.known.is_empty()).take(8).collect()
}

/// Asks about each of `works` a few at a time, in their order.
async fn each(net: &Net, f: &Films, works: &[(u64, bool)], path: &'static str) -> Vec<Value> {
    let mut out = Vec::new();
    for some in works.chunks(8) {
        let asks: Vec<_> = some
            .iter()
            .map(|&(film, series)| {
                let (net, f) = (net.clone(), f.clone());
                let path = path.replace("credits", if series { "aggregate_credits" } else { "credits" });
                tokio::spawn(async move { f.ask(&net, &format!("{}/{film}{path}", films::side(series)), &format!("&language={}", f.language)).await })
            })
            .collect();
        for a in asks {
            out.push(a.await.ok().and_then(Result::ok).unwrap_or(Value::Null));
        }
    }
    out
}

/// The best known works: a visit to one episode of a long show makes nobody a colleague.
fn best(works: &[Work], n: usize) -> Vec<&Work> {
    works.iter().filter(|w| w.film.is_some() && w.episodes != 1).take(n).collect()
}

/// Everyone met in the best known works, each with the best known of the works they share.
async fn around<'a>(net: &Net, f: &Films, works: &'a [Work]) -> Vec<(Hit, &'a Work)> {
    let best = best(works, WIDE);
    let asked: Vec<(u64, bool)> = best.iter().map(|w| (w.film.unwrap_or(0), w.title.kind == "series")).collect();
    let casts = each(net, f, &asked, "/credits").await;
    let mut met: Vec<(Hit, &Work)> = Vec::new();
    let mut known: HashMap<u64, ()> = HashMap::new();
    for (w, v) in best.into_iter().zip(&casts) {
        for p in many(v, "cast").take(25) {
            let (Some(film), Some(name)) = (p.get("id").and_then(Value::as_u64), text(p, "name")) else { continue };
            if known.insert(film, ()).is_none() {
                met.push((Hit { film, name, photo: f.picture(text(p, "profile_path"), "w185"), known: String::new() }, w));
            }
        }
    }
    met
}

/// The shortest way between two, through the works they share: none when it is longer than two.
pub async fn way(net: &Net, f: &Films, from: &Hit, works: &[Work], to: &Hit, theirs: &[Work]) -> Vec<Stop> {
    // A work both are in needs nobody between them.
    if let Some(w) = shared(works, theirs).first() {
        return vec![Stop::Someone(from.clone()), Stop::Shared((*w).clone()), Stop::Someone(to.clone())];
    }
    let (mine, other) = tokio::join!(around(net, f, works), around(net, f, theirs));
    let Some((mut h, a, b)) = bridge(&mine, &other, [from.film, to.film]) else { return Vec::new() };
    if foreign(&h.name) {
        if let Some(n) = f.ask(net, &format!("person/{}", h.film), "&language=en").await.ok().and_then(|v| text(&v, "name")).filter(|n| !foreign(n)) {
            h.name = n;
        }
    }
    vec![Stop::Someone(from.clone()), Stop::Shared(a.clone()), Stop::Someone(h), Stop::Shared(b.clone()), Stop::Someone(to.clone())]
}

/// Who is on both sides, met soonest in the better known works.
fn bridge<'a>(mine: &[(Hit, &'a Work)], other: &[(Hit, &'a Work)], ends: [u64; 2]) -> Option<(Hit, &'a Work, &'a Work)> {
    let at: HashMap<u64, usize> = other.iter().enumerate().map(|(i, o)| (o.0.film, i)).collect();
    let found = mine.iter().enumerate().filter(|(_, m)| !ends.contains(&m.0.film)).filter_map(|(i, m)| at.get(&m.0.film).map(|j| (i + j, i, *j))).min()?;
    Some((mine[found.1].0.clone(), mine[found.1].1, other[found.2].1))
}

pub fn shared<'a>(mine: &'a [Work], theirs: &[Work]) -> Vec<&'a Work> {
    mine.iter().filter(|w| w.film.is_some() && theirs.iter().any(|t| t.film == w.film && t.title.kind == w.title.kind)).collect()
}

/// Where the best known works were made, the land of most of them first.
pub async fn lands(net: &Net, f: &Films, works: &[Work]) -> Vec<(String, usize)> {
    let asked: Vec<(u64, bool)> = best(works, 30).iter().map(|w| (w.film.unwrap_or(0), w.title.kind == "series")).collect();
    count_lands(&each(net, f, &asked, "").await)
}

fn count_lands(all: &[Value]) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for v in all {
        for c in many(v, "production_countries") {
            let Some(name) = text(c, "iso_3166_1").as_deref().and_then(films::land).map(String::from).or_else(|| text(c, "name")) else { continue };
            match out.iter_mut().find(|o| o.0 == name) {
                Some(o) => o.1 += 1,
                None => out.push((name, 1)),
            }
        }
    }
    out.sort_by_key(|o| std::cmp::Reverse(o.1));
    out
}

/// Photos of someone from the first years to the last, one of each year, out of Wikimedia Commons:
/// there a photo tells when it was taken.
pub async fn stills(net: &Net, at: &Places, name: &str) -> Result<Vec<Still>, String> {
    let ask = encode(&format!("intitle:\"{}\" filemime:jpeg", name.replace('"', "")));
    let url = format!("{}/w/api.php?action=query&format=json&generator=search&gsrnamespace=6&gsrlimit=50&gsrsearch={ask}&prop=imageinfo&iiprop=url%7Csize%7Cextmetadata&iiextmetadatafilter=DateTimeOriginal&iiurlwidth=500", at.commons);
    let v: Value = serde_json::from_str(&net.text(&url).await?).map_err(|e| e.to_string())?;
    Ok(read_stills(&v))
}

/// The first four digits that can be a year of the age of films.
fn year_in(said: &str) -> Option<String> {
    said.split(|c: char| !c.is_ascii_digit()).find(|d| d.len() == 4 && ("1900".."2100").contains(d)).map(String::from)
}

fn read_stills(v: &Value) -> Vec<Still> {
    let mut found: Vec<(u64, Still)> = Vec::new();
    for p in v.pointer("/query/pages").and_then(Value::as_object).into_iter().flat_map(|p| p.values()) {
        let (Some(title), Some(i)) = (text(p, "title"), p.pointer("/imageinfo/0")) else { continue };
        let side = |k: &str| i.get(k).and_then(Value::as_f64).unwrap_or(1.0);
        // Things that carry the name are not the one who has it, and long strips are crowds.
        let low = title.to_lowercase();
        if ["signature", "star", "statue", "wax", "poster", "footprint", "handprint", "plaque", "logo"].iter().any(|w| low.contains(w)) || !(0.45..1.6).contains(&(side("width") / side("height").max(1.0))) {
            continue;
        }
        let year = i.pointer("/extmetadata/DateTimeOriginal/value").and_then(Value::as_str).and_then(year_in).or_else(|| year_in(&title));
        let (Some(year), Some(picture)) = (year, text(i, "thumburl")) else { continue };
        let large = if side("width") > 1280.0 { picture.replace("/500px-", "/1280px-") } else { text(i, "url").unwrap_or(picture.clone()) };
        found.push((p.get("index").and_then(Value::as_u64).unwrap_or(u64::MAX), Still { picture, large, year }));
    }
    // Of the photos of one year the best match stays.
    found.sort_by_key(|f| f.0);
    let mut out: Vec<Still> = Vec::new();
    for (_, s) in found {
        if !out.iter().any(|o| o.year == s.year) {
            out.push(s);
        }
    }
    out.sort_by(|a, b| a.year.cmp(&b.year));
    out
}

/// Every work there is of someone followed, with its first day.
pub async fn credits(net: &Net, f: &Films, film: u64) -> Result<Vec<(Title, Option<String>)>, String> {
    let v = f.ask(net, &format!("person/{film}/combined_credits"), &format!("&language={}", f.language)).await?;
    Ok(read_credits(f, &v))
}

fn read_credits(f: &Films, v: &Value) -> Vec<(Title, Option<String>)> {
    let mut out: Vec<(Title, Option<String>)> = Vec::new();
    for c in many(v, "cast").chain(many(v, "crew").filter(|c| matches!(text(c, "job").as_deref(), Some("Director" | "Creator")))) {
        let talk = c.get("genre_ids").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_u64).any(|g| matches!(g, 10767 | 10763));
        let own = text(c, "character").is_some_and(|r| ["self", "himself", "herself"].iter().any(|s| r.to_lowercase().starts_with(s)) || r.to_lowercase().contains("archive footage"));
        let (Some(id), Some(name)) = (c.get("id").and_then(Value::as_u64), text(c, "title").or_else(|| text(c, "name")).map(films::tidy)) else { continue };
        let series = text(c, "media_type").as_deref() == Some("tv");
        let t = Title { id: format!("tmdb:{id}"), kind: if series { "series" } else { "movie" }.into(), name, poster: f.picture(text(c, "poster_path"), "w342"), ..Default::default() };
        if !talk && !own && !out.iter().any(|o| o.0.key() == t.key()) {
            out.push((t, text(c, if series { "first_air_date" } else { "release_date" }).filter(|d| d.len() == 10)));
        }
    }
    out
}

/// The next time it is the day someone was born on. The 29th of February is told of on the 28th.
pub fn next_birthday(born: &str, today: &str) -> Option<String> {
    let day = born.get(5..10)?;
    let year: i32 = today.get(..4)?.parse().ok()?;
    let leap = |y: i32| (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let of = |y: i32| format!("{y}-{}", if day == "02-29" && !leap(y) { "02-28" } else { day });
    Some(of(year)).filter(|d| d.as_str() >= today).or_else(|| Some(of(year + 1)))
}

/// What of someone's is best watched one after another: the better works, from the oldest on.
pub fn marathon<'a>(h: &'a Human, watched: &dyn Fn(&Work) -> bool) -> Vec<&'a Work> {
    let rate = |w: &Work| w.title.rating.as_deref().and_then(|r| r.parse::<f32>().ok()).unwrap_or(0.0);
    let aside = |w: &Work| w.title.genres.iter().any(|g| matches!(g.as_str(), "Documentary" | "Music"));
    let of = |votes: u32| h.works.iter().filter(|w| w.title.year.is_some() && w.fame >= votes && rate(w) >= 6.4 && w.episodes != 1 && !aside(w) && !watched(w)).take(25).collect::<Vec<&Work>>();
    // Fewer people rate what is made far from Hollywood.
    let mut list = of(80);
    if list.len() < 5 {
        list = of(0);
    }
    list.sort_by(|a, b| a.title.year.cmp(&b.title.year));
    list
}

/// Someone was only heard in it.
pub fn voiced(w: &Work) -> bool {
    w.role.as_deref().is_some_and(|r| r.contains("(صوت)") || r.to_lowercase().contains("(voice"))
}

/// The name to show for a work: in Arabic where it has one.
pub fn said<'a>(w: &'a Work, translate: bool) -> &'a str {
    w.arabic.as_deref().filter(|a| translate && arabic(a)).unwrap_or(&w.title.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn films() -> Films {
        Films::new("abc", "ar").unwrap()
    }

    fn work(film: u64, year: &str, rating: &str) -> Work {
        Work { title: Title { id: format!("tt{film}"), kind: "movie".into(), name: format!("W{film}"), year: Some(year.into()), rating: Some(rating.into()), ..Default::default() }, film: Some(film), fame: 900, ..Default::default() }
    }

    #[test]
    fn birthdays() {
        assert_eq!(next_birthday("1956-07-09", "2026-12-25").as_deref(), Some("2027-07-09"));
        assert_eq!(next_birthday("1956-12-25", "2026-12-25").as_deref(), Some("2026-12-25"));
        assert_eq!(next_birthday("1980-02-29", "2026-12-25").as_deref(), Some("2027-02-28"));
        assert_eq!(next_birthday("1980-02-29", "2027-12-25").as_deref(), Some("2028-02-29"));
        assert_eq!(next_birthday("1980", "2027-12-25"), None);
    }

    #[test]
    fn a_way_between_two() {
        let (a, b, c) = (work(1, "2001", "8"), work(2, "2002", "7"), work(3, "2003", "7"));
        let hit = |n| Hit { film: n, name: format!("P{n}"), ..Default::default() };
        let mine = [(hit(10), &a), (hit(11), &a), (hit(12), &b)];
        let other = [(hit(20), &c), (hit(12), &c), (hit(11), &c), (hit(10), &c)];
        let (who, x, y) = bridge(&mine, &other, [10, 20]).unwrap();
        assert_eq!((who.film, x.film, y.film), (11, Some(1), Some(3)));
        assert!(bridge(&mine, &other[..1], [10, 20]).is_none());
        assert_eq!(shared(&[a.clone(), b.clone()], &[b, c]).len(), 1);
    }

    #[test]
    fn answers_are_read() {
        let v = json!({"results":[{"id":1,"name":"توم هانكس","profile_path":"/a.jpg","known_for":[{"title":"فورست غامب"},{"name":"X"},{"name":"Y"}]},{"id":2,"name":"Nobody","known_for":[]}]});
        let h = read_hits(&films(), &v);
        assert_eq!((h.len(), h[0].known.as_str()), (1, "فورست غامب، X"));
        let l = count_lands(&[json!({"production_countries":[{"iso_3166_1":"US"},{"iso_3166_1":"XX","name":"Nowhere"}]}), json!({"production_countries":[{"iso_3166_1":"US"}]}), Value::Null]);
        assert_eq!(l, [("الولايات المتحدة".to_string(), 2), ("Nowhere".to_string(), 1)]);
        let shot = |n: u64, title: &str, taken: &str, w: u64| json!({"title":title,"index":n,"imageinfo":[{"width":w,"height":2000,"thumburl":format!("https://x/500px-{n}.jpg"),"url":format!("https://x/{n}.jpg"),"extmetadata":{"DateTimeOriginal":{"value":taken}}}]});
        let s = read_stills(&json!({"query":{"pages":{"1":shot(1,"File:A 2016.jpg","",2000),"2":shot(2,"File:A.jpg","Taken on 13 October 2016",2000),"3":shot(3,"File:A.jpg","1989-04-01",900),"4":shot(4,"File:A statue 1990.jpg","",2000),"5":shot(5,"File:A.jpg","",2000)}}}));
        assert_eq!(s.iter().map(|s| (s.year.as_str(), s.large.as_str())).collect::<Vec<_>>(), [("1989", "https://x/3.jpg"), ("2016", "https://x/1280px-1.jpg")]);
        let c = read_credits(&films(), &json!({"cast":[{"id":1,"media_type":"movie","title":"New","release_date":"2027-01-01","character":"X"},{"id":2,"media_type":"tv","name":"Show","character":"Self"}],"crew":[{"id":1,"media_type":"movie","title":"New","job":"Director"},{"id":3,"media_type":"movie","title":"Made","job":"Producer"}]}));
        assert_eq!(c.iter().map(|c| (c.0.id.as_str(), c.1.as_deref())).collect::<Vec<_>>(), [("tmdb:1", Some("2027-01-01"))]);
    }

    #[test]
    fn one_after_another() {
        let mut h = Human { works: vec![work(1, "2010", "8.0"), work(2, "1999", "7.0"), work(3, "2001", "5.0"), work(4, "2005", "9.0")], ..Default::default() };
        h.works[3].role = Some("Rex (صوت)".into());
        assert_eq!(marathon(&h, &|w| w.film == Some(4)).iter().map(|w| w.film.unwrap()).collect::<Vec<_>>(), [2, 1]);
        assert!(voiced(&h.works[3]) && !voiced(&h.works[0]));
    }
}
