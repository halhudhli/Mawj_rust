//! The rest of a work's page: its clips and pictures, who paid for it, the works it belongs with,
//! what viewers wrote, and where it is shown.

use crate::cache::DiskCache;
use crate::films::{kept, many, score, side, tidy, Films};
use crate::model::{text, Title};
use crate::net::Net;
use crate::translate::{arabic, foreign};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

const KEEP: Duration = Duration::from_secs(3 * 24 * 3600);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    /// Its name on YouTube.
    pub key: String,
    pub name: String,
    pub kind: String,
    pub trailer: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Firm {
    pub id: u64,
    pub name: String,
    pub logo: Option<String>,
    /// A channel or a service, not a studio.
    pub channel: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Review {
    pub who: String,
    pub score: Option<u32>,
    pub text: String,
    pub day: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Extras {
    pub clips: Vec<Clip>,
    /// The ends of addresses: each is asked for in the size it is shown in.
    pub scenes: Vec<String>,
    pub posters: Vec<String>,
    pub logos: Vec<String>,
    pub firms: Vec<Firm>,
    pub saga: String,
    pub parts: Vec<Title>,
    pub similar: Vec<Title>,
    pub reviews: Vec<Review>,
    /// «اشتراك»، «إيجار»، «شراء», with the names of who offers it so in the owner's country.
    pub offers: Vec<(String, Vec<String>)>,
    /// When a film can first be seen, and when it can be seen at home.
    pub release: Option<String>,
    pub home: Option<String>,
    /// The day of the next episode, and which it is.
    pub next: Option<(String, i64, i64)>,
}

fn clip_kind(k: &str) -> &'static str {
    match k {
        "Trailer" => "إعلان",
        "Teaser" => "إعلان تشويقي",
        "Clip" => "مقطع",
        "Featurette" => "تقرير قصير",
        "Behind the Scenes" => "خلف الكواليس",
        "Bloopers" => "لقطات طريفة",
        "Opening Credits" => "المقدمة",
        _ => "فيديو",
    }
}

impl Films {
    /// One work as a list tells of it.
    pub(crate) fn brief(&self, v: &Value, series: bool, latin: &HashMap<u64, String>) -> Option<Title> {
        let id = v.get("id")?.as_u64()?;
        let own = text(v, "title").or_else(|| text(v, "name")).map(tidy)?;
        let name = if arabic(&own) || !foreign(&own) { own } else { latin.get(&id).filter(|n| !foreign(n)).cloned().unwrap_or(own) };
        Some(Title {
            id: format!("tmdb:{id}"),
            kind: if series { "series" } else { "movie" }.into(),
            name,
            poster: self.picture(text(v, "poster_path"), "w342"),
            background: self.picture(text(v, "backdrop_path"), "w1280"),
            year: text(v, "release_date").or_else(|| text(v, "first_air_date")).filter(|d| d.len() == 10).map(|d| d[..4].to_string()),
            rating: score(v, 10).map(|r| format!("{r:.1}")),
            description: text(v, "overview"),
            ..Default::default()
        })
    }

    pub async fn extras(&self, net: &Net, disk: &DiskCache, film: u64, series: bool, country: &str) -> Result<Extras, String> {
        kept(disk, &format!("extras:1:{}:{series}:{film}:{country}", self.language), KEEP, async {
            let s = side(series);
            let path = format!("{s}/{film}");
            let more = format!(
                "&language={}&append_to_response=videos,images,recommendations,watch%2Fproviders{}&include_image_language=ar,en,null&include_video_language=ar,en,null",
                self.language,
                if series { "" } else { ",release_dates" }
            );
            let (words, others) = (format!("{path}/reviews"), format!("{path}/recommendations"));
            let (v, reviews) = tokio::join!(self.ask(net, &path, &more), self.ask(net, &words, ""));
            let v = v?;
            // Names told only in their own script are asked for again in English.
            let list = v.get("recommendations").cloned().unwrap_or(Value::Null);
            let strange = |l: &Value, k: &str| many(l, k).any(|x| text(x, "title").or_else(|| text(x, "name")).is_some_and(|n| foreign(&n)));
            let latin = if strange(&list, "results") { names(&self.ask(net, &others, "&language=en").await.unwrap_or(Value::Null), "results") } else { HashMap::new() };
            let mut out = self.read_extras(&v, &reviews.unwrap_or(Value::Null), series, &latin, country);
            if let Some(id) = v.get("belongs_to_collection").and_then(|c| c.get("id")?.as_u64()) {
                let path = format!("collection/{id}");
                if let Ok(c) = self.ask(net, &path, &format!("&language={}", self.language)).await {
                    let latin = if strange(&c, "parts") { names(&self.ask(net, &path, "&language=en").await.unwrap_or(Value::Null), "parts") } else { HashMap::new() };
                    out.saga = text(&c, "name").map(tidy).map(|n| saga_name(&n)).unwrap_or_default();
                    let mut parts: Vec<(String, Title)> = many(&c, "parts").filter_map(|p| Some((text(p, "release_date").unwrap_or("9999".into()), self.brief(p, false, &latin)?))).collect();
                    parts.sort_by(|a, b| a.0.cmp(&b.0));
                    out.parts = parts.into_iter().map(|p| p.1).collect();
                }
            }
            Ok(out)
        })
        .await
    }

    fn read_extras(&self, v: &Value, reviews: &Value, series: bool, latin: &HashMap<u64, String>, country: &str) -> Extras {
        let mut clips: Vec<Clip> = v
            .get("videos")
            .into_iter()
            .flat_map(|l| many(l, "results"))
            .filter(|c| text(c, "site").as_deref() == Some("YouTube"))
            .filter_map(|c| {
                let kind = text(c, "type").unwrap_or_default();
                let key = text(c, "key").filter(|k| k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))?;
                Some(Clip { key, name: text(c, "name").unwrap_or_default(), kind: clip_kind(&kind).into(), trailer: matches!(kind.as_str(), "Trailer" | "Teaser") })
            })
            .collect();
        clips.sort_by_key(|c| (!c.trailer, c.kind != "إعلان"));
        clips.truncate(40);
        let pictures = |k: &str, most: usize| -> Vec<String> {
            v.get("images").into_iter().flat_map(|i| many(i, k)).filter_map(|p| text(p, "file_path")).filter(|p| p.starts_with('/') && !p.ends_with(".svg")).take(most).collect()
        };
        let firm = |c: &Value, channel| Some(Firm { id: c.get("id")?.as_u64()?, name: text(c, "name")?, logo: self.picture(text(c, "logo_path"), "w300"), channel });
        let mut firms: Vec<Firm> = many(v, "networks").filter_map(|c| firm(c, true)).chain(many(v, "production_companies").filter_map(|c| firm(c, false))).collect();
        firms.truncate(14);
        let here = v.get("watch/providers").and_then(|w| w.get("results")?.get(country));
        let offers = [("flatrate", "بالاشتراك"), ("free", "مجاناً"), ("ads", "مجاناً مع إعلانات"), ("rent", "للإيجار"), ("buy", "للشراء")]
            .iter()
            .map(|(k, word)| (word.to_string(), here.into_iter().flat_map(|h| many(h, k)).filter_map(|p| text(p, "provider_name")).collect::<Vec<_>>()))
            .filter(|o| !o.1.is_empty())
            .collect();
        // Kinds of release: 1 to 3 are cinemas, 4 is digital, 5 on disc, 6 on television.
        let days = |kinds: &[u64]| -> Option<String> {
            let lists = v.get("release_dates")?;
            many(lists, "results").flat_map(|r| many(r, "release_dates")).filter(|d| d.get("type").and_then(Value::as_u64).is_some_and(|t| kinds.contains(&t))).filter_map(|d| text(d, "release_date")?.get(..10).map(String::from)).min()
        };
        let next = v.get("next_episode_to_air").and_then(|n| Some((text(n, "air_date")?, n.get("season_number")?.as_i64()?, n.get("episode_number")?.as_i64()?)));
        Extras {
            clips,
            scenes: pictures("backdrops", 40),
            posters: pictures("posters", 40),
            logos: pictures("logos", 24),
            firms,
            similar: v.get("recommendations").into_iter().flat_map(|l| many(l, "results")).filter_map(|t| self.brief(t, text(t, "media_type").map_or(series, |m| m == "tv"), latin)).filter(|t| t.poster.is_some()).take(20).collect(),
            reviews: many(reviews, "results")
                .filter_map(|r| {
                    Some(Review {
                        who: text(r, "author")?,
                        score: r.get("author_details").and_then(|a| a.get("rating")?.as_f64()).map(|n| n.round() as u32),
                        text: plain(&text(r, "content")?),
                        day: text(r, "created_at").and_then(|d| d.get(..10).map(String::from)).unwrap_or_default(),
                    })
                })
                .take(12)
                .collect(),
            offers,
            release: text(v, "release_date").filter(|d| d.len() == 10),
            home: days(&[4, 5]),
            next,
            ..Default::default()
        }
    }

    /// What a studio made or a channel showed, the best known first.
    pub async fn made_by(&self, net: &Net, firm: u64, channel: bool, series: bool) -> Result<Vec<Title>, String> {
        let with = if channel { "with_networks" } else { "with_companies" };
        let path = format!("discover/{}", side(series));
        let mut out: Vec<Title> = Vec::new();
        for page in 1..=2 {
            let (list, more) = self.listed(net, &path, &format!("&{with}={firm}&sort_by=vote_count.desc"), "results", Some(series), page).await?;
            out.extend(list);
            if !more {
                break;
            }
        }
        Ok(out)
    }

    /// One page of any list of works, and whether there is another. `series` is left out where the
    /// list holds both and says of each what it is.
    pub async fn listed(&self, net: &Net, path: &str, more: &str, key: &str, series: Option<bool>, page: u32) -> Result<(Vec<Title>, bool), String> {
        let ask = |tongue: &str| format!("&language={tongue}{more}&page={page}");
        let v = self.ask(net, path, &ask(&self.language)).await?;
        let odd = many(&v, key).any(|x| text(x, "title").or_else(|| text(x, "name")).is_some_and(|n| foreign(&n)));
        let latin = if odd { names(&self.ask(net, path, &ask("en")).await.unwrap_or(Value::Null), key) } else { HashMap::new() };
        let of = |t: &Value| text(t, "media_type").map(|m| m == "tv").or(series).unwrap_or_else(|| t.get("name").is_some());
        let list = many(&v, key).filter(|t| text(t, "media_type").as_deref() != Some("person")).filter_map(|t| self.brief(t, of(t), &latin)).filter(|t| t.poster.is_some()).collect();
        Ok((list, v.get("total_pages").and_then(Value::as_u64).unwrap_or(1) > u64::from(page)))
    }
}

