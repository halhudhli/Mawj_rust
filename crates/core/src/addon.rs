//! The add-on protocol: manifests and catalog pages.

use crate::account::RowChoice;
use crate::arabic;
use crate::model::{text, Title};
use serde_json::Value;
use std::collections::HashSet;

/// Installed on first launch, as in the original app.
pub const DEFAULT_ADDONS: &[&str] = &["https://v3-cinemeta.strem.io/manifest.json"];

/// How many titles a row shows.
pub const ROW_LIMIT: usize = 18;

#[derive(Clone, Debug, PartialEq)]
pub struct Catalog {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub genres: Vec<String>,
    /// A catalog that cannot be opened without a choice (a year, a search word) is not a home row.
    pub needs_choice: bool,
    pub searches: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub base: String,
    pub catalogs: Vec<Catalog>,
    /// What follows the "?" in the add-on's address; some keep their settings there.
    pub query: String,
    pub resources: Vec<Resource>,
}

/// One thing an add-on can do (describe, play, subtitle), for which types and ids.
#[derive(Clone, Debug, PartialEq)]
pub struct Resource {
    pub name: String,
    pub kinds: Vec<String>,
    pub starts: Vec<String>,
}

impl Manifest {
    pub fn describes(&self, kind: &str, id: &str) -> bool {
        self.offers("meta", kind, id)
    }

    /// Where to ask for one of its resources.
    pub fn address(&self, name: &str, kind: &str, id: &str) -> String {
        let end = if self.query.is_empty() { String::new() } else { format!("?{}", self.query) };
        format!("{}/{name}/{}/{}.json{end}", self.base, encode(kind), encode(id))
    }

    pub fn offers(&self, name: &str, kind: &str, id: &str) -> bool {
        self.resources
            .iter()
            .any(|d| d.name == name && d.kinds.iter().any(|k| k == kind) && (d.starts.is_empty() || d.starts.iter().any(|s| id.starts_with(s.as_str()))))
    }
}

fn words(v: &Value, key: &str) -> Vec<String> {
    v.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// One row to ask for.
#[derive(Clone, Debug, PartialEq)]
pub struct RowRequest {
    pub key: String,
    pub title: String,
    pub kind: String,
    pub url: String,
    /// The add-on's name, shown when two rows would otherwise be called the same.
    pub from: String,
}

pub fn parse_manifest(url: &str, body: &str) -> Result<Manifest, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let id = text(&v, "id").ok_or("manifest without an id")?;
    let base = url.split('?').next().unwrap_or(url).trim_end_matches("/manifest.json").to_string();
    let list = v.get("catalogs").and_then(Value::as_array).cloned().unwrap_or_default();
    let catalogs = list
        .iter()
        .filter_map(|c| {
            let kind = text(c, "type")?;
            let cid = text(c, "id")?;
            let extra = c.get("extra").and_then(Value::as_array).cloned().unwrap_or_default();
            let required_new = extra.iter().any(|e| e.get("isRequired").and_then(Value::as_bool) == Some(true));
            let required_old = c.get("extraRequired").and_then(Value::as_array).is_some_and(|a| !a.is_empty());
            let options = extra
                .iter()
                .find(|e| text(e, "name").as_deref() == Some("genre"))
                .and_then(|e| e.get("options"))
                .or_else(|| c.get("genres"))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|g| g.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            Some(Catalog {
                name: text(c, "name").unwrap_or_else(|| cid.clone()),
                kind,
                id: cid,
                genres: options,
                needs_choice: required_new || required_old,
                searches: extra.iter().any(|e| text(e, "name").as_deref() == Some("search"))
                    || c.get("extraSupported").and_then(Value::as_array).is_some_and(|a| a.iter().any(|x| x.as_str() == Some("search"))),
            })
        })
        .collect();
    // A resource is either just its name, and then follows the manifest's own types and ids, or an
    // object with types and ids of its own.
    let resources = v
        .get("resources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| match r {
            Value::String(s) => Some(Resource { name: s.clone(), kinds: words(&v, "types"), starts: words(&v, "idPrefixes") }),
            Value::Object(_) => Some(Resource {
                name: text(r, "name")?,
                kinds: if r.get("types").is_some() { words(r, "types") } else { words(&v, "types") },
                starts: if r.get("idPrefixes").is_some() { words(r, "idPrefixes") } else { words(&v, "idPrefixes") },
            }),
            _ => None,
        })
        .collect();
    Ok(Manifest { resources, query: url.split_once('?').map(|q| q.1.to_string()).unwrap_or_default(), name: text(&v, "name").unwrap_or_else(|| id.clone()), id, base, catalogs })
}

pub fn parse_page(body: &str, limit: usize) -> Result<Vec<Title>, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let metas = v.get("metas").and_then(Value::as_array).ok_or("no metas in the answer")?;
    let mut seen = HashSet::new();
    Ok(metas.iter().filter_map(Title::from_json).filter(|t| seen.insert(t.key())).take(limit).collect())
}

