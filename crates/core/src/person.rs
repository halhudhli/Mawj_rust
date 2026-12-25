//! Who someone in the cast is: the life, the works, the prizes and the people often worked with.
//! It comes from Wikidata, Wikipedia and Wikimedia Commons, which are open to all and need no key.

use crate::addon::encode;
use crate::films::{self, many, score, Films};
use crate::mate::same_name;
use crate::model::{text, Title};
use crate::net::Net;
use crate::translate::{arabic, foreign};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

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
    /// Its number in TMDB; movies and series are counted apart.
    #[serde(default)]
    pub film: Option<u64>,
    /// Whom they played, or what they did.
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub episodes: u32,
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
    /// The number TMDB knows them by.
    #[serde(default)]
    pub film: Option<u64>,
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
    let film = cell(l, if title.kind == "series" { "show" } else { "film" }).and_then(|n| n.parse().ok());
    Some(Work { title, arabic, fame: cell(l, "links").and_then(|n| n.parse().ok()).unwrap_or(0), film, ..Default::default() })
}

async fn works(net: &Net, at: &Places, id: &str) -> Vec<Work> {
    // The kind of a work is asked for by its kinds' kinds: series, miniseries, anime and so on.
    let q = format!(
        r#"SELECT ?imdb ?links (SAMPLE(?m0) AS ?film) (SAMPLE(?s0) AS ?show) (SAMPLE(?ar0) AS ?ar) (SAMPLE(?en0) AS ?en) (MIN(?d0) AS ?d) (SAMPLE(?t0) AS ?tv)
        WHERE {{ ?w {STAGE} wd:{id} ; wdt:P345 ?imdb ; wikibase:sitelinks ?links .
        FILTER NOT EXISTS {{ ?w wdt:P31 wd:Q21191270 }}
        OPTIONAL {{ ?w wdt:P4947 ?m0 }}
        OPTIONAL {{ ?w wdt:P4983 ?s0 }}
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
        film: None,
        id,
    })
}

// ------------------------------------------------------------ TMDB

/// «Q2263» or «tmdb:31».
fn film_number(id: Option<&str>) -> Option<u64> {
    id.and_then(films::own_number)
}

/// Someone as TMDB knows them: every work with the role in it, and the photos. It comes at once, and
/// what only the open sources have follows.
pub async fn career(net: &Net, f: &Films, name: &str, id: Option<&str>) -> Result<Human, String> {
    let number = match (film_number(id), id.filter(|i| is_id(i))) {
        (Some(n), _) => n,
        (None, Some(q)) => {
            let v = f.ask(net, &format!("find/{q}"), "&external_source=wikidata_id").await?;
            let n = many(&v, "person_results").next().and_then(|p| p.get("id")?.as_u64());
            n.ok_or("not found")?
        }
        (None, None) => {
            let v = f.ask(net, "search/person", &format!("&query={}", encode(name))).await?;
            let found = many(&v, "results").max_by(|a, b| popular(a).total_cmp(&popular(b))).and_then(|p| p.get("id")?.as_u64());
            found.ok_or("not found")?
        }
    };
    let path = format!("person/{number}");
    let more = format!("&language={}&append_to_response=combined_credits,images,external_ids,translations", f.language);
    let english = format!("person/{number}/combined_credits");
    let (v, en) = tokio::join!(f.ask(net, &path, &more), f.ask(net, &english, "&language=en"));
    Ok(read_career(f, number, name, &v?, &en.unwrap_or(Value::Null)))
}

/// Stories taken from Wikipedia by hand still carry the numbers of its notes: «[3]».
fn unnoted(story: String) -> String {
    let mut out = String::with_capacity(story.len());
    let mut rest = story.as_str();
    while let Some(at) = rest.find('[') {
        let inner = rest[at + 1..].split(']').next().unwrap_or("");
        let note = !inner.is_empty() && inner.chars().count() < 4 && inner.chars().all(char::is_numeric) && rest[at + 1..].len() > inner.len();
        let end = if note { at + inner.len() + 2 } else { at + 1 };
        out.push_str(&rest[..if note { at } else { end }]);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

fn popular(v: &Value) -> f64 {
    v.get("popularity").and_then(Value::as_f64).unwrap_or(0.0)
}

fn read_career(f: &Films, number: u64, tapped: &str, v: &Value, english: &Value) -> Human {
    let told = |land: &str, k: &str| v.get("translations").and_then(|t| many(t, "translations").filter(|t| text(t, "iso_639_1").as_deref() == Some(land)).find_map(|t| text(t.get("data")?, k)));
    let own = text(v, "name").unwrap_or_else(|| tapped.to_string());
    let arabic_name = Some(own.clone()).filter(|n| arabic(n)).or_else(|| told("ar", "name")).filter(|n| arabic(n));
    let latin = |n: &String| !arabic(n) && !foreign(n);
    let other = v.get("also_known_as").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(String::from).find(latin);
    let name = told("en", "name").filter(latin).or_else(|| Some(own.clone()).filter(latin)).or_else(|| Some(tapped.to_string()).filter(latin)).or(other).unwrap_or(own);
    let hers = usize::from(v.get("gender").and_then(Value::as_u64) == Some(1));
    let trade = text(v, "known_for_department").unwrap_or_default();
    let job = match trade.as_str() {
        "Acting" => ["ممثل", "ممثلة"],
        "Directing" => ["مخرج", "مخرجة"],
        "Writing" => ["كاتب", "كاتبة"],
        "Production" => ["منتج", "منتجة"],
        "Sound" => ["موسيقي", "موسيقية"],
        "Camera" => ["مصور", "مصورة"],
        "Editing" => ["مونتير", "مونتيرة"],
        "Creator" => ["صانع أعمال", "صانعة أعمال"],
        _ => ["", ""],
    }[hers];
    let mut photos: Vec<String> = Vec::new();
    let own_photo = text(v, "profile_path");
    let more = v.get("images").into_iter().flat_map(|i| many(i, "profiles")).filter_map(|p| text(p, "file_path"));
    for p in own_photo.into_iter().chain(more) {
        if let Some(p) = f.picture(Some(p), "h632").filter(|p| !photos.contains(p)) {
            photos.push(p);
        }
    }
    photos.truncate(24);
    let day = |k: &str| text(v, k).filter(|d| d.len() == 10);
    Human {
        id: v.get("external_ids").and_then(|e| text(e, "wikidata_id")).filter(|i| is_id(i)).unwrap_or_else(|| format!("tmdb:{number}")),
        name,
        arabic: arabic_name,
        jobs: Some(job.to_string()).filter(|j| !j.is_empty()).into_iter().collect(),
        born: day("birthday"),
        died: day("deathday"),
        about: told("ar", "biography").filter(|_| f.language == "ar").or_else(|| text(v, "biography")).or_else(|| told("en", "biography")).map(unnoted),
        photos,
        works: career_works(f, v.get("combined_credits").unwrap_or(&Value::Null), english, &trade, hers),
        film: Some(number),
        ..Default::default()
    }
}

/// Every work once, the best known first: how many rated it, and how large the part in it was.
fn career_works(f: &Films, credits: &Value, english: &Value, trade: &str, hers: usize) -> Vec<Work> {
    let key = |c: &Value| Some((text(c, "media_type")? == "tv", c.get("id")?.as_u64()?));
    let title = |c: &Value| text(c, "title").or_else(|| text(c, "name")).map(films::tidy);
    let latin: HashMap<(bool, u64), String> = many(english, "cast").chain(many(english, "crew")).filter_map(|c| Some((key(c)?, title(c)?))).collect();
    let mut out: Vec<(f64, Work)> = Vec::new();
    let mut seen: HashMap<(bool, u64), usize> = HashMap::new();
    let mut take = |c: &Value, role: Option<String>, share: f64| {
        let Some((series, film)) = key(c) else { return };
        let genres: Vec<u64> = c.get("genre_ids").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_u64).collect();
        // Talk shows and news are visits, not works.
        if c.get("adult").and_then(Value::as_bool) == Some(true) || genres.iter().any(|g| matches!(g, 10767 | 10763)) {
            return;
        }
        let episodes = c.get("episode_count").and_then(Value::as_u64).unwrap_or(0) as u32;
        if let Some(at) = seen.get(&(series, film)) {
            let (weight, w) = &mut out[*at];
            *weight = weight.max(c.get("vote_count").and_then(Value::as_f64).unwrap_or(0.0) * share);
            w.episodes = w.episodes.max(episodes);
            if let Some(r) = role {
                match &mut w.role {
                    Some(have) if !have.contains(&r) => *have = format!("{have}، {r}"),
                    None => w.role = Some(r),
                    _ => {}
                }
            }
            return;
        }
        let Some(own) = title(c) else { return };
        let told = Some(own.clone()).filter(|n| arabic(n));
        let name = latin.get(&(series, film)).filter(|n| !foreign(n)).cloned().or_else(|| Some(own.clone()).filter(|n| !foreign(n))).unwrap_or(own);
        let votes = c.get("vote_count").and_then(Value::as_f64).unwrap_or(0.0);
        let title = Title {
            id: format!("tmdb:{film}"),
            kind: if series { "series" } else { "movie" }.into(),
            name,
            poster: f.picture(text(c, "poster_path"), "w342"),
            background: f.picture(text(c, "backdrop_path"), "w1280"),
            year: text(c, if series { "first_air_date" } else { "release_date" }).filter(|d| d.len() == 10).map(|d| d[..4].to_string()),
            rating: score(c, 20).map(|r| format!("{r:.1}")),
            genres: genres.iter().filter_map(|g| genre(*g)).map(String::from).collect(),
            ..Default::default()
        };
        seen.insert((series, film), out.len());
        out.push((votes * share, Work { title, arabic: told, fame: votes as u32, film: Some(film), role, episodes }));
    };
    let plays = trade == "Acting" || trade.is_empty();
    for c in many(credits, "cast") {
        let role = text(c, "character");
        let low = role.as_deref().unwrap_or("").to_lowercase();
        if low.contains("archive footage") || ["self", "himself", "herself"].iter().any(|s| low.starts_with(s)) {
            continue;
        }
        let share = match (c.get("order").and_then(Value::as_u64), c.get("episode_count").and_then(Value::as_u64)) {
            (_, Some(n)) => (n as f64 / 8.0).min(1.0),
            (Some(n), _) if n < 5 => 1.0,
            (Some(n), _) if n < 12 => 0.5,
            _ => 0.15,
        };
        take(c, role.map(|r| r.replace("(voice)", "(صوت)").replace("(uncredited)", "").trim().to_string()).filter(|r| !r.is_empty()), if plays { share } else { share * 0.3 });
    }
    for c in many(credits, "crew") {
        let word = match text(c, "job").unwrap_or_default().as_str() {
            "Director" => ["إخراج", "إخراج"],
            "Creator" => ["ابتكار العمل", "ابتكار العمل"],
            "Writer" | "Screenplay" | "Teleplay" => ["كتابة", "كتابة"],
            "Original Music Composer" => ["موسيقى", "موسيقى"],
            "Director of Photography" => ["تصوير", "تصوير"],
            "Producer" if trade == "Production" => ["إنتاج", "إنتاج"],
            "Editor" if trade == "Editing" => ["مونتاج", "مونتاج"],
            _ => continue,
        }[hers];
        take(c, Some(word.into()), if plays { 0.3 } else { 1.0 });
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.into_iter().map(|o| o.1).collect()
}

fn genre(id: u64) -> Option<&'static str> {
    Some(match id {
        28 | 10759 => "Action",
        12 => "Adventure",
        16 => "Animation",
        35 => "Comedy",
        80 => "Crime",
        99 => "Documentary",
        18 => "Drama",
        10751 => "Family",
        14 => "Fantasy",
        36 => "History",
        27 => "Horror",
        10402 => "Music",
        9648 => "Mystery",
        10749 => "Romance",
        878 | 10765 => "Sci-Fi",
        53 => "Thriller",
        10752 | 10768 => "War",
        37 => "Western",
        _ => return None,
    })
}

/// What the open sources add to someone's career: the prizes, the place, the friends, and by which
/// ids the works are known everywhere else.
pub fn join(mut h: Human, open: Human) -> Human {
    let ids: HashMap<(bool, u64), &Work> = open.works.iter().filter_map(|w| Some(((w.title.kind == "series", w.film?), w))).collect();
    for w in &mut h.works {
        let Some(o) = w.film.and_then(|n| ids.get(&(w.title.kind == "series", n))) else { continue };
        w.title.id = o.title.id.clone();
        w.arabic = w.arabic.take().or(o.arabic.clone());
    }
    let said = |w: &Work| (w.title.name.to_lowercase(), w.title.year.clone());
    let more: Vec<Work> = open.works.iter().filter(|o| !h.works.iter().any(|w| w.title.id == o.title.id || (o.film.is_some() && o.film == w.film && o.title.kind == w.title.kind) || said(w) == said(o))).cloned().collect();
    // What only they have, and TMDB does not, stands last: most of it is short films and visits.
    h.works.extend(more.into_iter().filter(|w| w.film.is_none()));
    if !open.jobs.is_empty() {
        h.jobs = open.jobs;
    }
    h.id = open.id;
    h.arabic = h.arabic.or(open.arabic);
    h.born = h.born.or(open.born);
    h.died = h.died.or(open.died);
    (h.place, h.land) = (open.place, open.land);
    if !h.about.as_deref().is_some_and(arabic) {
        h.about = open.about.filter(|a| arabic(a) || h.about.is_none()).or(h.about);
    }
    h.photos.extend(open.photos);
    h.photos.truncate(30);
    (h.prizes, h.named) = (open.prizes, open.named);
    if open.friends.len() > h.friends.len() {
        h.friends = open.friends;
    }
    h
}

/// Who stands in the best known works again and again.
pub async fn company(net: &Net, f: &Films, h: &Human) -> Vec<Friend> {
    let mut met: HashMap<u64, Friend> = HashMap::new();
    let best: Vec<(u64, bool)> = h.works.iter().filter(|w| w.episodes != 1).filter_map(|w| Some((w.film?, w.title.kind == "series"))).take(24).collect();
    for some in best.chunks(6) {
        let asks: Vec<_> = some
            .iter()
            .map(|&(film, series)| {
                let (net, f) = (net.clone(), f.clone());
                tokio::spawn(async move { f.ask(&net, &format!("{}/{film}/credits", films::side(series)), &format!("&language={}", f.language)).await })
            })
            .collect();
        for a in asks {
            let Ok(Ok(v)) = a.await else { continue };
            for p in many(&v, "cast").take(25) {
                let (Some(id), Some(name)) = (p.get("id").and_then(Value::as_u64), text(p, "name")) else { continue };
                if Some(id) != h.film {
                    met.entry(id).or_insert_with(|| Friend { id: format!("tmdb:{id}"), name, photo: f.picture(text(p, "profile_path"), "w185"), works: 0 }).works += 1;
                }
            }
        }
    }
    let mut all: Vec<Friend> = met.into_values().filter(|f| f.works > 1).collect();
    all.sort_by(|a, b| b.works.cmp(&a.works).then_with(|| b.photo.is_some().cmp(&a.photo.is_some())).then_with(|| a.name.cmp(&b.name)));
    all.truncate(14);
    // A name only told in its own script is asked for in English.
    let asks: Vec<_> = all
        .iter()
        .enumerate()
        .filter(|(_, x)| foreign(&x.name))
        .map(|(at, x)| {
            let (net, f, n) = (net.clone(), f.clone(), films::own_number(&x.id).unwrap_or(0));
            (at, tokio::spawn(async move { f.ask(&net, &format!("person/{n}"), "&language=en").await }))
        })
        .collect();
    for (at, a) in asks {
        if let Some(n) = a.await.ok().and_then(Result::ok).and_then(|v| text(&v, "name")).filter(|n| !foreign(n)) {
            all[at].name = n;
        }
    }
    all
}

/// Finds the ids that add-ons know the works by, for those the open sources did not tell.
pub async fn settle(net: &Net, f: &Films, h: &mut Human) {
    let left: Vec<(usize, u64, bool)> = h.works.iter().enumerate().filter(|(_, w)| w.title.id.starts_with("tmdb:")).filter_map(|(i, w)| Some((i, w.film?, w.title.kind == "series"))).take(120).collect();
    for some in left.chunks(10) {
        let asks: Vec<_> = some
            .iter()
            .map(|&(at, film, series)| {
                let (net, f) = (net.clone(), f.clone());
                (at, tokio::spawn(async move { f.imdb(&net, film, series).await }))
            })
            .collect();
        for (at, a) in asks {
            if let Ok(Some(id)) = a.await {
                h.works[at].title.id = id;
            }
        }
    }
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

    /// Run by hand with the keys at hand: cargo test -p mawj-core real_fame -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn real_fame() {
        use crate::fame::{self, Hit, Stop};
        let net = Net::new().unwrap();
        let f = Films::new(&std::env::var("TMDB").unwrap_or_default(), "ar").expect("a key");
        let one = |n: &'static str| {
            let (net, f) = (net.clone(), f.clone());
            async move { career(&net, &f, n, None).await.unwrap() }
        };
        for q in ["توم هانكس", "Zhao Lusi", "محمد رمضان", "Bae Doona"] {
            println!("OK look {q} {:?}", fame::look(&net, &f, q).await.map(|h| h.into_iter().take(3).map(|h| (h.film, h.name, h.photo.is_some(), h.known)).collect::<Vec<_>>()));
        }
        let end = |h: &Human| Hit { film: h.film.unwrap(), name: h.name.clone(), ..Default::default() };
        for (a, b) in [("Tom Hanks", "Bae Doona"), ("Tom Hanks", "Zhao Lusi"), ("Bryan Cranston", "Cillian Murphy"), ("محمد رمضان", "Amr Diab")] {
            let t = std::time::Instant::now();
            let (x, y) = (one(a).await, one(b).await);
            let way = fame::way(&net, &f, &end(&x), &x.works, &end(&y), &y.works).await;
            println!("OK way {a} {b} {:?} {:?}", way.iter().map(|s| match s { Stop::Someone(h) => h.name.clone(), Stop::Shared(w) => format!("[{}]", fame::said(w, true)) }).collect::<Vec<_>>(), t.elapsed());
        }
        for n in ["Tom Hanks", "Bae Doona", "Zhao Lusi"] {
            let h = one(n).await;
            let t = std::time::Instant::now();
            println!("OK lands {n} {:?} {:?}", fame::lands(&net, &f, &h.works).await, t.elapsed());
            println!("OK stills {n} {:?}", fame::stills(&net, &Places::default(), &h.name).await.map(|s| (s.len(), s.into_iter().map(|s| (s.year, s.picture)).take(40).collect::<Vec<_>>())));
            let c = fame::credits(&net, &f, h.film.unwrap()).await.unwrap();
            println!("OK to come {n} of {}: {:?}", c.len(), c.iter().filter(|c| c.1.as_deref().is_some_and(|d| d > "2026-12-25")).map(|c| (&c.0.name, &c.1)).collect::<Vec<_>>());
            println!("OK marathon {:?} voiced {}", fame::marathon(&h, &|_| false).iter().map(|w| fame::said(w, true)).collect::<Vec<_>>(), h.works.iter().filter(|w| fame::voiced(w)).count());
        }
    }

    /// Run by hand with the keys at hand: cargo test -p mawj-core real_films -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn real_films() {
        let net = Net::new().unwrap();
        let dir = std::env::temp_dir().join("mawj-real-films");
        let disk = crate::cache::DiskCache::new(dir);
        let secret = |k: &str| std::env::var(k).unwrap_or_default();
        println!("== lengths {} {} {}", secret("TMDB").trim().len(), secret("OMDB").trim().len(), secret("LISTS").trim().len());
        let f = Films::new(&secret("TMDB"), "ar").expect("a key");
        let judges = crate::scores::Judges { omdb: crate::scores::key(&secret("OMDB")), mdblist: crate::scores::key(&secret("LISTS")), base: None };
        for (id, series) in [("tt0109830", false), ("tt0903747", true), ("tt0190332", false), ("tt10919420", true), ("tt15239678", false)] {
            let t = std::time::Instant::now();
            match f.work(&net, &disk, id, series).await {
                Ok(w) => {
                    println!("OK {id} {} / {:?} people {} photos {} {:?} {:?}", w.name, w.arabic, w.people.len(), w.people.iter().filter(|p| p.photo.is_some()).count(), w.age, t.elapsed());
                    println!("OK   about {:?}", w.about.map(|a| a.chars().take(70).collect::<String>()));
                    println!("OK   first {:?}", w.people.iter().take(7).map(|p| (&p.name, &p.role)).collect::<Vec<_>>());
                    println!("OK   facts {:?}", w.facts);
                    if series {
                        let s = f.season(&net, &disk, w.film, 1).await.map(|s| s.into_iter().take(3).map(|p| (p.number, p.name, p.minutes, p.rating)).collect::<Vec<_>>());
                        println!("OK   season {s:?}");
                        println!("OK   imdb season {:?}", judges.season(&net, &disk, id, 1).await);
                    }
                }
                Err(e) => println!("BAD {id} {e}"),
            }
            let (m, o) = (judges.mdblist(&net, id, series).await, judges.omdb(&net, &format!("&i={id}")).await);
            println!("OK   mdblist {:?}, omdb {:?}", m.as_ref().map(|m| many(m, "ratings").map(|r| format!("{}={}/{}", r["source"], r["value"], r["score"])).collect::<Vec<_>>()), o.as_ref().map(|o| o["Awards"].clone()));
            println!("OK   scores {:?}", judges.work(&net, &disk, id, series).await);
        }
        for name in ["توم هانكس", "Zhao Lusi", "محمد رمضان", "Bae Doona", "Christopher Nolan", "Zhang Ziyi", "Bryan Cranston"] {
            let t = std::time::Instant::now();
            match career(&net, &f, name, None).await {
                Ok(mut h) => {
                    let first = t.elapsed();
                    let open = fetch(&net, &Places::default(), name, "", Some(&h.id)).await;
                    println!("OK {name} {} {} / {:?} {:?} works {} photos {} about {} open {:?} {first:?}", h.id, h.name, h.arabic, h.jobs, h.works.len(), h.photos.len(), h.about.is_some(), open.as_ref().map(|o| (o.works.len(), o.works.iter().filter(|w| w.film.is_some()).count())));
                    if let Ok(o) = open {
                        h = join(h, o);
                    }
                    let friends = company(&net, &f, &h).await;
                    settle(&net, &f, &mut h).await;
                    println!("OK   after {:?}: works {}, without an id {}, friends {:?}", t.elapsed(), h.works.len(), h.works.iter().filter(|w| w.title.id.starts_with("tmdb:")).count(), friends.iter().take(5).map(|f| (&f.name, f.works)).collect::<Vec<_>>());
                    println!("OK   top {:?}", h.works.iter().take(10).map(|w| (&w.title.name, &w.arabic, &w.role, &w.title.year)).collect::<Vec<_>>());
                }
                Err(e) => println!("BAD {name} {e}"),
            }
        }
    }

    #[test]
    fn notes_leave_the_story() {
        assert_eq!(unnoted("ممثل أمريكي.[٣]\n\n[12] ولد في [كاليفورنيا] عام 1956[".into()), "ممثل أمريكي.\nولد في [كاليفورنيا] عام 1956[");
    }

    #[test]
    fn a_career() {
        let f = Films::new("abc", "ar").unwrap();
        let v = serde_json::json!({"name":"تشاو لوسي","gender":1,"known_for_department":"Acting","birthday":"1998-11-09","profile_path":"/a.jpg","images":{"profiles":[{"file_path":"/a.jpg"},{"file_path":"/b.jpg"}]},
            "external_ids":{"wikidata_id":"Q55697066"},"translations":{"translations":[{"iso_639_1":"en","data":{"name":"","biography":"An actress."}}]},"also_known_as":["赵露思","Zhao Lusi"],
            "combined_credits":{"cast":[
              {"id":1,"media_type":"tv","name":"星汉灿烂","vote_count":100,"vote_average":8.1,"character":"Cheng Shaoshang","episode_count":56,"first_air_date":"2022-07-05","genre_ids":[18]},
              {"id":2,"media_type":"tv","name":"Talk","vote_count":900,"character":"Self","genre_ids":[10767]},
              {"id":3,"media_type":"movie","title":"فيلم كبير","vote_count":300,"character":"Girl","order":30,"release_date":"2020-01-01"}],
              "crew":[{"id":3,"media_type":"movie","title":"فيلم كبير","job":"Director","vote_count":300}]}});
        let en = serde_json::json!({"cast":[{"id":1,"media_type":"tv","name":"Love Like the Galaxy"},{"id":3,"media_type":"movie","title":"Big Film"}]});
        let mut h = read_career(&f, 9, "Zhao Lusi", &v, &en);
        assert_eq!((h.name.as_str(), h.arabic.as_deref(), h.id.as_str(), h.jobs[0].as_str(), h.photos.len()), ("Zhao Lusi", Some("تشاو لوسي"), "Q55697066", "ممثلة", 2));
        assert_eq!(h.works.iter().map(|w| (w.title.name.as_str(), w.role.as_deref(), w.title.rating.as_deref())).collect::<Vec<_>>(), [("Love Like the Galaxy", Some("Cheng Shaoshang"), Some("8.1")), ("Big Film", Some("Girl، إخراج"), None)]);
        let known = |id: &str, film, name: &str| Work { title: Title { id: id.into(), kind: "series".into(), name: name.into(), ..Default::default() }, film, ..Default::default() };
        let open = Human { id: "Q55697066".into(), works: vec![known("tt1", Some(1), "x"), known("tt5", None, "Only There")], named: 3, ..Default::default() };
        h = join(h, open);
        assert_eq!(h.works.iter().map(|w| w.title.id.as_str()).collect::<Vec<_>>(), ["tt1", "tmdb:3", "tt5"]);
        assert_eq!((h.named, h.about.as_deref()), (3, Some("An actress.")));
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
