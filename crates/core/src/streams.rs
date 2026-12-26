//! «المصادر»: asks every add-on that can play a title, side by side, and reads what it answers.

use crate::addon::Manifest;
use crate::model::text;
use crate::net::Net;
use crate::swarm::{self, Torrent};
use regex_lite::Regex;
use serde_json::Value;
use std::sync::OnceLock;
use tokio::sync::mpsc;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stream {
    pub addon: String,
    pub name: String,
    pub about: String,
    /// The name of the file, when the add-on tells it.
    pub file: String,
    /// Where it plays from. A torrent has none until it is opened.
    pub url: Option<String>,
    pub torrent: Option<Torrent>,
    /// How many have all of it, when the add-on says.
    pub seeds: Option<u32>,
    pub headers: Vec<(String, String)>,
    /// Streams of one group are the same release, so the next episode can stay with it.
    pub group: Option<String>,
    pub size: Option<u64>,
    /// 2160, 1440, 1080, 720, 480, or 0 when nothing says.
    pub quality: u32,
    pub tags: Vec<String>,
    /// Ready on a paid service, by the add-on's own mark.
    pub cached: bool,
    pub arabic: bool,
    pub subtitles: Vec<(String, String)>,
}

impl Stream {
    /// The same source in another answer.
    pub fn key(&self) -> String {
        format!("{}|{}|{}", self.addon, self.name, self.url.as_deref().filter(|_| self.torrent.is_none()).unwrap_or(&self.about))
    }

    /// From the owner's own machine.
    pub fn at_home(&self) -> bool {
        self.group.as_deref().is_some_and(|g| g.starts_with("server:"))
    }

    pub fn plays(&self) -> bool {
        self.url.is_some() || self.torrent.is_some()
    }

    pub fn quality_label(&self) -> String {
        match self.quality {
            0 => "—".into(),
            2160 => "4K".into(),
            q => format!("{q}p"),
        }
    }
}

fn found(cell: &'static OnceLock<Regex>, pattern: &str, s: &str) -> bool {
    cell.get_or_init(|| Regex::new(pattern).expect("the pattern is right")).is_match(s)
}

macro_rules! has {
    ($pattern:literal, $s:expr) => {{
        static R: OnceLock<Regex> = OnceLock::new();
        found(&R, $pattern, $s)
    }};
}

fn quality(s: &str) -> u32 {
    if has!(r"(?i)\b(2160p?|4k|uhd)\b", s) {
        2160
    } else if has!(r"(?i)\b(1440p?|2k|qhd)\b", s) {
        1440
    } else if has!(r"(?i)\b(1080[pi]?|fhd)\b", s) {
        1080
    } else if has!(r"(?i)\b(720p?|hd)\b", s) {
        720
    } else if has!(r"(?i)\b(480p?|576p?|360p?|sd|cam|ts)\b", s) {
        480
    } else {
        0
    }
}

fn tags(s: &str) -> Vec<String> {
    let mut t: Vec<&str> = Vec::new();
    if has!(r"(?i)dolby.?vision|\bdo?vi?\b", s) {
        t.push("Dolby Vision");
    }
    if has!(r"(?i)hdr10(\+|plus)", s) {
        t.push("HDR10+");
    } else if has!(r"(?i)\bhdr(10)?\b", s) {
        t.push("HDR");
    }
    if has!(r"(?i)\bremux\b", s) {
        t.push("REMUX");
    } else if has!(r"(?i)\bblu.?ray|\bbd.?rip\b|\bbrrip\b", s) {
        t.push("BluRay");
    } else if has!(r"(?i)\bweb.?dl\b", s) {
        t.push("WEB-DL");
    } else if has!(r"(?i)\bweb(.?rip)?\b", s) {
        t.push("WEBRip");
    } else if has!(r"(?i)\b(cam|hdcam|telesync)\b", s) {
        t.push("تصوير سينما");
    }
    if has!(r"(?i)\b(hevc|x\.?265|h\.?265)\b", s) {
        t.push("HEVC");
    } else if has!(r"(?i)\bav1\b", s) {
        t.push("AV1");
    }
    if has!(r"(?i)\batmos\b", s) {
        t.push("Atmos");
    } else if has!(r"(?i)\btrue.?hd\b", s) {
        t.push("TrueHD");
    } else if has!(r"(?i)\bdts.?(hd|x)\b", s) {
        t.push("DTS-HD");
    } else if has!(r"(?i)\bdts\b", s) {
        t.push("DTS");
    }
    if has!(r"(?i)(?:^|[^0-9])7[ .]1(?:$|[^0-9\sgm]|\s+(?:$|[^gm\s]|[gm][^b]))", s) {
        t.push("7.1");
    } else if has!(r"(?i)(?:^|[^0-9])5[ .]1(?:$|[^0-9\sgm]|\s+(?:$|[^gm\s]|[gm][^b]))", s) {
        t.push("5.1");
    }
    t.into_iter().map(String::from).collect()
}

