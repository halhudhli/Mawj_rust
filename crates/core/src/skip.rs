//! Where the opening, the recap and the closing credits are: IntroDB first, then AniSkip for
//! anime, then what the file's own chapters are called.

use crate::net::Net;
use serde_json::Value;
use std::time::Duration;

const INTRO_DB: &str = "https://api.introdb.app";
const ANI_SKIP: &str = "https://api.aniskip.com/v2";
const IDS: &str = "https://arm.haglund.dev/api/v2";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Opening,
    Recap,
    Credits,
}

impl Part {
    pub fn label(self) -> &'static str {
        match self {
            Part::Opening => "تخطي المقدمة",
            Part::Recap => "تخطي الملخص",
            Part::Credits => "تخطي النهاية",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub part: Part,
    pub start: f64,
    pub end: f64,
}

fn segment(part: Part, start: Option<f64>, end: Option<f64>) -> Option<Segment> {
    let (start, end) = (start?, end?);
    (start >= 0.0 && end > start + 2.0).then_some(Segment { part, start, end })
}

fn intro_db(body: &str) -> Vec<Segment> {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let time = |s: &Value, what: &str| s.get(format!("{what}_sec")).and_then(Value::as_f64).or_else(|| Some(s.get(format!("{what}_ms"))?.as_f64()? / 1000.0));
    [("intro", Part::Opening), ("recap", Part::Recap), ("outro", Part::Credits)]
        .into_iter()
        .filter_map(|(name, part)| {
            let s = v.get(name)?;
            segment(part, time(s, "start"), time(s, "end"))
        })
        .collect()
}

fn ani_skip(body: &str) -> Vec<Segment> {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    v.get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let part = match r.get("skipType")?.as_str()? {
                "op" | "mixed-op" => Part::Opening,
                "ed" | "mixed-ed" => Part::Credits,
                "recap" => Part::Recap,
                _ => return None,
            };
            let i = r.get("interval")?;
            segment(part, i.get("startTime")?.as_f64(), i.get("endTime")?.as_f64())
        })
        .collect()
}

/// A chapter called "Opening" runs until the next one.
pub fn from_chapters(chapters: &[(f64, String)], duration: f64) -> Vec<Segment> {
    chapters
        .iter()
        .enumerate()
        .filter_map(|(i, (start, title))| {
            let t = title.trim().to_lowercase();
            let part = match t.as_str() {
                "op" | "intro" | "introduction" | "opening" | "opening credits" | "opening theme" | "المقدمة" => Part::Opening,
                "recap" | "previously" | "الملخص" => Part::Recap,
                "ed" | "outro" | "ending" | "credits" | "end credits" | "closing credits" | "ending theme" | "النهاية" => Part::Credits,
                _ => return None,
            };
            let end = chapters.get(i + 1).map_or(duration, |c| c.0);
            // Something called an opening that lasts ten minutes is not one.
            segment(part, Some(*start), Some(end)).filter(|s| part == Part::Credits || s.end - s.start < 300.0)
        })
        .collect()
}

async fn ask(net: &Net, url: &str) -> Option<String> {
    tokio::time::timeout(Duration::from_secs(6), net.text(url)).await.ok()?.ok()
}

/// `id` is the title's own; only those that begin with "tt" are known to these services.
pub async fn find(net: &Net, id: &str, place: Option<(i32, i32)>) -> Vec<Segment> {
    let Some(id) = id.split(':').next().filter(|i| i.starts_with("tt") && i[2..].bytes().all(|b| b.is_ascii_digit())) else { return Vec::new() };
    let url = match place {
        Some((s, e)) => format!("{INTRO_DB}/segments?imdb_id={id}&season={s}&episode={e}"),
        None => format!("{INTRO_DB}/segments?imdb_id={id}&is_movie=true"),
    };
    let mut found = ask(net, &url).await.map(|b| intro_db(&b)).unwrap_or_default();
    if let (Some((season, episode)), false) = (place, found.iter().any(|s| s.part == Part::Opening)) {
        // One entry for each season, in order; a title that is not anime has none.
        let ids = ask(net, &format!("{IDS}/imdb?id={id}&include=myanimelist")).await.unwrap_or_default();
        let ids: Vec<i64> = serde_json::from_str::<Value>(&ids)
            .ok()
            .and_then(|v| Some(v.as_array()?.iter().filter_map(|e| e.get("myanimelist")?.as_i64()).collect()))
            .unwrap_or_default();
        if let Some(mal) = ids.get((season - 1).max(0) as usize) {
            let url = format!("{ANI_SKIP}/skip-times/{mal}/{episode}?types=op&types=ed&types=recap&types=mixed-op&types=mixed-ed&episodeLength=0");
            for s in ask(net, &url).await.map(|b| ani_skip(&b)).unwrap_or_default() {
                if !found.iter().any(|f| f.part == s.part) {
                    found.push(s);
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_source() {
        let a = intro_db(r#"{"intro":{"start_sec":60.0,"end_sec":150},"recap":null,"outro":{"start_ms":2500000,"end_ms":2580000}}"#);
        assert_eq!(a, [Segment { part: Part::Opening, start: 60.0, end: 150.0 }, Segment { part: Part::Credits, start: 2500.0, end: 2580.0 }]);
        let b = ani_skip(r#"{"found":true,"results":[{"interval":{"startTime":1.5,"endTime":91.5},"skipType":"op"}]}"#);
        assert_eq!((b.len(), b[0].part), (1, Part::Opening));
        let c = from_chapters(&[(0.0, "Prologue".into()), (30.0, "Opening".into()), (120.0, "Part A".into()), (1300.0, "Ending".into())], 1400.0);
        assert_eq!(c.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>(), [(30.0, 120.0), (1300.0, 1400.0)]);
        assert!(intro_db("nonsense").is_empty());
    }
}
