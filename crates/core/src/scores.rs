//! What the world made of a work: IMDb and the critics, by way of MDBList and OMDb.

use crate::addon::encode;
use crate::cache::DiskCache;
use crate::films::{kept, many};
use crate::model::text;
use crate::net::Net;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Default)]
pub struct Judges {
    pub omdb: Option<String>,
    pub mdblist: Option<String>,
    /// The preview's own address for both.
    pub base: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Score {
    pub from: String,
    pub says: String,
    pub votes: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scores {
    pub list: Vec<Score>,
    pub prizes: Option<String>,
}

/// Both allow so many questions a day, so an answer serves for a week.
const KEEP: Duration = Duration::from_secs(7 * 24 * 3600);
const KEEP_SEASON: Duration = Duration::from_secs(3 * 24 * 3600);

pub fn key(raw: &str) -> Option<String> {
    let k = raw.trim();
    (!k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| k.to_string())
}

impl Judges {
    pub fn any(&self) -> bool {
        self.omdb.is_some() || self.mdblist.is_some()
    }

    pub(crate) async fn omdb(&self, net: &Net, more: &str) -> Result<Value, String> {
        let k = self.omdb.as_ref().ok_or("no key")?;
        let v: Value = serde_json::from_str(&net.text(&format!("{}/?apikey={k}{more}", self.base.as_deref().unwrap_or("https://www.omdbapi.com"))).await?).map_err(|e| e.to_string())?;
        if text(&v, "Response").as_deref() == Some("False") { Err(text(&v, "Error").unwrap_or_default()) } else { Ok(v) }
    }

    pub(crate) async fn mdblist(&self, net: &Net, imdb: &str, series: bool) -> Result<Value, String> {
        let k = self.mdblist.as_ref().ok_or("no key")?;
        let side = if series { "show" } else { "movie" };
        serde_json::from_str(&net.text(&format!("{}/imdb/{side}/{}/?apikey={k}", self.base.as_deref().unwrap_or("https://api.mdblist.com"), encode(imdb))).await?).map_err(|e| e.to_string())
    }

    pub async fn work(&self, net: &Net, disk: &DiskCache, imdb: &str, series: bool) -> Result<Scores, String> {
        if !imdb.starts_with("tt") {
            return Err("no known number".into());
        }
        kept(disk, &format!("scores:1:{imdb}"), KEEP, async {
            let which = format!("&i={}", encode(imdb));
            let (m, o) = tokio::join!(self.mdblist(net, imdb, series), self.omdb(net, &which));
            if let (Err(a), Err(b)) = (&m, &o) {
                return Err(format!("{a}; {b}"));
            }
            Ok(read(&m.unwrap_or(Value::Null), &o.unwrap_or(Value::Null)))
        })
        .await
    }

    /// IMDb's rating of each episode of a season.
    pub async fn season(&self, net: &Net, disk: &DiskCache, imdb: &str, season: i32) -> Result<Vec<(i32, f32)>, String> {
        if !imdb.starts_with("tt") || season < 1 {
            return Err("no known number".into());
        }
        kept(disk, &format!("scores:1:{imdb}:{season}"), KEEP_SEASON, async {
            let v = self.omdb(net, &format!("&i={}&Season={season}", encode(imdb))).await?;
            Ok(many(&v, "Episodes").filter_map(|e| Some((text(e, "Episode")?.parse().ok()?, text(e, "imdbRating")?.parse().ok()?))).collect())
        })
        .await
    }
}

fn read(m: &Value, o: &Value) -> Scores {
    let mut list: Vec<Score> = Vec::new();
    let mut add = |from: &str, says: Option<String>, votes: Option<u64>| {
        if let Some(says) = says.filter(|_| !list.iter().any(|s| s.from == from)) {
            list.push(Score { from: from.into(), says, votes });
        }
    };
    let of = |source: &str| many(m, "ratings").find(|r| text(r, "source").as_deref() == Some(source));
    let ten = |source: &str| Some(format!("{:.1}", of(source)?.get("value")?.as_f64().filter(|n| *n > 0.0)?));
    let whole = |source: &str| Some(format!("{:.0}%", of(source)?.get("value")?.as_f64().filter(|n| *n > 0.0)?));
    let votes = |source: &str| of(source)?.get("votes")?.as_u64().filter(|n| *n > 0);
    let judged = |source: &str| many(o, "Ratings").find(|r| text(r, "Source").as_deref() == Some(source)).and_then(|r| text(r, "Value"));
    let own = text(o, "imdbRating").filter(|r| r.parse::<f32>().is_ok());
    let own_votes = text(o, "imdbVotes").and_then(|n| n.replace(',', "").parse().ok());
    add("IMDb", ten("imdb").or(own), votes("imdb").or(own_votes));
    add("Rotten Tomatoes", whole("tomatoes").or_else(|| judged("Rotten Tomatoes")), None);
    add("جمهور RT", whole("popcorn").or_else(|| whole("tomatoesaudience")), None);
    add("Metacritic", of("metacritic").and_then(|r| r.get("value")?.as_f64()).filter(|n| *n > 0.0).map(|n| format!("{n:.0}")).or_else(|| text(o, "Metascore").filter(|n| n.parse::<u32>().is_ok())), None);
    add("Letterboxd", ten("letterboxd").map(|n| format!("{n} من 5")), votes("letterboxd"));
    add("Trakt", whole("trakt"), None);
    add("TMDB", whole("tmdb"), None);
    Scores { list, prizes: text(o, "Awards").filter(|a| a != "N/A").and_then(|a| prizes(&a)) }
}

/// «Won 2 Oscars. 20 wins & 62 nominations total» in Arabic: how many of each.
fn prizes(said: &str) -> Option<String> {
    let words: Vec<&str> = said.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let before = |what: &[&str]| words.windows(2).rev().find(|w| what.contains(&w[1].to_lowercase().as_str())).and_then(|w| w[0].parse::<usize>().ok()).filter(|n| *n > 0);
    let counted = |n: usize, one: &str, two: &str, few: &str, many: &str| match n {
        1 => one.to_string(),
        2 => two.to_string(),
        n if (3..=10).contains(&(n % 100)) => format!("{n} {few}"),
        n => format!("{n} {many}"),
    };
    let oscars = before(&["oscar", "oscars"]);
    let won = said.starts_with("Won");
    let parts: Vec<String> = [
        oscars.map(|n| if won { counted(n, "أوسكار واحد", "جائزتا أوسكار", "جوائز أوسكار", "جائزة أوسكار") } else { counted(n, "ترشيح للأوسكار", "ترشيحان للأوسكار", "ترشيحات للأوسكار", "ترشيحاً للأوسكار") }),
        before(&["win", "wins"]).map(|n| counted(n, "جائزة واحدة", "جائزتان", "جوائز", "جائزة")),
        before(&["nomination", "nominations"]).map(|n| counted(n, "ترشيح واحد", "ترشيحان", "ترشيحات", "ترشيحاً")),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join("، "))
}

/// 849165 as «849 ألف».
pub fn voices(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => format!("{} ألف", n / 1000),
        _ => format!("{} مليون", format!("{:.1}", n as f64 / 1e6).trim_end_matches(".0")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn both_together() {
        let m = json!({"ratings":[{"source":"imdb","value":7.6,"votes":849000},{"source":"tomatoes","value":85},{"source":"letterboxd","value":3.6,"votes":10},{"source":"trakt","value":null}]});
        let o = json!({"imdbRating":"7.5","imdbVotes":"849,165","Metascore":"67","Ratings":[{"Source":"Rotten Tomatoes","Value":"84%"}],"Awards":"Nominated for 1 Oscar. 15 wins & 62 nominations total"});
        let s = read(&m, &o);
        assert_eq!(s.list.iter().map(|s| (s.from.as_str(), s.says.as_str())).collect::<Vec<_>>(), [("IMDb", "7.6"), ("Rotten Tomatoes", "85%"), ("Metacritic", "67"), ("Letterboxd", "3.6 من 5")]);
        assert_eq!(s.prizes.as_deref(), Some("ترشيح للأوسكار، 15 جائزة، 62 ترشيحاً"));
        let alone = read(&Value::Null, &o);
        assert_eq!((alone.list.len(), alone.list[0].votes), (3, Some(849_165)));
        assert_eq!(prizes("Won 6 Oscars. 50 wins & 74 nominations total").as_deref(), Some("6 جوائز أوسكار، 50 جائزة، 74 ترشيحاً"));
        assert_eq!(prizes("N/A"), None);
        assert_eq!((voices(849_165), voices(2_400_000)), ("849 ألف".into(), "2.4 مليون".into()));
    }
}
