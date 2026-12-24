//! Who someone in the cast is: the life, the works, the prizes and the people often worked with.
//! It comes from Wikidata, Wikipedia and Wikimedia Commons, which are open to all and need no key.

use crate::addon::encode;
use crate::mate::same_name;
use crate::model::{text, Title};
use crate::net::Net;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Where the three are. The preview puts its own in their place.
#[derive(Clone, Debug)]
pub struct Places {
    pub data: String,
    pub query: String,
    pub arabic: String,
    pub english: String,
    pub commons: String,
    /// Posters by the id of a work, where Cinemeta itself takes them from.
    pub shots: String,
}

impl Default for Places {
    fn default() -> Self {
        Places {
            data: "https://www.wikidata.org".into(),
            query: "https://query.wikidata.org/sparql".into(),
            arabic: "https://ar.wikipedia.org".into(),
            english: "https://en.wikipedia.org".into(),
            commons: "https://commons.wikimedia.org".into(),
            shots: "https://images.metahub.space".into(),
        }
    }
}

impl Places {
    /// All of them at one address, for trying.
    pub fn at(base: &str) -> Places {
        Places { data: format!("{base}/data"), query: format!("{base}/query"), arabic: format!("{base}/ar"), english: format!("{base}/en"), commons: format!("{base}/commons"), shots: format!("{base}/shots") }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Work {
    pub title: Title,
    /// Its name in Arabic, where it has one.
    pub arabic: Option<String>,
    /// In how many languages it is written about, which tells how well it is known.
    pub fame: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Prize {
    pub name: String,
    pub year: Option<String>,
    pub work: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Friend {
    pub id: String,
    pub name: String,
    pub photo: Option<String>,
    pub works: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Human {
    pub id: String,
    pub name: String,
    pub arabic: Option<String>,
    pub jobs: Vec<String>,
    /// ISO dates.
    pub born: Option<String>,
    pub died: Option<String>,
    pub place: Option<String>,
    pub land: Option<String>,
    pub about: Option<String>,
    pub photos: Vec<String>,
    pub works: Vec<Work>,
    pub prizes: Vec<Prize>,
    pub named: usize,
    pub friends: Vec<Friend>,
}

type Line = Value;

/// The value of one column in one line of an answer.
fn cell<'a>(l: &'a Line, k: &str) -> Option<&'a str> {
    l.get(k)?.get("value")?.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn cells(l: &Line, k: &str) -> Option<String> {
    cell(l, k).map(String::from)
}

/// The name of a thing at the end of its address: Q2263.
fn id_of(address: &str) -> Option<String> {
    let id = address.rsplit('/').next()?;
    is_id(id).then(|| id.to_string())
}

fn is_id(id: &str) -> bool {
    id.strip_prefix('Q').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Wikidata counts some dates only to the year or the century, and some before our era.
fn day(l: &Line, k: &str) -> Option<String> {
    let d = cell(l, k)?.get(..10)?;
    (d.as_bytes()[..4].iter().all(u8::is_ascii_digit) && d.as_bytes()[4] == b'-').then(|| d.to_string())
}

fn lines(body: &str) -> Vec<Line> {
    let mut v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    match v.pointer_mut("/results/bindings").map(Value::take) {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    }
}

async fn asked(net: &Net, at: &Places, q: &str) -> Result<Vec<Line>, String> {
    let q = q.split_whitespace().collect::<Vec<_>>().join(" ");
    net.text(&format!("{}?format=json&query={}", at.query, encode(&q))).await.map(|b| lines(&b))
}

/// Text inside the quotes of a question.
fn quoted(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).flat_map(|c| if matches!(c, '"' | '\\') { vec!['\\', c] } else { vec![c] }).collect()
}

const STAGE: &str = "wdt:P161|wdt:P725|wdt:P57";

/// First among the people of the work the name was seen in: so two of one name are not confused.
async fn by_work(net: &Net, at: &Places, name: &str, work: &str) -> Option<String> {
    let safe = work.strip_prefix("tt").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if !safe {
        return None;
    }
    let q = format!(
        "SELECT ?p WHERE {{ ?w wdt:P345 \"{work}\" . ?w {STAGE} ?p . ?p rdfs:label|skos:altLabel ?n . FILTER(LCASE(STR(?n)) = LCASE(\"{}\")) }} LIMIT 1",
        quoted(name)
    );
    asked(net, at, &q).await.ok()?.first().and_then(|l| cell(l, "p")).and_then(id_of)
}

const TRADES: &[&str] = &["actor", "actress", "director", "filmmaker", "comedian", "singer", "screenwriter", "presenter", "performer", "producer", "rapper", "model", "ممثل", "مخرج", "مغن", "كوميدي"];

fn likely(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let found = v.get("search")?.as_array()?.iter().find(|s| {
        let about = text(s, "description").unwrap_or_default().to_lowercase();
        TRADES.iter().any(|t| about.contains(t))
    })?;
    text(found, "id").filter(|i| is_id(i))
}

async fn by_name(net: &Net, at: &Places, name: &str) -> Result<String, String> {
    let arabic = name.chars().any(|c| ('\u{0600}'..='\u{06ff}').contains(&c));
    let language = if arabic { "ar" } else { "en" };
    let url = format!("{}/w/api.php?action=wbsearchentities&format=json&type=item&limit=8&language={language}&uselang=en&search={}", at.data, encode(name));
    likely(&net.text(&url).await?).ok_or_else(|| "not found".into())
}

/// A picture on Commons, at a size that suits a screen.
fn picture(at: &Places, address: &str, width: u32) -> String {
    let file = address.rsplit('/').next().unwrap_or(address);
    format!("{}/wiki/Special:FilePath/{file}?width={width}", at.commons)
}

async fn facts(net: &Net, at: &Places, id: &str) -> Result<Line, String> {
    let q = format!(
        r#"SELECT (SAMPLE(?ar0) AS ?ar) (SAMPLE(?en0) AS ?en) (SAMPLE(?i0) AS ?img) (MIN(?b0) AS ?born) (MIN(?d0) AS ?died) (SAMPLE(?pl) AS ?place) (SAMPLE(?cl) AS ?land)
        (GROUP_CONCAT(DISTINCT ?j; separator="|") AS ?jobs) (SAMPLE(?a0) AS ?arpage) (SAMPLE(?e0) AS ?enpage) (SAMPLE(?c0) AS ?folder)
        WHERE {{
        OPTIONAL {{ wd:{id} rdfs:label ?ar0 . FILTER(LANG(?ar0) = "ar") }}
        OPTIONAL {{ wd:{id} rdfs:label ?en0 . FILTER(LANG(?en0) IN ("en", "mul")) }}
        OPTIONAL {{ wd:{id} wdt:P18 ?i0 }}
        OPTIONAL {{ wd:{id} wdt:P569 ?b0 }}
        OPTIONAL {{ wd:{id} wdt:P570 ?d0 }}
        OPTIONAL {{ wd:{id} wdt:P373 ?c0 }}
        OPTIONAL {{ wd:{id} wdt:P19 ?town . ?town rdfs:label ?pl . FILTER(LANG(?pl) = "ar") }}
        OPTIONAL {{ wd:{id} wdt:P19/wdt:P17 ?state . ?state rdfs:label ?cl . FILTER(LANG(?cl) = "ar") }}
        OPTIONAL {{ wd:{id} wdt:P106 ?job . ?job rdfs:label ?jm . FILTER(LANG(?jm) = "ar") OPTIONAL {{ wd:{id} wdt:P21 ?sex }} OPTIONAL {{ ?job wdt:P2521 ?jf . FILTER(LANG(?jf) = "ar") }} BIND(IF(?sex = wd:Q6581072, COALESCE(?jf, ?jm), ?jm) AS ?j) }}
        OPTIONAL {{ ?a0 schema:about wd:{id} ; schema:isPartOf <https://ar.wikipedia.org/> }}
        OPTIONAL {{ ?e0 schema:about wd:{id} ; schema:isPartOf <https://en.wikipedia.org/> }}
        }}"#
    );
    asked(net, at, &q).await?.into_iter().next().ok_or_else(|| "nothing is known".into())
}

fn work(at: &Places, l: &Line) -> Option<Work> {
    let shot = |what: &str, id: &str| Some(format!("{}/{what}/medium/{id}/img", at.shots));
    let id = cell(l, "imdb").filter(|i| i.starts_with("tt"))?.to_string();
    let arabic = cells(l, "ar");
    let name = cells(l, "en").or_else(|| arabic.clone())?;
    let kind = if cell(l, "tv") == Some("true") { "series" } else { "movie" };
    let title = Title { kind: kind.into(), name, poster: shot("poster", &id), background: shot("background", &id), year: day(l, "d").map(|d| d[..4].to_string()), id, ..Default::default() };
    Some(Work { title, arabic, fame: cell(l, "links").and_then(|n| n.parse().ok()).unwrap_or(0) })
}

async fn works(net: &Net, at: &Places, id: &str) -> Vec<Work> {
    // The kind of a work is asked for by its kinds' kinds: series, miniseries, anime and so on.
    let q = format!(
        r#"SELECT ?imdb ?links (SAMPLE(?ar0) AS ?ar) (SAMPLE(?en0) AS ?en) (MIN(?d0) AS ?d) (SAMPLE(?t0) AS ?tv)
        WHERE {{ ?w {STAGE} wd:{id} ; wdt:P345 ?imdb ; wikibase:sitelinks ?links .
        FILTER NOT EXISTS {{ ?w wdt:P31 wd:Q21191270 }}
        OPTIONAL {{ ?w wdt:P577|wdt:P580 ?d0 }}
        OPTIONAL {{ ?w rdfs:label ?en0 . FILTER(LANG(?en0) IN ("en", "mul")) }}
        OPTIONAL {{ ?w rdfs:label ?ar0 . FILTER(LANG(?ar0) = "ar") }}
        BIND(EXISTS {{ ?w wdt:P31/wdt:P279* wd:Q5398426 }} AS ?t0)
        }} GROUP BY ?w ?imdb ?links ORDER BY DESC(?links) LIMIT 300"#
    );
    sorted_out(asked(net, at, &q).await.unwrap_or_default().iter().filter_map(|l| work(at, l)).collect())
}

/// One of each, the best known first.
fn sorted_out(mut all: Vec<Work>) -> Vec<Work> {
    all.sort_by_key(|w| std::cmp::Reverse(w.fame));
    let mut seen = std::collections::HashSet::new();
    all.retain(|w| seen.insert(w.title.id.clone()));
    all
}

async fn friends(net: &Net, at: &Places, id: &str) -> Vec<Friend> {
    let q = format!(
        r#"SELECT ?o (SAMPLE(?ar0) AS ?ar) (SAMPLE(?en0) AS ?en) (SAMPLE(?i0) AS ?img) (COUNT(DISTINCT ?w) AS ?n)
        WHERE {{ ?w wdt:P161 wd:{id} ; wdt:P161 ?o . FILTER(?o != wd:{id}) FILTER NOT EXISTS {{ ?w wdt:P31 wd:Q21191270 }}
        OPTIONAL {{ ?o rdfs:label ?en0 . FILTER(LANG(?en0) IN ("en", "mul")) }}
        OPTIONAL {{ ?o rdfs:label ?ar0 . FILTER(LANG(?ar0) = "ar") }}
        OPTIONAL {{ ?o wdt:P18 ?i0 }}
        }} GROUP BY ?o HAVING (COUNT(DISTINCT ?w) > 1) ORDER BY DESC(?n) LIMIT 14"#
    );
    asked(net, at, &q)
        .await
        .unwrap_or_default()
        .iter()
        .filter_map(|l| {
            Some(Friend {
                id: cell(l, "o").and_then(id_of)?,
                name: cells(l, "en").or_else(|| cells(l, "ar"))?,
                photo: cell(l, "img").map(|i| picture(at, i, 240)),
                works: cell(l, "n").and_then(|n| n.parse().ok()).unwrap_or(0),
            })
        })
        .collect()
}

async fn prizes(net: &Net, at: &Places, id: &str) -> Vec<Prize> {
    let q = format!(
        r#"SELECT ?aLabel ?d ?fLabel WHERE {{ wd:{id} p:P166 ?s . ?s ps:P166 ?a . OPTIONAL {{ ?s pq:P585 ?d }} OPTIONAL {{ ?s pq:P1686 ?f }}
        SERVICE wikibase:label {{ bd:serviceParam wikibase:language "ar,en" }} }} ORDER BY DESC(?d) LIMIT 60"#
    );
    let mut out: Vec<Prize> = Vec::new();
    for l in asked(net, at, &q).await.unwrap_or_default() {
        // A thing without a name is told by its number, and that says nothing.
        let Some(name) = cells(&l, "aLabel").filter(|n| !is_id(n)) else { continue };
        let p = Prize { name, year: day(&l, "d").map(|d| d[..4].to_string()), work: cells(&l, "fLabel").filter(|n| !is_id(n)) };
        if !out.iter().any(|o| o.name == p.name && o.year == p.year) {
            out.push(p);
        }
    }
    out
}

async fn named(net: &Net, at: &Places, id: &str) -> usize {
    let q = format!("SELECT (COUNT(DISTINCT ?s) AS ?n) WHERE {{ wd:{id} p:P1411 ?s }}");
    asked(net, at, &q).await.ok().and_then(|l| l.first().and_then(|l| cell(l, "n")).and_then(|n| n.parse().ok())).unwrap_or(0)
}

/// The beginning of the page about someone: in Arabic where there is one.
async fn story(net: &Net, at: &Places, l: &Line) -> Option<String> {
    for (page, base) in [(cell(l, "arpage"), &at.arabic), (cell(l, "enpage"), &at.english)] {
        let Some(name) = page.and_then(|p| p.rsplit("/wiki/").next()) else { continue };
        let Ok(body) = net.text(&format!("{base}/api/rest_v1/page/summary/{name}")).await else { continue };
        let about = serde_json::from_str::<Value>(&body).ok().and_then(|v| text(&v, "extract")).filter(|t| t.chars().count() > 40);
        if about.is_some() {
            return about;
        }
    }
    None
}

/// What someone is known for first, and one word for each: not «ممثل» beside «ممثل أفلام».
fn trades(all: &str) -> Vec<String> {
    let first = |j: &str| j.split_whitespace().next().unwrap_or("").to_string();
    let mut list: Vec<&str> = all.split('|').map(str::trim).filter(|j| !j.is_empty()).collect();
    let rank = |j: &str| if j.starts_with("ممثل") { 0 } else if j.starts_with("مخرج") { 1 } else { 2 };
    list.sort_by_key(|j| (rank(j), j.chars().count()));
    let mut out: Vec<String> = Vec::new();
    for j in list {
        if !out.iter().any(|o| first(o) == first(j)) {
            out.push(j.into());
        }
    }
    out.truncate(3);
    out
}

/// The folder of someone holds buses and statues too: a picture that does not say the name is left out.
fn shots(body: &str, name: &str) -> Vec<String> {
    let words: Vec<String> = name.split_whitespace().filter(|w| w.chars().count() > 2).map(str::to_lowercase).collect();
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let Some(pages) = v.pointer("/query/pages").and_then(Value::as_object) else { return Vec::new() };
    pages
        .values()
        .filter(|p| text(p, "title").is_some_and(|t| words.iter().any(|w| t.to_lowercase().contains(w))))
        .filter_map(|p| p.pointer("/imageinfo/0"))
        .filter(|i| text(i, "mime").as_deref() == Some("image/jpeg"))
        // Long strips are signatures and crowds.
        .filter(|i| {
            let side = |k: &str| i.get(k).and_then(Value::as_f64).unwrap_or(1.0);
            (0.45..1.7).contains(&(side("width") / side("height").max(1.0)))
        })
        .filter_map(|i| text(i, "thumburl"))
        .take(14)
        .collect()
}

async fn photos(net: &Net, at: &Places, folder: &str, name: &str) -> Vec<String> {
    let url = format!("{}/w/api.php?action=query&format=json&generator=categorymembers&gcmtype=file&gcmlimit=40&prop=imageinfo&iiprop=url%7Cmime%7Csize&iiurlwidth=640&gcmtitle={}", at.commons, encode(&format!("Category:{folder}")));
    net.text(&url).await.map(|b| shots(&b, name)).unwrap_or_default()
}

/// Who this is, with all that is known. `work` is where the name was seen, and `id` is given when
/// it is known already who is meant.
pub async fn fetch(net: &Net, at: &Places, name: &str, work: &str, id: Option<&str>) -> Result<Human, String> {
    let id = match id.filter(|i| is_id(i)) {
        Some(i) => i.to_string(),
        None => match by_work(net, at, name, work).await {
            Some(i) => i,
            None => by_name(net, at, name).await?,
        },
    };
    let l = facts(net, at, &id).await?;
    let folder = cells(&l, "folder").unwrap_or_default();
    let (works, friends, prizes, named, about, mut more) = tokio::join!(works(net, at, &id), friends(net, at, &id), prizes(net, at, &id), named(net, at, &id), story(net, at, &l), async {
        if folder.is_empty() { Vec::new() } else { photos(net, at, &folder, cell(&l, "en").unwrap_or(name)).await }
    });
    let mut all: Vec<String> = cell(&l, "img").map(|i| picture(at, i, 640)).into_iter().collect();
    // The same file is not shown twice.
    let first = cell(&l, "img").and_then(|i| i.rsplit('/').next()).map(|f| f.replace("%20", "_")).unwrap_or_default();
    more.retain(|m| first.is_empty() || !m.contains(&first));
    all.extend(more);
    Ok(Human {
        name: cells(&l, "en").unwrap_or_else(|| name.to_string()),
        arabic: cells(&l, "ar"),
        jobs: trades(cell(&l, "jobs").unwrap_or("")),
        born: day(&l, "born"),
        died: day(&l, "died"),
        place: cells(&l, "place"),
        land: cells(&l, "land"),
        about,
        photos: all,
        works,
        prizes,
        named,
        friends,
        id,
    })
}

/// Whether someone of this name is among a work's people.
pub fn takes_part(d: &crate::details::Details, name: &str) -> bool {
    d.cast.iter().any(|p| same_name(&p.name, name)) || d.directors.iter().any(|n| same_name(n, name))
}

/// Whole years between two ISO days.
pub fn age(born: &str, until: &str) -> Option<i32> {
    let part = |d: &str| Some((d.get(..4)?.parse::<i32>().ok()?, d.get(5..10)?.to_string()));
    let ((y, d), (now, today)) = (part(born)?, part(until)?);
    Some(now - y - i32::from(today < d)).filter(|a| (0..130).contains(a))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run by hand, where the open sources can be reached: cargo test -p mawj-core real_people -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn real_people() {
        let net = Net::new().unwrap();
        let at = Places::default();
        for (name, work) in [("Tom Hanks", "tt0109830"), ("Bae Doona", ""), ("章子怡", ""), ("Bryan Cranston", "tt0903747")] {
            let t = std::time::Instant::now();
            println!("== {name}: by work {:?}, by name {:?}", by_work(&net, &at, name, work).await, by_name(&net, &at, name).await);
            match fetch(&net, &at, name, work, None).await {
                Ok(h) => {
                    println!("{:?} | {:?} | {:?} | {:?} {:?} | {:?} {:?} | named {} | {:?}", h.id, h.arabic, h.jobs, h.born, h.died, h.place, h.land, h.named, t.elapsed());
                    println!("about: {:?}", h.about.map(|a| a.chars().take(160).collect::<String>()));
                    println!("photos {}: {:?}", h.photos.len(), h.photos.iter().take(3).collect::<Vec<_>>());
                    for p in h.photos.iter().take(3) {
                        println!("  photo {:?}", net.picture(p).await.map(|b| b.len()));
                    }
                    println!("works {}: {:?}", h.works.len(), h.works.iter().take(12).map(|w| (&w.title.id, &w.title.kind, &w.title.name, &w.arabic, &w.title.year, w.fame)).collect::<Vec<_>>());
                    println!("series {}", h.works.iter().filter(|w| w.title.kind == "series").count());
                    println!("prizes {}: {:?}", h.prizes.len(), h.prizes.iter().take(5).collect::<Vec<_>>());
                    println!("friends: {:?}", h.friends.iter().map(|f| (&f.name, f.works, f.photo.is_some())).collect::<Vec<_>>());
                }
                Err(e) => println!("failed: {e}"),
            }
            if let Err(e) = facts(&net, &at, "Q2263").await {
                println!("facts: {e}");
            }
        }
    }

    #[test]
    fn reads_answers() {
        let body = r#"{"results":{"bindings":[
          {"imdb":{"value":"tt1"},"links":{"value":"9"},"en":{"value":"One"},"ar":{"value":"واحد"},"d":{"value":"1994-07-06T00:00:00Z"},"tv":{"value":"false"}},
          {"imdb":{"value":"tt2"},"links":{"value":"40"},"en":{"value":"Two"},"tv":{"value":"true"},"d":{"value":"-0044-01-01"}},
          {"imdb":{"value":"tt1"},"links":{"value":"3"},"en":{"value":"One again"}},
          {"imdb":{"value":"nm5"},"links":{"value":"3"},"en":{"value":"No work"}}]}}"#;
        let w = sorted_out(lines(body).iter().filter_map(|l| work(&Places::default(), l)).collect());
        assert_eq!(w.iter().map(|w| (w.title.id.as_str(), w.title.kind.as_str(), w.title.year.as_deref())).collect::<Vec<_>>(), [("tt2", "series", None), ("tt1", "movie", Some("1994"))]);
        assert_eq!(w[1].arabic.as_deref(), Some("واحد"));
        assert!(lines("<html>").is_empty());
    }

    #[test]
    fn picks_the_one_on_stage() {
        let body = r#"{"search":[{"id":"Q1","description":"village in Kent"},{"id":"Q2263","description":"American actor and filmmaker (born 1956)"}]}"#;
        assert_eq!(likely(body).as_deref(), Some("Q2263"));
        assert_eq!(likely(r#"{"search":[]}"#), None);
        assert_eq!(id_of("http://www.wikidata.org/entity/Q42").as_deref(), Some("Q42"));
        assert_eq!(id_of("http://x/entity/Q42} DELETE"), None);
        assert_eq!(quoted("a\"b\\\n"), "a\\\"b\\\\");
    }

    #[test]
    fn counts_years() {
        assert_eq!(age("1956-07-09", "2026-07-08"), Some(69));
        assert_eq!(age("1956-07-09", "2026-07-09"), Some(70));
        assert_eq!(age("x", "2026-07-09"), None);
    }

    #[test]
    fn keeps_only_portraits() {
        let one = |n: &str, mime: &str, w: i32| format!(r#""{n}":{{"title":"File:Tom Hanks {n}.jpg","imageinfo":[{{"mime":"{mime}","width":{w},"height":1000,"thumburl":"https://x/{n}.jpg"}}]}}"#);
        let body = format!(r#"{{"query":{{"pages":{{{},{},{}}}}}}}"#, one("1", "image/jpeg", 800), one("2", "image/png", 800), one("3", "image/jpeg", 4000));
        assert_eq!(shots(&body, "Tom Hanks"), ["https://x/1.jpg"]);
        assert!(shots(&body, "Bae Doona").is_empty());
        assert_eq!(trades("كاتب سيناريو|ممثل أفلام|كاتب|ممثل|منتج"), ["ممثل", "كاتب", "منتج"]);
    }
}
