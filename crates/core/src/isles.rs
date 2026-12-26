//! «الجزر»: places that gather works from anywhere — those of the account, and a few that come with the app.

use crate::addon::{self, catalog_url, Manifest};
use crate::cache::DiskCache;
use crate::films::Films;
use crate::model::{text, Title};
use crate::net::Net;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One list inside an island.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Source {
    Addon { addon: String, kind: String, catalog: String, genre: Option<String> },
    /// A path of TMDB, what follows it, and where in the answer the works are.
    Films { path: String, more: String, key: String, series: Option<bool> },
    Trakt { list: u64, series: bool },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Isle {
    pub id: String,
    pub name: String,
    pub mark: String,
    pub cover: Option<String>,
    /// Each list with its name.
    pub lists: Vec<(String, Source)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sea {
    pub id: String,
    pub name: String,
    pub isles: Vec<Isle>,
}

fn films(path: &str, more: String, series: bool) -> Source {
    Source::Films { path: path.into(), more, key: "results".into(), series: Some(series) }
}

/// Films and series of the same choice, the best known first.
fn both(film: String, show: String) -> Vec<(String, Source)> {
    let best = "&sort_by=popularity.desc&vote_count.gte=60";
    let mut out = Vec::new();
    if !show.is_empty() {
        out.push(("مسلسلات".to_string(), films("discover/tv", format!("{show}{best}&without_genres=10763,10764,10766,10767"), true)));
    }
    if !film.is_empty() {
        out.push(("أفلام".to_string(), films("discover/movie", format!("{film}{best}"), false)));
    }
    out
}

/// The islands that come with the app.
pub fn own() -> Vec<Sea> {
    let sea = |id: &str, name: &str, isles: Vec<Isle>| Sea { id: id.into(), name: name.into(), isles };
    let isle = |sea: &str, n: usize, name: &str, lists| Isle { id: format!("{sea}:{n}"), name: name.into(), lists, ..Default::default() };
    // The channel's number for series, and the service's number for films.
    const HOUSES: &[(&str, u32, u32)] = &[("Netflix", 213, 8), ("Apple TV+", 2552, 350), ("HBO", 49, 1899), ("Disney+", 2739, 337), ("Prime Video", 1024, 9), ("Hulu", 453, 15), ("Paramount+", 4330, 531), ("Peacock", 3353, 386)];
    const MAKERS: &[(&str, u32)] = &[("A24", 41077), ("Studio Ghibli", 10342), ("Pixar", 3), ("Marvel Studios", 420), ("Lucasfilm", 1), ("DreamWorks", 521), ("Blumhouse", 3172), ("Warner Bros", 174)];
    const LANDS: &[(&str, &str)] = &[("كوريا", "ko"), ("اليابان", "ja"), ("تركيا", "tr"), ("إسبانيا", "es"), ("فرنسا", "fr"), ("إيطاليا", "it"), ("ألمانيا", "de")];
    vec![
        sea("houses", "منصات البث", HOUSES.iter().enumerate().map(|(i, h)| isle("houses", i, h.0, both(format!("&watch_region=US&with_watch_providers={}", h.2), format!("&with_networks={}", h.1)))).collect()),
        sea("makers", "استوديوهات", MAKERS.iter().enumerate().map(|(i, m)| isle("makers", i, m.0, both(format!("&with_companies={}", m.1), String::new()))).collect()),
        sea("lands", "السينما العالمية", LANDS.iter().enumerate().map(|(i, l)| isle("lands", i, l.0, both(format!("&with_original_language={}", l.1), format!("&with_original_language={}", l.1)))).collect()),
        // Films and series do not share all the kinds of story.
        sea("true", "وثائقيات", [("الجريمة", "99,80", "99,80"), ("التاريخ", "99,36", "99,10768"), ("الموسيقى", "99,10402", ""), ("العائلة", "99,10751", "99,10751")].iter().enumerate().map(|(i, (n, film, show))| {
            let of = |g: &str| if g.is_empty() { String::new() } else { format!("&with_genres={g}") };
            isle("true", i, n, both(of(film), of(show)).into_iter().map(|(n, s)| (n, few(s))).collect())
        }).collect()),
    ]
}

/// Where few have voted, few are asked for.
fn few(s: Source) -> Source {
    match s {
        Source::Films { path, more, key, series } => Source::Films { path, more: more.replace("&vote_count.gte=60", "&vote_count.gte=5"), key, series },
        s => s,
    }
}

/// What the account keeps, as the apps of Nuvio write it.
pub fn read(v: &Value) -> Vec<Sea> {
    let list = v.as_array().cloned().unwrap_or_default();
    list.iter()
        .filter_map(|c| {
            let isles: Vec<Isle> = c.get("folders")?.as_array()?.iter().filter_map(isle).collect();
            (!isles.is_empty()).then(|| Sea { id: text(c, "id").unwrap_or_default(), name: text(c, "title").unwrap_or_default(), isles })
        })
        .collect()
}

fn isle(f: &Value) -> Option<Isle> {
    let lists = ["sources", "catalogSources"].iter().find_map(|k| f.get(*k)?.as_array().filter(|a| !a.is_empty())).cloned().unwrap_or_default();
    let lists: Vec<(String, Source)> = lists.iter().filter_map(source).collect();
    if lists.is_empty() {
        return None;
    }
    let picture = |k: &str| text(f, k).filter(|u| u.starts_with("http"));
    Some(Isle { id: text(f, "id")?, name: text(f, "title")?, mark: text(f, "coverEmoji").unwrap_or_default(), cover: picture("coverImageUrl").or_else(|| picture("heroBackdropUrl")), lists })
}

fn source(s: &Value) -> Option<(String, Source)> {
    let series = matches!(text(s, "mediaType").unwrap_or_default().to_lowercase().as_str(), "tv" | "series");
    let name = text(s, "title");
    let side = if series { "مسلسلات" } else { "أفلام" };
    match text(s, "provider").unwrap_or_default().to_lowercase().as_str() {
        "trakt" => Some((name.unwrap_or(side.into()), Source::Trakt { list: s.get("traktListId")?.as_u64()?, series })),
        "tmdb" => {
            let id = s.get("tmdbId").and_then(Value::as_u64);
            let sort = text(s, "sortBy").filter(|b| b != "original").unwrap_or("popularity.desc".into());
            // A series has another word for the day it began.
            let sort = if series { sort.replace("primary_release_date", "first_air_date") } else { sort.replace("first_air_date", "primary_release_date") };
            let find = if series { "discover/tv" } else { "discover/movie" };
            let made = match text(s, "tmdbSourceType")?.to_uppercase().as_str() {
                "LIST" => Source::Films { path: format!("list/{}", id?), more: String::new(), key: "items".into(), series: None },
                "COLLECTION" => Source::Films { path: format!("collection/{}", id?), more: String::new(), key: "parts".into(), series: Some(false) },
                "COMPANY" => films(find, format!("&with_companies={}&sort_by={sort}{}", id?, filters(s, series)), series),
                "NETWORK" => films("discover/tv", format!("&with_networks={}&sort_by={}{}", id?, sort.replace("primary_release_date", "first_air_date"), filters(s, true)), true),
                "PERSON" => Source::Films { path: format!("person/{}/{}", id?, if series { "tv_credits" } else { "movie_credits" }), more: String::new(), key: "cast".into(), series: Some(series) },
                "DIRECTOR" => Source::Films { path: format!("person/{}/{}", id?, if series { "tv_credits" } else { "movie_credits" }), more: String::new(), key: "crew".into(), series: Some(series) },
                _ => films(find, format!("&sort_by={sort}{}", filters(s, series)), series),
            };
            Some((name.unwrap_or(side.into()), made))
        }
        _ => {
            let genre = text(s, "genre").filter(|g| !g.eq_ignore_ascii_case("none"));
            let kind = text(s, "type")?;
            let name = genre.as_deref().map(|g| crate::arabic::genre(g).to_string()).unwrap_or_else(|| crate::arabic::kind(&kind).to_string());
            Some((name, Source::Addon { addon: text(s, "addonId")?, catalog: text(s, "catalogId")?, kind, genre }))
        }
    }
}

fn filters(s: &Value, series: bool) -> String {
    let Some(f) = s.get("filters") else { return String::new() };
    let day = if series { "first_air_date" } else { "primary_release_date" };
    let year = if series { "first_air_date_year" } else { "primary_release_year" };
    let pairs = [
        ("withGenres", "with_genres".to_string()), ("withoutGenres", "without_genres".into()), ("releaseDateGte", format!("{day}.gte")), ("releaseDateLte", format!("{day}.lte")),
        ("voteAverageGte", "vote_average.gte".into()), ("voteAverageLte", "vote_average.lte".into()), ("voteCountGte", "vote_count.gte".into()), ("withOriginalLanguage", "with_original_language".into()),
        ("withOriginCountry", "with_origin_country".into()), ("withKeywords", "with_keywords".into()), ("withoutKeywords", "without_keywords".into()), ("withCompanies", "with_companies".into()),
        ("withoutCompanies", "without_companies".into()), ("withNetworks", "with_networks".into()), ("year", year.into()), ("watchRegion", "watch_region".into()), ("withWatchProviders", "with_watch_providers".into()),
        ("withoutWatchProviders", "without_watch_providers".into()),
    ];
    pairs.iter().filter_map(|(k, q)| Some(format!("&{q}={}", addon::encode(&text(f, k)?)))).collect()
}

const DAY: std::time::Duration = std::time::Duration::from_secs(12 * 3600);

/// «أفضل 10»: what most people watch today.
pub async fn ten(net: &Net, disk: &DiskCache, f: &Films, series: bool) -> Result<Vec<Title>, String> {
    let side = crate::films::side(series);
    crate::films::kept(disk, &format!("ten:{side}:{}", f.language), DAY / 2, async {
        let (mut list, _) = f.listed(net, &format!("trending/{side}/day"), "", "results", Some(series), 1).await?;
        list.truncate(10);
        Ok(list)
    })
    .await
}

/// «لأنه تمت مشاهدة…»: what those who liked a work liked too.
pub async fn because(net: &Net, disk: &DiskCache, f: &Films, id: &str, series: bool) -> Result<Vec<Title>, String> {
    crate::films::kept(disk, &format!("because:{id}:{}", f.language), DAY * 4, async {
        let (n, series) = f.number(net, id, series).await?;
        Ok(f.listed(net, &format!("{}/{n}/recommendations", crate::films::side(series)), "", "results", Some(series), 1).await?.0)
    })
    .await
}

/// What a list needs to be asked.
#[derive(Clone)]
pub struct Askers {
    pub net: Net,
    pub films: Option<Films>,
    pub manifests: Vec<Manifest>,
    /// The app's own number at Trakt, for its open lists.
    pub trakt: Option<String>,
}

impl Askers {
    /// One page of a list, counted from 1, and whether more follows. `had` is how many came before.
    pub async fn page(&self, s: &Source, page: u32, had: usize) -> Result<(Vec<Title>, bool), String> {
        match s {
            Source::Films { path, more, key, series } => {
                let f = self.films.as_ref().ok_or("مفتاح TMDB غير موجود في هذه النسخة")?;
                let (mut list, mut next) = f.listed(&self.net, path, more, key, *series, page).await?;
                // Someone's whole career, or a collection, comes at once and in no order.
                if key == "cast" || key == "crew" {
                    let mut seen = std::collections::HashSet::new();
                    list.retain(|t| seen.insert(t.id.clone()));
                    list.sort_by(|a, b| b.year.cmp(&a.year));
                    next = false;
                }
                Ok((list, next))
            }
            Source::Addon { addon, kind, catalog, genre } => {
                let m = self.manifests.iter().find(|m| m.id == *addon).ok_or("الإضافة غير مثبّتة")?;
                let url = catalog_url(&m.base, kind, catalog, genre.as_deref());
                let url = if had == 0 { url } else {
                    let base = url.trim_end_matches(".json");
                    format!("{base}{}skip={had}.json", if genre.is_some() { '&' } else { '/' })
                };
                let list = addon::parse_page(&self.net.text(&url).await?, 200)?;
                let more = !list.is_empty();
                Ok((list, more))
            }
            Source::Trakt { list, series } => {
                let key = self.trakt.as_deref().ok_or("مفتاح Trakt غير موجود في هذه النسخة")?;
                let kind = if *series { "show" } else { "movie" };
                let url = format!("https://api.trakt.tv/lists/{list}/items/{kind}?extended=full&page={page}&limit=60");
                let (status, v) = self.net.talk("GET", &url, &[("trakt-api-key", key), ("trakt-api-version", "2")], crate::net::Body::None).await?;
                if status != 200 {
                    return Err(format!("HTTP {status}"));
                }
                let all = v.as_array().cloned().unwrap_or_default();
                Ok((all.iter().filter_map(|i| crate::trakt::title(i.get(kind)?, *series)).collect(), all.len() == 60))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_what_the_account_keeps() {
        let v = json!([{"id":"c1","title":"مختارات","folders":[
            {"id":"f1","title":"أكشن","coverEmoji":"🔥","coverImageUrl":"https://x/a.jpg","sources":[
                {"provider":"addon","addonId":"org.a","type":"movie","catalogId":"top","genre":"Action"},
                {"provider":"tmdb","tmdbSourceType":"DISCOVER","mediaType":"tv","title":"كوري","sortBy":"primary_release_date.desc","filters":{"withOriginalLanguage":"ko","voteCountGte":20,"year":2024}},
                {"provider":"trakt","traktListId":77,"mediaType":"movie"}, {"provider":"tmdb","tmdbSourceType":"LIST"}]},
            {"id":"f2","title":"قديم","catalogSources":[{"addonId":"org.a","type":"series","catalogId":"top"}]}, {"id":"f3","title":"فارغ","sources":[]}]},
            {"id":"c2","title":"بلا جزر","folders":[]}]);
        let s = read(&v);
        assert_eq!((s.len(), s[0].isles.len(), s[0].isles[0].lists.len()), (1, 2, 3));
        assert_eq!(s[0].isles[0].lists[0].0, "أكشن");
        let Source::Films { path, more, .. } = &s[0].isles[0].lists[1].1 else { panic!() };
        assert_eq!(path, "discover/tv");
        assert!(more.contains("sort_by=first_air_date.desc") && more.contains("&first_air_date_year=2024") && more.contains("&vote_count.gte=20"), "{more}");
        assert_eq!(s[0].isles[0].lists[2].1, Source::Trakt { list: 77, series: false });
        let ids: Vec<String> = own().iter().flat_map(|s| s.isles.iter().map(|i| i.id.clone())).collect();
        assert_eq!(ids.iter().collect::<std::collections::HashSet<_>>().len(), ids.len());
    }
}