fn size(s: &str) -> Option<u64> {
    static R: OnceLock<Regex> = OnceLock::new();
    let c = R.get_or_init(|| Regex::new(r"(?i)(\d+(?:[.,]\d+)?)\s?(gb|gib|mb|mib)\b").expect("the pattern is right")).captures(s)?;
    let n: f64 = c[1].replace(',', ".").parse().ok()?;
    Some((n * if c[2].to_lowercase().starts_with('g') { 1e9 } else { 1e6 }) as u64)
}

/// «👤 12», as most add-ons write it, or in words.
fn seeds(s: &str) -> Option<u32> {
    static R: OnceLock<Regex> = OnceLock::new();
    let c = R.get_or_init(|| Regex::new(r"(?i)(?:👤|👥|🌱|\bseed(?:er)?s?\s*:)\s*(\d+)").expect("the pattern is right")).captures(s)?;
    c[1].parse().ok()
}

pub fn size_label(bytes: u64) -> String {
    if bytes >= 1_000_000_000 { format!("{:.1} جيجا", bytes as f64 / 1e9) } else { format!("{} ميجا", bytes / 1_000_000) }
}

/// What the words about a film say of its picture and its sound.
pub fn describe(from: &str, words: &str) -> Stream {
    Stream { addon: from.into(), name: from.into(), quality: quality(words), tags: tags(words), size: size(words), seeds: seeds(words), ..Default::default() }
}

fn read(addon: &str, v: &Value) -> Option<Stream> {
    let hints = v.get("behaviorHints").cloned().unwrap_or(Value::Null);
    let name = text(v, "name").unwrap_or_default();
    let about = text(v, "title").or_else(|| text(v, "description")).unwrap_or_default();
    let url = text(v, "url").filter(|u| u.starts_with("http://") || u.starts_with("https://"));
    if url.is_none() && ["infoHash", "ytId", "externalUrl", "url", "nzbUrl"].iter().all(|k| v.get(*k).is_none()) {
        return None;
    }
    let file = text(&hints, "filename").unwrap_or_default();
    let hash = text(v, "infoHash").or_else(|| text(v, "url").filter(|u| u.starts_with("magnet:"))).and_then(|h| swarm::hash(&h));
    let torrent = hash.filter(|_| url.is_none()).map(|hash| Torrent {
        hash,
        index: v.get("fileIdx").and_then(Value::as_u64).map(|i| i as usize),
        file: file.clone(),
        trackers: v.get("sources").and_then(Value::as_array).into_iter().flatten().filter_map(|s| Some(s.as_str()?.strip_prefix("tracker:")?.to_string())).take(30).collect(),
    });
    let all = format!("{name} {about} {file}");
    let headers = hints
        .pointer("/proxyHeaders/request")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.trim().to_string(), v.as_str()?.trim().to_string())))
        .filter(|(k, v)| !k.is_empty() && !v.is_empty() && !k.eq_ignore_ascii_case("range") && !(k.clone() + v).contains(['\r', '\n']))
        .collect();
    Some(Stream {
        addon: addon.to_string(),
        quality: quality(&name).max(quality(&about)).max(quality(&file)),
        tags: tags(&all),
        size: hints.get("videoSize").and_then(Value::as_u64).filter(|s| *s > 0).or_else(|| size(&all)),
        cached: all.contains('⚡') || has!(r"(?i)\[(rd|ad|pm|tb|dl|oc|ed)\+\]|\bcached\b|\binstant\b", &all),
        arabic: has!(r"(?i)\b(arabic|ara|ar.?sub)\b|عرب|🇸🇦|🇪🇬|🇦🇪", &all),
        group: text(&hints, "bingeGroup"),
        subtitles: v
            .get("subtitles")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|s| Some((text(s, "url")?, text(s, "lang").unwrap_or_default())))
            .collect(),
        seeds: torrent.as_ref().and_then(|_| seeds(&all)),
        headers,
        name,
        about,
        file,
        url,
        torrent,
    })
}