/// Percent-encodes one path segment.
pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            // Episode ids look like "tt1:2:3", and add-ons expect to see them so.
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b':' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn catalog_url(base: &str, kind: &str, id: &str, genre: Option<&str>) -> String {
    let head = format!("{base}/catalog/{}/{}", encode(kind), encode(id));
    match genre {
        Some(g) => format!("{head}/genre={}.json", encode(g)),
        None => format!("{head}.json"),
    }
}

/// The home rows: every catalog that opens without a choice, in the add-ons' own order.
pub fn home_rows(manifests: &[Manifest]) -> Vec<RowRequest> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut urls: HashSet<String> = HashSet::new();
    manifests
        .iter()
        .flat_map(|m| m.catalogs.iter().filter(|c| !c.needs_choice).map(move |c| (m, c)))
        .map(|(m, c)| RowRequest {
            key: format!("{}:{}:{}", m.id, c.kind, c.id),
            title: arabic::row_title(&c.name, &c.kind),
            kind: c.kind.clone(),
            url: catalog_url(&m.base, &c.kind, &c.id, None),
            from: m.name.clone(),
        })
        // Only the very same catalog is left out. One add-on set up twice has the same keys, so the
        // later one's are numbered.
        .filter(|r| urls.insert(r.url.clone()))
        .map(|mut r| {
            let first = r.key.clone();
            let mut n = 1;
            while !seen.insert(r.key.clone()) {
                n += 1;
                r.key = format!("{first}{AGAIN}{n}");
            }
            r
        })
        .collect()
}

/// Stands between a key and its number; no add-on writes it.
const AGAIN: char = '\u{1}';

/// Rows that would be called the same say which add-on each comes from.
pub fn tell_apart(rows: &mut [RowRequest]) {
    let mut count: std::collections::HashMap<String, usize> = Default::default();
    for r in rows.iter() {
        *count.entry(r.title.to_lowercase()).or_default() += 1;
    }
    for r in rows.iter_mut().filter(|r| count.get(&r.title.to_lowercase()).is_some_and(|n| *n > 1)) {
        r.title = format!("{} · {}", r.title, r.from);
    }
}

/// Applies the account's choices: each row with whether it is shown, in the account's order and
/// under its names; rows it does not know yet come after them.
pub fn arrange(rows: Vec<RowRequest>, choices: &[RowChoice]) -> Vec<(RowRequest, bool)> {
    let mut out: Vec<(i32, RowRequest, bool)> = rows
        .into_iter()
        .map(|mut r| {
            let first = r.key.split(AGAIN).next().unwrap_or_default();
            let Some(c) = choices.iter().find(|c| format!("{}:{}:{}", c.addon_id, c.kind, c.catalog_id) == first) else { return (i32::MAX, r, true) };
            if !c.custom_title.trim().is_empty() {
                r.title = c.custom_title.trim().to_string();
            }
            (c.order, r, c.enabled)
        })
        .collect();
    out.sort_by_key(|r| r.0);
    out.into_iter().map(|(_, r, on)| (r, on)).collect()
}

/// Every catalog that can be searched, in the add-ons' order.
pub fn search_rows(manifests: &[Manifest], words: &str) -> Vec<RowRequest> {
    let mut kinds: HashSet<&str> = HashSet::new();
    let mut out = Vec::new();
    for m in manifests {
        for c in m.catalogs.iter().filter(|c| c.searches) {
            let kind = arabic::kind(&c.kind);
            // The first add-on needs no name beside it; the others are told apart by theirs.
            let title = if kinds.insert(c.kind.as_str()) { kind.to_string() } else { format!("{kind} · {}", m.name) };
            out.push(RowRequest {
                key: format!("search:{}:{}:{}", m.id, c.kind, c.id),
                title,
                kind: c.kind.clone(),
                url: format!("{}/catalog/{}/{}/search={}.json", m.base, encode(&c.kind), encode(&c.id), encode(words)),
                from: m.name.clone(),
            });
        }
    }
    out
}

pub const GENRES: &[&str] = &[
    "Action", "Comedy", "Drama", "Thriller", "Sci-Fi", "Mystery", "Crime", "Adventure", "Animation",
    "Family", "Horror", "Romance", "Documentary", "History",
];

