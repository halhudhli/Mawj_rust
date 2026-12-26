//! «السلاسل»: films of one story, worlds of series, and anime with all its parts, in the order they came
//! or in the order they happen.

use crate::anime;
use crate::cache::DiskCache;
use crate::films::{kept, many, side, Films};
use crate::model::{text, Title};
use crate::net::Net;
use crate::when;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

const KEEP: Duration = Duration::from_secs(3 * 24 * 3600);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    pub title: Title,
    /// 2026-12-18, when it is known.
    pub day: Option<String>,
    pub note: String,
    /// The story goes on without it.
    pub aside: bool,
    /// What the rest of the world calls it, when that differs.
    pub other: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saga {
    /// «collection:10», «world:bb» or «anime:20».
    pub key: String,
    pub name: String,
    pub poster: Option<String>,
    pub background: Option<String>,
    pub parts: Vec<Part>,
    /// How many there are, when the parts themselves have not been asked for.
    pub count: usize,
}

impl Saga {
    /// The first part that is still to come.
    pub fn coming(&self, today: i64) -> Option<(&Part, i64)> {
        self.parts.iter().filter_map(|p| Some((p, when::day(p.day.as_deref()?)?))).filter(|p| p.1 > today).min_by_key(|p| p.1)
    }
}

type World = (&'static str, &'static str, &'static [(char, u32)]);

/// Series that share one world, and the films that belong to them: «t» is a series and «m» a film.
const WORLDS: &[World] = &[
    ("bb", "عالم Breaking Bad", &[('t', 1396), ('t', 60059), ('m', 559969)]),
    ("got", "عالم Game of Thrones", &[('t', 1399), ('t', 94997), ('t', 224372)]),
    ("twd", "عالم The Walking Dead", &[('t', 1402), ('t', 62286), ('t', 94305), ('t', 194583), ('t', 211684), ('t', 206586)]),
    ("sw", "مسلسلات Star Wars", &[('t', 82856), ('t', 115036), ('t', 92830), ('t', 83867), ('t', 114461), ('t', 114478), ('t', 202879)]),
    ("mcu", "مسلسلات Marvel", &[('t', 85271), ('t', 88396), ('t', 84958), ('t', 88329), ('t', 92749), ('t', 92782), ('t', 114472), ('t', 138501), ('t', 138505)]),
    ("boys", "عالم The Boys", &[('t', 76479), ('t', 205715), ('t', 108249)]),
    ("dexter", "عالم Dexter", &[('t', 1405), ('t', 131927), ('t', 219937), ('t', 259909)]),
    ("arrow", "عالم Arrowverse", &[('t', 1412), ('t', 60735), ('t', 62688), ('t', 62643), ('t', 89247), ('t', 79501)]),
    ("csi", "عالم CSI", &[('t', 1431), ('t', 1620), ('t', 2458), ('t', 61811), ('t', 112836)]),
    ("ncis", "عالم NCIS", &[('t', 4614), ('t', 17610), ('t', 61387), ('t', 135934), ('t', 229215)]),
    ("chicago", "عالم Chicago", &[('t', 44006), ('t', 58841), ('t', 62650), ('t', 67011)]),
    ("bbt", "عالم The Big Bang Theory", &[('t', 1418), ('t', 71728)]),
    ("pb", "Prison Break", &[('t', 2288), ('m', 176241)]),
    ("yellowstone", "عالم Yellowstone", &[('t', 73586), ('t', 118357), ('t', 157744)]),
    ("lotr", "عالم Middle-earth", &[('m', 120), ('m', 121), ('m', 122), ('m', 49051), ('m', 57158), ('m', 122917), ('t', 84773), ('m', 839033)]),
    ("st", "عالم Star Trek", &[('t', 253), ('t', 655), ('t', 580), ('t', 1855), ('t', 314), ('t', 67198), ('t', 85949), ('t', 103516), ('t', 85948)]),
    ("office", "عالم The Office", &[('t', 2316), ('t', 2996)]),
    ("peaky", "Peaky Blinders", &[('t', 60574), ('m', 1157302)]),
    ("witcher", "عالم The Witcher", &[('t', 71912), ('t', 120919), ('m', 778106)]),
    ("money", "عالم La Casa de Papel", &[('t', 71446), ('t', 197189)]),
];

/// Collections of films that many know; those that were begun here are added before them.
const FILMS: &[u32] = &[
    1241, 10, 119, 121938, 9485, 10194, 263, 295, 86311, 131292, 131295, 131296, 284433, 531241, 404609, 87359, 328, 2344, 264, 230, 8091, 528, 84, 2150, 86066, 131635, 33514, 31562, 645,
    1575, 553717, 8945, 748, 173710, 77816, 89137, 8354, 386382, 313086, 656, 2602, 8650, 726871, 87096, 448150, 558216, 391860, 382685, 295130, 435259,
];

/// The kinds of saga, in the order of their page.
pub const KINDS: [&str; 3] = ["أفلام", "مسلسلات", "أنمي"];

fn seasons(n: i64) -> String {
    crate::arabic::seasons(n.max(1) as usize)
}

/// All of one kind; `begun` are numbers of films that were watched here.
pub async fn all(net: &Net, disk: &DiskCache, f: &Films, kind: usize, begun: Vec<u64>) -> Result<Vec<Saga>, String> {
    if kind == 2 {
        return drawn(net, disk).await;
    }
    let gate = Arc::new(tokio::sync::Semaphore::new(8));
    let mut own: Vec<u32> = Vec::new();
    if kind == 0 {
        let asked: Vec<_> = begun
            .into_iter()
            .take(30)
            .map(|n| {
                let (net, f, disk, gate) = (net.clone(), f.clone(), disk.clone(), gate.clone());
                tokio::spawn(async move {
                    let _turn = gate.acquire().await;
                    kept(&disk, &format!("belongs:{n}"), KEEP, async { Ok(f.ask(&net, &format!("movie/{n}"), "").await?.pointer("/belongs_to_collection/id").and_then(Value::as_u64)) }).await.ok().flatten()
                })
            })
            .collect();
        for a in asked {
            if let Ok(Some(n)) = a.await {
                own.push(n as u32);
            }
        }
    }
    let keys: Vec<String> = if kind == 0 { own.into_iter().chain(FILMS.iter().copied()).map(|n| format!("collection:{n}")).collect() } else { WORLDS.iter().map(|w| format!("world:{}", w.0)).collect() };
    let mut seen = HashSet::new();
    let asked: Vec<_> = keys
        .into_iter()
        .filter(|k| seen.insert(k.clone()))
        .map(|k| {
            let (net, f, disk, gate) = (net.clone(), f.clone(), disk.clone(), gate.clone());
            tokio::spawn(async move {
                let _turn = gate.acquire().await;
                one(&net, &disk, &f, &k).await
            })
        })
        .collect();
    let (mut out, mut error) = (Vec::new(), None);
    for a in asked {
        match a.await {
            Ok(Ok(s)) if s.parts.len() > 1 => out.push(s),
            Ok(Err(e)) => error = Some(e),
            _ => {}
        }
    }
    if out.is_empty() { Err(error.unwrap_or("لا يوجد شيء".into())) } else { Ok(out) }
}

/// The numbers TMDB knows these works by; each is asked for once and kept.
pub async fn numbers(net: &Net, disk: &DiskCache, f: &Films, works: Vec<(String, bool)>) -> std::collections::HashMap<String, u64> {
    let gate = Arc::new(tokio::sync::Semaphore::new(8));
    let asked: Vec<_> = works
        .into_iter()
        .map(|(id, series)| {
            let (net, f, disk, gate) = (net.clone(), f.clone(), disk.clone(), gate.clone());
            tokio::spawn(async move {
                let _turn = gate.acquire().await;
                let n = kept(&disk, &format!("number:{id}"), KEEP * 60, async { f.number(&net, &id, series).await }).await.ok()?;
                Some((id, n.0))
            })
        })
        .collect();
    let mut out = std::collections::HashMap::new();
    for a in asked {
        out.extend(a.await.ok().flatten());
    }
    out
}

pub async fn one(net: &Net, disk: &DiskCache, f: &Films, key: &str) -> Result<Saga, String> {
    let (kind, id) = key.split_once(':').ok_or("no such saga")?;
    kept(disk, &format!("saga:1:{}:{key}", f.language), KEEP, async {
        match kind {
            "collection" => collection(net, f, key, id).await,
            "world" => world(net, f, key, WORLDS.iter().find(|w| w.0 == id).ok_or("no such world")?).await,
            _ => parts_of_anime(net, key, id.parse().map_err(|_| "no such anime")?).await,
        }
    })
    .await
}

async fn collection(net: &Net, f: &Films, key: &str, id: &str) -> Result<Saga, String> {
    let path = format!("collection/{id}");
    let v = f.ask(net, &path, &format!("&language={}", f.language)).await?;
    let en = f.ask(net, &path, "&language=en").await.unwrap_or(Value::Null);
    let latin: std::collections::HashMap<u64, String> = many(&en, "parts").filter_map(|p| Some((p.get("id")?.as_u64()?, text(p, "title")?))).collect();
    let mut parts: Vec<Part> = many(&v, "parts")
        .filter_map(|p| {
            let title = f.brief(p, false, &latin)?;
            Some(Part { other: latin.get(&p.get("id")?.as_u64()?).cloned().unwrap_or_default(), title, day: text(p, "release_date").filter(|d| d.len() == 10), ..Default::default() })
        })
        .collect();
    in_time(&mut parts);
    Ok(Saga {
        key: key.into(),
        name: text(&v, "name").or_else(|| text(&en, "name")).map(|n| crate::extras::saga_name(&n)).ok_or("no name")?,
        poster: f.picture(text(&v, "poster_path").or_else(|| text(&en, "poster_path")), "w342"),
        background: f.picture(text(&v, "backdrop_path").or_else(|| text(&en, "backdrop_path")), "w1280"),
        count: parts.len(),
        parts,
    })
}

async fn world(net: &Net, f: &Films, key: &str, w: &World) -> Result<Saga, String> {
    let mut parts = Vec::new();
    let mut error = None;
    for (k, id) in w.2 {
        let series = *k == 't';
        let v = match f.ask(net, &format!("{}/{id}", side(series)), &format!("&language={}", f.language)).await {
            Ok(v) => v,
            Err(e) => {
                error = Some(e);
                continue;
            }
        };
        if let Some(title) = f.brief(&v, series, &Default::default()) {
            let note = if series { v.get("number_of_seasons").and_then(Value::as_i64).map(seasons).unwrap_or_default() } else { "فيلم".into() };
            parts.push(Part { title, day: text(&v, "release_date").or_else(|| text(&v, "first_air_date")).filter(|d| d.len() == 10), note, ..Default::default() });
        }
    }
    if parts.is_empty() {
        return Err(error.unwrap_or("لا يوجد شيء".into()));
    }
    in_time(&mut parts);
    Ok(Saga { key: key.into(), name: w.1.into(), poster: parts[0].title.poster.clone(), background: parts.iter().find_map(|p| p.title.background.clone()), count: parts.len(), parts })
}

fn in_time(parts: &mut [Part]) {
    parts.sort_by(|a, b| a.day.as_deref().unwrap_or("9999").cmp(b.day.as_deref().unwrap_or("9999")));
}

/// The cards of the anime sagas, all in one question.
async fn drawn(net: &Net, disk: &DiskCache) -> Result<Vec<Saga>, String> {
    kept(disk, "sagas:anime:2", KEEP, async {
        // The best known that begin a story: something follows them, and nothing stands before.
        let page = |n: usize| format!(" p{n}: Page(page: {n}, perPage: 50) {{ media(type: ANIME, format: TV, sort: POPULARITY_DESC, countryOfOrigin: JP) {{ id title {{ romaji english }} coverImage {{ large }} bannerImage relations {{ edges {{ relationType node {{ type format }} }} }} }} }}");
        let v = anime::ask(net, None, &format!("query {{{}{}{} }}", page(1), page(2), page(3)), json!({})).await?;
        let out: Vec<Saga> = ["p1", "p2", "p3"]
            .iter()
            .filter_map(|p| v.get(*p))
            .flat_map(|p| many(p, "media"))
            .filter_map(|m| {
                let a = anime::read(m)?;
                let kin: Vec<(String, bool)> = m
                    .get("relations")
                    .into_iter()
                    .flat_map(|r| many(r, "edges"))
                    .filter(|e| e.pointer("/node/type").and_then(Value::as_str) == Some("ANIME"))
                    .filter_map(|e| Some((text(e, "relationType")?, e.pointer("/node/format").and_then(Value::as_str) == Some("TV"))))
                    .collect();
                let has = |how: &str| kin.iter().any(|k| k.0 == how && (k.1 || how == "SEQUEL"));
                if !has("SEQUEL") || has("PREQUEL") || has("PARENT") {
                    return None;
                }
                let count = kin.iter().filter(|k| ["SEQUEL", "SIDE_STORY", "SPIN_OFF"].contains(&k.0.as_str())).count();
                Some(Saga { key: format!("anime:{}", a.id), name: a.name, poster: a.poster, background: a.banner, count: count + 1, parts: Vec::new() })
            })
            .collect();
        if out.is_empty() { Err("لا يوجد شيء".into()) } else { Ok(out) }
    })
    .await
}

/// Follows what came before, after and beside, three steps far.
async fn parts_of_anime(net: &Net, key: &str, id: u64) -> Result<Saga, String> {
    let node = "id type format episodes averageScore genres title { romaji english } startDate { year month day } coverImage { extraLarge large } bannerImage";
    let query = format!("query ($id: Int) {{ Media(id: $id, type: ANIME) {{ {node} relations {{ edges {{ relationType node {{ {node} relations {{ edges {{ relationType node {{ {node} relations {{ edges {{ relationType node {{ {node} }} }} }} }} }} }} }} }} }} }} }}");
    let v = anime::ask(net, None, &query, json!({ "id": id })).await?;
    let root = v.get("Media").ok_or("لا يوجد شيء")?;
    let mut found: Vec<(u64, &Value, String)> = Vec::new();
    fn walk<'a>(m: &'a Value, how: &str, deep: usize, found: &mut Vec<(u64, &'a Value, String)>) {
        let Some(id) = m.get("id").and_then(Value::as_u64) else { return };
        if text(m, "type").as_deref() != Some("ANIME") || found.iter().any(|f| f.0 == id) {
            return;
        }
        found.push((id, m, how.into()));
        for e in m.get("relations").into_iter().flat_map(|r| many(r, "edges")) {
            let how = text(e, "relationType").unwrap_or_default();
            if let (true, Some(n)) = (deep < 3 && ["PREQUEL", "SEQUEL", "SIDE_STORY", "SPIN_OFF", "PARENT", "SUMMARY", "ALTERNATIVE"].contains(&how.as_str()), e.get("node")) {
                walk(n, &how, deep + 1, found);
            }
        }
    }
    walk(root, "", 0, &mut found);
    let mut parts: Vec<Part> = found
        .iter()
        .filter_map(|(_, m, how)| {
            let a = anime::read(m)?;
            let format = text(m, "format").unwrap_or_default();
            let aside = ["SIDE_STORY", "SUMMARY", "SPIN_OFF", "ALTERNATIVE"].contains(&how.as_str()) || ["OVA", "ONA", "SPECIAL", "MUSIC"].contains(&format.as_str());
            let what = match format.as_str() {
                "MOVIE" => "فيلم".to_string(),
                "SPECIAL" => "حلقة خاصة".into(),
                "OVA" | "ONA" => format.clone(),
                _ => a.episodes.map(|n| crate::shelf::count(n as usize, "حلقة واحدة", "حلقتان", "حلقات", "حلقة")).unwrap_or_default(),
            };
            let d = m.get("startDate")?;
            let n = |k: &str| d.get(k).and_then(Value::as_i64);
            Some(Part { day: n("year").map(|y| format!("{y:04}-{:02}-{:02}", n("month").unwrap_or(1), n("day").unwrap_or(1))), note: what, aside, other: a.other.clone(), title: a.title() })
        })
        .collect();
    in_time(&mut parts);
    let a = anime::read(root).ok_or("لا يوجد شيء")?;
    Ok(Saga { key: key.into(), name: a.name, poster: a.poster, background: a.banner, count: parts.len(), parts })
}

/// Which saga a work of TMDB belongs to, when it is one of the worlds here.
pub fn world_of(film: u64, series: bool) -> Option<String> {
    let side = if series { 't' } else { 'm' };
    WORLDS.iter().find(|w| w.2.iter().any(|m| m.0 == side && u64::from(m.1) == film)).map(|w| format!("world:{}", w.0))
}

/// Asks the companion in which order the story happens. Nothing when it is not sure of every part.
pub async fn as_it_happens(net: &Net, server: &str, secret: &str, s: &Saga) -> Option<Vec<usize>> {
    let list: Vec<String> = s.parts.iter().enumerate().map(|(i, p)| format!("{}. {} ({})", i + 1, if p.other.is_empty() { &p.title.name } else { &p.other }, p.day.as_deref().and_then(|d| d.get(..4)).unwrap_or("?"))).collect();
    let words = format!("رتّب أجزاء سلسلة «{}» حسب الترتيب الزمني لأحداث القصة، لا حسب تاريخ العرض. الجواب JSON فقط بهذا الشكل: {{\"order\":[أرقام الأجزاء بالترتيب]}} وفيه كل رقم مرة واحدة.\n\n{}", s.name, list.join("\n"));
    let ask = crate::mate::Question { manner: "أنت خبير في الأفلام والمسلسلات والأنمي.", before: &[], ask: &words, picture: None, search: false, json: true };
    let answer = crate::mate::ask(net, server, secret, &ask).await.ok()?;
    let v: Value = serde_json::from_str(answer.get(answer.find('{')?..=answer.rfind('}')?)?).ok()?;
    let order: Vec<usize> = v.get("order")?.as_array()?.iter().filter_map(|n| n.as_u64()?.checked_sub(1).map(|n| n as usize)).collect();
    let mut sorted = order.clone();
    sorted.sort_unstable();
    (sorted == (0..s.parts.len()).collect::<Vec<_>>()).then_some(order)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worlds_and_what_comes() {
        assert_eq!(world_of(1396, true).as_deref(), Some("world:bb"));
        assert_eq!(world_of(1396, false), None);
        let part = |d: &str| Part { day: Some(d.into()), ..Default::default() };
        let s = Saga { parts: vec![part("2020-01-01"), part("2027-05-01"), part("2026-12-30")], ..Default::default() };
        let (p, day) = s.coming(when::day("2026-12-26").unwrap()).unwrap();
        assert_eq!((p.day.as_deref(), day - when::day("2026-12-26").unwrap()), (Some("2026-12-30"), 4));
    }
}