pub fn parse(addon: &str, body: &str) -> Result<Vec<Stream>, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let list = v.get("streams").and_then(Value::as_array).ok_or("no streams in the answer")?;
    Ok(list.iter().filter_map(|s| read(addon, s)).collect())
}

pub struct Answer {
    pub place: usize,
    pub result: Result<Vec<Stream>, String>,
}

/// The add-ons that will be asked, in the account's order, and a queue of their answers.
pub fn ask(net: &Net, addons: &[Manifest], kind: &str, id: &str) -> (Vec<String>, mpsc::UnboundedReceiver<Answer>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let mut names = Vec::new();
    for m in addons.iter().filter(|m| m.offers("stream", kind, id)) {
        let (place, net, tx, name, url) = (names.len(), net.clone(), tx.clone(), m.name.clone(), m.address("stream", kind, id));
        names.push(m.name.clone());
        tokio::spawn(async move {
            let result = match net.text(&url).await {
                Ok(b) => parse(&name, &b),
                Err(e) => Err(e),
            };
            let _ = tx.send(Answer { place, result });
        });
    }
    (names, rx)
}

/// «اختيار موج»: the best picture that is ready to play. What a paid service already holds comes
/// before what it would have to fetch, and a torrent is only for when there is nothing else.
pub fn best<'a>(all: impl Iterator<Item = &'a Stream>, group: Option<&str>, torrents: bool) -> Option<&'a Stream> {
    // What few have would keep the evening waiting, however good its picture.
    let alive = |s: &Stream| s.torrent.is_none() || s.seeds.is_none_or(|n| n >= 5);
    // A picture that needs more than most homes can be given is not the first thing to offer.
    let light = |s: &Stream| s.torrent.is_none() || s.size.is_none_or(|b| b < 15_000_000_000);
    let mut best: Option<(&Stream, (bool, bool, bool, bool, bool, u32, bool))> = None;
    for s in all.filter(|s| s.url.is_some() || s.torrent.is_some() && (torrents || s.cached)) {
        let rank = (group.is_some() && s.group.as_deref() == group, s.torrent.is_none() || s.cached, s.cached, alive(s), light(s), s.quality, s.arabic);
        if best.as_ref().is_none_or(|b| rank > b.1) {
            best = Some((s, rank));
        }
    }
    best.map(|b| b.0)
}

/// «المصدر الذكي»: what the owner wants of a source.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Rules {
    pub on: bool,
    /// 0 is any.
    pub quality: u32,
    /// In gigabytes; 0 is without an end.
    pub size: u32,
    pub arabic: bool,
    pub wanted: String,
    pub unwanted: String,
}

impl Default for Rules {
    fn default() -> Self {
        Rules { on: false, quality: 1080, size: 0, arabic: true, wanted: String::new(), unwanted: "CAM, TS, HDCAM, TELESYNC".into() }
    }
}

/// Whether the word stands there by itself: «TS» is not in «DTS».
fn says(all: &str, word: &str) -> bool {
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    all.match_indices(word).any(|(at, w)| edge(all[..at].chars().next_back()) && edge(all[at + w.len()..].chars().next()))
}

/// How well a source answers the rules; one that breaks them stands below all that do not.
pub fn worth(s: &Stream, r: &Rules) -> f64 {
    let all = format!("{} {} {} {}", s.addon, s.name, s.about, s.file).to_lowercase();
    let any = |words: &str| words.split([',', '،']).map(|w| w.trim().to_lowercase()).any(|w| !w.is_empty() && says(&all, &w));
    let mut score = f64::from(s.quality) / 10.0;
    if any(&r.unwanted) {
        score -= 10_000.0;
    }
    if r.quality > 0 && s.quality < r.quality {
        score -= if s.quality == 0 { 1_500.0 } else { 3_000.0 };
    }
    if r.size > 0 && s.size.is_some_and(|b| b as f64 > f64::from(r.size) * 1e9) {
        score -= 2_000.0;
    }
    if any(&r.wanted) {
        score += 400.0;
    }
    if r.arabic && s.arabic {
        score += 250.0;
    }
    // What starts at once, and what will start at all.
    if s.cached {
        score += 300.0;
    } else if s.torrent.is_some() {
        score -= if s.seeds.is_some_and(|n| n < 5) { 1_200.0 } else { 350.0 };
    }
    score
}