/// The genre rows of the films or series page, taken from the first catalog that offers genres.
pub fn genre_rows(manifests: &[Manifest], kind: &str) -> Vec<RowRequest> {
    const WANTED: &[&str] = GENRES;
    manifests
        .iter()
        .flat_map(|m| m.catalogs.iter().map(move |c| (m, c)))
        .find(|(_, c)| c.kind == kind && !c.needs_choice && WANTED.iter().any(|w| c.genres.iter().any(|g| g == w)))
        .map(|(m, c)| {
            WANTED
                .iter()
                .filter(|w| c.genres.iter().any(|g| g == *w))
                .map(|w| RowRequest {
                    key: format!("{}:{}:{}:{w}", m.id, c.kind, c.id),
                    title: arabic::genre(w).to_string(),
                    kind: kind.to_string(),
                    url: catalog_url(&m.base, &c.kind, &c.id, Some(w)),
                    from: m.name.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(rows: Vec<RowRequest>, choices: &[RowChoice]) -> Vec<RowRequest> {
        arrange(rows, choices).into_iter().filter(|r| r.1).map(|r| r.0).collect()
    }

    const MANIFEST: &str = r#"{"id":"x.meta","name":"X","catalogs":[
      {"type":"movie","id":"top","name":"Popular","extra":[{"name":"genre","options":["Action","Drama","Odd"]},{"name":"skip"}]},
      {"type":"movie","id":"year","name":"New","extra":[{"name":"genre","isRequired":true,"options":["2026"]}]},
      {"type":"series","id":"top","name":"Popular","extraRequired":[]},
      {"type":"series","id":"cal","name":"Cal","extraRequired":["ids"]},
      {"type":"movie"}]}"#;

    #[test]
    fn home_rows_skip_catalogs_that_need_a_choice() {
        let m = parse_manifest("https://a.b/c/manifest.json?x=1", MANIFEST).unwrap();
        assert_eq!(m.base, "https://a.b/c");
        let rows = home_rows(&[m.clone()]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].url, "https://a.b/c/catalog/movie/top.json");
        assert_ne!(rows[0].title, rows[1].title);
        let g = genre_rows(&[m], "movie");
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].url, "https://a.b/c/catalog/movie/top/genre=Action.json");
        assert_eq!(g[0].title, "أكشن");
    }

    #[test]
    fn searching_asks_only_those_who_can() {
        let body = r#"{"id":"x","name":"X","catalogs":[{"type":"movie","id":"top","extra":[{"name":"search"}]},{"type":"series","id":"s","extraSupported":["search"]},{"type":"movie","id":"no"}]}"#;
        let a = parse_manifest("https://a.b/manifest.json", body).unwrap();
        let mut b = parse_manifest("https://c.d/manifest.json", body).unwrap();
        b.name = "Y".into();
        let r = search_rows(&[a, b], "la mer");
        assert_eq!(r.len(), 4);
        assert_eq!(r[0].url, "https://a.b/catalog/movie/top/search=la%20mer.json");
        assert!(r[2].title.ends_with("Y") && !r[0].title.contains('·'));
    }

    #[test]
    fn page_drops_broken_and_repeated_entries() {
        let body = r#"{"metas":[{"id":"1","type":"movie","name":"A","releaseInfo":2026,"imdbRating":null},
          {"id":"1","type":"movie","name":"A again"},{"id":"2","type":"movie"},null,
          {"id":"3","type":"movie","name":"C","poster":"","genre":["Drama"]}]}"#;
        let p = parse_page(body, 10).unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].year.as_deref(), Some("2026"));
        assert_eq!(p[1].poster, None);
        assert_eq!(p[1].genres, ["Drama"]);
        assert!(parse_page("<html>", 10).is_err());
    }

    #[test]
    fn account_choices_arrange_the_rows() {
        let m = parse_manifest("https://a.b/manifest.json", &MANIFEST.replacen('{', r#"{"types":["movie"],"idPrefixes":["tt"],"resources":["catalog","meta",{"name":"meta","types":["series"],"idPrefixes":["kitsu"]}],"#, 1)).unwrap();
        assert!(m.describes("movie", "tt1") && !m.describes("movie", "kitsu:1") && m.describes("series", "kitsu:1"));
        let pick = |kind: &str, order, enabled, custom: &str| RowChoice {
            addon_id: "x.meta".into(), kind: kind.into(), catalog_id: "top".into(), enabled, order, custom_title: custom.into(),
        };
        let r = shown(home_rows(&[m.clone()]), &[pick("series", 0, true, "مسلسلاتي"), pick("movie", 1, true, "")]);
        assert_eq!(r.iter().map(|r| r.kind.as_str()).collect::<Vec<_>>(), ["series", "movie"]);
        assert_eq!(r[0].title, "مسلسلاتي");
        assert_eq!(shown(home_rows(&[m]), &[pick("movie", 0, false, "")]).len(), 1);
    }

    #[test]
    fn rows_of_one_name_are_all_kept() {
        let body = |name: &str| format!(r#"{{"id":"x","name":"{name}","catalogs":[{{"type":"movie","id":"top","name":"Popular"}},{{"type":"movie","id":"new","name":"New"}}]}}"#);
        let a = parse_manifest("https://a.b/manifest.json", &body("One")).unwrap();
        let b = parse_manifest("https://a.b/second/manifest.json", &body("Two")).unwrap();
        // The same address twice is one add-on.
        let mut r = shown(home_rows(&[a.clone(), b, a]), &[RowChoice { addon_id: "x".into(), kind: "movie".into(), catalog_id: "new".into(), enabled: false, order: 0, custom_title: String::new() }]);
        assert_eq!(r.len(), 2);
        assert_ne!(r[0].key, r[1].key);
        tell_apart(&mut r);
        assert!(r[0].title.ends_with("· One") && r[1].title.ends_with("· Two"));
        tell_apart(&mut r[..1]);
        assert_eq!(r[0].title.matches("One").count(), 1);
    }

    #[test]
    fn segments_are_encoded() {
        assert_eq!(encode("Sci-Fi & é"), "Sci-Fi%20%26%20%C3%A9");
    }
}