fn names(v: &Value, k: &str) -> HashMap<u64, String> {
    many(v, k).filter_map(|x| Some((x.get("id")?.as_u64()?, text(x, "title").or_else(|| text(x, "name"))?))).collect()
}

/// «سلسلة كثيب» and «Dune Collection» as «كثيب» and «Dune».
pub(crate) fn saga_name(n: &str) -> String {
    let n = n.trim_end_matches("Collection").trim_end_matches("- مجموعة").trim_end_matches("(مجموعة)").trim();
    ["سلسلة أفلام ", "سلسلة ", "مجموعة أفلام ", "مجموعة "].iter().find_map(|w| n.strip_prefix(w)).unwrap_or(n).trim().trim_matches(['"', '«', '»', '“', '”']).to_string()
}

/// Reviews are written with the marks of a page: stars around words and addresses in brackets.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            '*' | '_' | '#' | '\r' => {}
            _ if tag => {}
            _ => out.push(c),
        }
    }
    let lines: Vec<&str> = out.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    lines.join("\n")
}

/// «لماذا قد يعجب»: three plain reasons, all from what is known of the work.
pub fn reasons(d: &crate::details::Details) -> Vec<String> {
    let t = &d.title;
    let mut out = Vec::new();
    if let Some(r) = t.rating.as_ref().filter(|r| r.parse::<f32>().is_ok_and(|n| n >= 7.5)) {
        out.push(format!("تقييمه {r}، من الأعمال الأعلى تقييماً في نوعه."));
    }
    let maker = d.cast.iter().find(|p| p.maker).map(|p| p.name.clone()).or(d.directors.first().cloned());
    if let Some(m) = maker {
        let word = if d.directors.contains(&m) { "من إخراج" } else { "من صنع" };
        out.push(format!("{word} {m}."));
    }
    let kinds: Vec<&str> = t.genres.iter().take(2).map(|g| crate::arabic::genre(g)).collect();
    if let [a, b] = kinds[..] {
        out.push(format!("{a} و{b} في عمل واحد."));
    }
    let minutes = t.runtime.as_deref().and_then(|r| r.split(|c: char| !c.is_ascii_digit()).find_map(|n| n.parse::<u32>().ok())).filter(|m| *m > 9);
    if let Some(m) = minutes {
        out.push(match t.kind.as_str() {
            "movie" if m <= 180 => format!("مدته {m} دقيقة، تكفيها سهرة واحدة."),
            "movie" => format!("مدته {m} دقيقة، لسهرة طويلة."),
            _ => format!("حلقاته نحو {m} دقيقة."),
        });
    }
    if let Some(p) = d.cast.iter().find(|p| !p.maker) {
        out.push(format!("بطولة {}.", p.name));
    }
    out.truncate(3);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn everything_else() {
        let f = Films::new("abc", "ar").unwrap();
        let v = json!({"videos":{"results":[{"site":"YouTube","key":"aB-1","name":"Clip","type":"Clip"},{"site":"YouTube","key":"zZ_2","name":"Main","type":"Trailer"},{"site":"Vimeo","key":"1","type":"Trailer"},{"site":"YouTube","key":"a&b","type":"Clip"}]},
            "images":{"backdrops":[{"file_path":"/a.jpg"}],"logos":[{"file_path":"/l.svg"},{"file_path":"/l.png"}]},
            "production_companies":[{"id":1,"name":"Studio","logo_path":"/s.png"}],
            "recommendations":{"results":[{"id":5,"title":"紅","poster_path":"/p.jpg","media_type":"movie","release_date":"2001-02-03"},{"id":6,"name":"No Poster","media_type":"tv"}]},
            "watch/providers":{"results":{"SA":{"flatrate":[{"provider_name":"Netflix"}]},"US":{"buy":[{"provider_name":"X"}]}}},
            "release_dates":{"results":[{"release_dates":[{"type":3,"release_date":"2026-12-01T00:00:00.000Z"},{"type":4,"release_date":"2027-02-01T00:00:00.000Z"}]},{"release_dates":[{"type":4,"release_date":"2027-01-20T00:00:00.000Z"}]}]}});
        let r = json!({"results":[{"author":"Sam","author_details":{"rating":8.0},"content":"**Great** <em>film</em>\r\n\r\nGo.","created_at":"2024-01-02T00:00:00Z"}]});
        let e = f.read_extras(&v, &r, false, &HashMap::from([(5, "Red".to_string())]), "SA");
        assert_eq!(e.clips.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(), ["zZ_2", "aB-1"]);
        assert_eq!((e.logos.len(), e.firms.len(), e.home.as_deref()), (1, 1, Some("2027-01-20")));
        assert_eq!(e.similar.iter().map(|t| (t.name.as_str(), t.id.as_str())).collect::<Vec<_>>(), [("Red", "tmdb:5")]);
        assert_eq!(e.offers, [("بالاشتراك".to_string(), vec!["Netflix".to_string()])]);
        assert_eq!((e.reviews[0].text.as_str(), e.reviews[0].score), ("Great film\nGo.", Some(8)));
        assert_eq!((saga_name("سلسلة كثيب").as_str(), saga_name("Dune Collection").as_str()), ("كثيب", "Dune"));
    }
}