pub fn smart<'a>(all: impl Iterator<Item = &'a Stream>, r: &Rules, torrents: bool) -> Option<&'a Stream> {
    let mut best: Option<(&Stream, f64)> = None;
    for s in all.filter(|s| s.url.is_some() || s.torrent.is_some() && (torrents || s.cached)) {
        let w = worth(s, r);
        if best.is_none_or(|b| w > b.1) {
            best = Some((s, w));
        }
    }
    best.map(|b| b.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owners_own_rules() {
        let s = |name: &str, size: &str| Stream { url: Some("u".into()), ..describe("A", &format!("{name} {size}")) };
        let n = |s: Stream, about: &str| Stream { about: about.into(), ..s };
        let all = [n(s("Film 2160p", "30 GB"), "Film 2160p"), n(s("Film 1080p", "3 GB"), "Film 1080p DTS"), n(s("Film 2160p", "4 GB"), "Film 2160p HDTS TS"), n(s("Film 720p", "1 GB"), "Film 720p Sea")];
        let pick = |r: &Rules| all.iter().position(|x| std::ptr::eq(x, smart(all.iter(), r, false).unwrap()));
        assert_eq!(pick(&Rules::default()), Some(0));
        assert_eq!(pick(&Rules { size: 10, ..Default::default() }), Some(1));
        assert_eq!(pick(&Rules { size: 10, quality: 0, wanted: "sea".into(), ..Default::default() }), Some(3));
        assert!(says("a ts b", "ts") && !says("a dts b", "ts"));
    }

    #[test]
    fn a_size_is_not_a_sound() {
        let t = |w: &str| tags(w).contains(&"5.1".to_string());
        assert_eq!(["DDP5.1.x265", "AAC 5.1", "5.1 MULTI", "5.1 GB", "5.1GB", "15.1 x"].map(t), [true, true, true, false, false, false]);
    }

    #[test]
    fn reads_what_add_ons_write() {
        let body = r#"{"streams":[
          {"name":"[RD+] Addon 4K","title":"Film.2025.2160p.WEB-DL.DV.HDR10+.Atmos.7.1.HEVC.mkv\n💾 14.2 GB 👤 30","url":"https://x/1","behaviorHints":{"bingeGroup":"g1","proxyHeaders":{"request":{"Referer":"https://a","Range":"bytes=0-","X":"1\r\nY: 2"}}}},
          {"name":"Direct","description":"Arabic sub 1080p","url":"https://x/2","subtitles":[{"url":"https://s","lang":"ara"}]},
          {"name":"T","title":"2160p\n👤 12 💾 3 GB","infoHash":"08ADA5A7A6183AAE1E09D831DF6748D566095A10","fileIdx":2,"sources":["tracker:udp://a:1","dht:x"]},
          {"name":"nothing"},
          {"name":"m","url":"magnet:?x"}]}"#;
        let s = parse("A", body).unwrap();
        assert_eq!(s.len(), 4);
        assert_eq!((s[0].quality, s[0].cached, s[0].size), (2160, true, Some(14_200_000_000)));
        assert_eq!(s[0].tags, ["Dolby Vision", "HDR10+", "WEB-DL", "HEVC", "Atmos", "7.1"]);
        assert_eq!(s[0].headers, [("Referer".to_string(), "https://a".to_string())]);
        assert!(s[1].arabic && s[1].quality == 1080 && s[1].subtitles.len() == 1);
        assert!(s[2].url.is_none() && s[3].url.is_none());
        assert_eq!(best(s.iter(), None, true).unwrap().name, "[RD+] Addon 4K");
        let t = s[2].torrent.as_ref().unwrap();
        assert_eq!((t.hash.as_str(), t.index, t.trackers.len(), s[2].seeds), ("08ada5a7a6183aae1e09d831df6748d566095a10", Some(2), 1, Some(12)));
        assert!(s[2].plays() && !s[3].plays() && s[0].torrent.is_none());
        assert!(best(s[2..].iter(), None, true).is_some() && best(s[2..].iter(), None, false).is_none());
        assert_eq!(size_label(14_200_000_000), "14.2 جيجا");
        assert!(parse("A", "{}").is_err());
    }

    #[test]
    fn ordinary_words_are_not_marks() {
        let s = parse("A", r#"{"streams":[{"name":"The DVD Hunters","title":"Weber","url":"https://x"}]}"#).unwrap();
        assert!(s[0].tags.is_empty() && s[0].quality == 0 && !s[0].arabic);
    }
}
