//! What each channel shows today, from guides written as XMLTV.

use crate::cache::{name_for, write_whole};
use crate::live::{Channel, Programme};
use crate::net::Net;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A daily guide of the Arabic channels that names them as the ready lists do.
const ARABIC: &str = "https://raw.githubusercontent.com/iimnm/arabic-epg/output/guide.xml.gz";
const MOST: usize = 24 << 20;
/// Unpacked, a guide may be many times its size; more than this is no guide for a tablet.
const MOST_OPEN: u64 = 160 << 20;
const AHEAD: i64 = 30 * 3600;
const KEPT: Duration = Duration::from_secs(8 * 3600);

#[derive(Clone, Debug, Default)]
pub struct Guide {
    /// By the channel's name among all lists, and by the letters of the name people read.
    by_id: HashMap<String, usize>,
    by_name: HashMap<String, usize>,
    days: Vec<Vec<Programme>>,
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl Guide {
    pub fn is_empty(&self) -> bool {
        self.days.iter().all(Vec::is_empty)
    }

    /// The channel's programmes from the one that is on, or nothing.
    pub fn of(&self, c: &Channel) -> &[Programme] {
        let id = self.by_id.get(&c.known.to_lowercase());
        let day = id.or_else(|| self.by_name.get(&letters(&c.name))).map_or(&[][..], |i| &self.days[*i]);
        let t = now();
        &day[day.iter().position(|p| p.to > t).unwrap_or(day.len())..]
    }

    pub fn on_now(&self, c: &Channel) -> Option<&Programme> {
        self.of(c).first().filter(|p| p.from <= now())
    }

    /// What another guide knows is added; what is here already stays.
    pub fn join(&mut self, other: Guide) {
        let at = self.days.len();
        self.days.extend(other.days);
        for (mine, theirs) in [(&mut self.by_id, other.by_id), (&mut self.by_name, other.by_name)] {
            for (k, i) in theirs {
                mine.entry(k).or_insert(at + i);
            }
        }
    }
}

/// «AR: beIN SPORTS 1 FHD» and «beIN Sports 1» are one channel.
fn letters(name: &str) -> String {
    let name = name.to_lowercase();
    let name = match name.split_once([':', '|']) {
        Some((first, rest)) if first.trim().chars().count() <= 4 && !rest.trim().is_empty() => rest,
        _ => &name,
    };
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !matches!(*w, "hd" | "fhd" | "uhd" | "sd" | "4k" | "hevc" | "h265" | "tv" | "backup" | "1080p" | "720p"))
        .collect()
}

/// «20261223183000 +0300»
fn moment(s: &str) -> Option<i64> {
    let s = s.trim();
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(4, 6)?, n(6, 8)?);
    let (y, m2) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * m2 + 2) / 5 + d - 1 - 719_468;
    let zone = s.get(14..).map(str::trim).filter(|z| z.len() == 5).map_or(Some(0), |z| {
        let (h, m) = (z.get(1..3)?.parse::<i64>().ok()?, z.get(3..5)?.parse::<i64>().ok()?);
        Some((h * 3600 + m * 60) * if z.starts_with('-') { -1 } else { 1 })
    })?;
    Some(days * 86_400 + n(8, 10)? * 3600 + n(10, 12)? * 60 + n(12, 14).unwrap_or(0) - zone)
}

fn plain(s: &str) -> String {
    let s = s.trim().trim_start_matches("<![CDATA[").trim_end_matches("]]>").trim();
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&")
}

fn part<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let at = tag.find(&format!("{name}=\""))? + name.len() + 2;
    tag[at..].split('"').next()
}

/// The words inside the first `<name …>…</name>`.
fn inside<'a>(body: &'a str, name: &str) -> Option<&'a str> {
    let open = body.find(&format!("<{name}"))?;
    let from = open + body[open..].find('>')? + 1;
    let to = from + body[from..].find(&format!("</{name}>"))?;
    Some(&body[from..to])
}

/// Reads the text as it stands, without building a tree of a file that may hold a week of the world's television.
pub fn read(text: &str, now: i64) -> Guide {
    let mut g = Guide::default();
    let mut slots: HashMap<&str, usize> = HashMap::new();
    let slot = |g: &mut Guide, id: &str| {
        // «@SD» and «@MiddleEast» are the same channel sent in another way.
        let id = id.split('@').next().unwrap_or(id).to_lowercase();
        let next = g.days.len();
        let i = *g.by_id.entry(id.clone()).or_insert(next);
        if i == next {
            g.days.push(Vec::new());
            g.by_name.entry(letters(id.rsplit_once('.').map_or(&id, |x| x.0))).or_insert(i);
        }
        i
    };
    let mut rest = text;
    while let Some(at) = rest.find("<channel ") {
        // Programmes come after all the channels in nearly every guide; those that mix them are read all the same.
        let Some(end) = rest[at..].find("</channel>").map(|e| at + e) else { break };
        let one = &rest[at..end];
        if let Some(id) = part(one, "id") {
            let i = *slots.entry(id).or_insert_with(|| slot(&mut g, id));
            let mut names = one;
            while let Some(n) = inside(names, "display-name") {
                let key = letters(&plain(n));
                if !key.is_empty() {
                    g.by_name.entry(key).or_insert(i);
                }
                names = &names[names.find("</display-name>").map_or(names.len(), |x| x + 15)..];
            }
        }
        rest = &rest[end + 10..];
    }
    rest = text;
    while let Some(at) = rest.find("<programme ") {
        let Some(end) = rest[at..].find("</programme>").map(|e| at + e) else { break };
        let one = &rest[at..end];
        rest = &rest[end + 12..];
        let Some((tag, body)) = one.split_once('>') else { continue };
        let (Some(id), Some(from), Some(to)) = (part(tag, "channel"), part(tag, "start").and_then(moment), part(tag, "stop").and_then(moment)) else { continue };
        if to <= now || from > now + AHEAD || to <= from {
            continue;
        }
        let Some(name) = inside(body, "title").map(plain) else { continue };
        // Some guides fill their gaps with words that say there is nothing.
        if name.is_empty() || name.contains("غير متاح") || name.eq_ignore_ascii_case("no information") {
            continue;
        }
        // Nor is a channel's own name a programme.
        if letters(&name) == letters(id.split(['@', '.']).next().unwrap_or(id)) {
            continue;
        }
        let i = *slots.entry(id).or_insert_with(|| slot(&mut g, id));
        g.days[i].push(Programme { name, from, to });
    }
    for day in &mut g.days {
        day.sort_by_key(|p| p.from);
        // The same hour told twice, once for each way the channel is sent.
        let mut till = i64::MIN;
        day.retain(|p| {
            let new = p.from >= till;
            till = if new { p.to } else { till };
            new
        });
    }
    g
}

fn open(bytes: &[u8]) -> Option<String> {
    let mut out = Vec::new();
    if bytes.starts_with(&[0x1f, 0x8b]) {
        flate2::read::MultiGzDecoder::new(bytes).take(MOST_OPEN).read_to_end(&mut out).ok()?;
    } else {
        out = bytes.to_vec();
    }
    let text = String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    text.contains("<tv").then_some(text)
}

/// The guides of these addresses in one, the daily Arabic one always among them. Each is kept for some hours, and a
/// kept one is better than none.
pub async fn load(net: &Net, dir: &Path, more: &[String]) -> Guide {
    let mut all = Guide::default();
    for url in more.iter().map(String::as_str).chain([ARABIC]) {
        let path = dir.join("guides").join(name_for(url));
        let age = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        let mut bytes = if age.is_some_and(|a| a < KEPT) { std::fs::read(&path).ok() } else { None };
        if bytes.is_none() {
            match net.peek(url, &[], MOST, Duration::from_secs(60)).await {
                Ok(a) if a.status == 200 => {
                    if let Some(d) = path.parent() {
                        let _ = std::fs::create_dir_all(d);
                    }
                    let _ = write_whole(&path, &a.body);
                    bytes = Some(a.body.to_vec());
                }
                _ => bytes = std::fs::read(&path).ok(),
            }
        }
        let Some(bytes) = bytes else { continue };
        let one = tokio::task::spawn_blocking(move || open(&bytes).map(|t| read(&t, now()))).await.ok().flatten();
        all.join(one.unwrap_or_default());
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guide_is_read_and_found_by_id_and_by_name() {
        assert_eq!(moment("20261223183000 +0300"), Some(1_798_039_800));
        assert_eq!(moment("20261223153000"), Some(1_798_039_800));
        let t = now();
        let at = |x: i64| {
            // Written back by hand, so the test needs no other reader of dates.
            let (d, s) = (x.div_euclid(86_400), x.rem_euclid(86_400));
            let z = d + 719_468;
            let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
            let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let m = if mp < 10 { mp + 3 } else { mp - 9 };
            format!("{:04}{:02}{:02}{:02}{:02}{:02} +0000", yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1, s / 3600, s / 60 % 60, s % 60)
        };
        let show = |id: &str, a: i64, b: i64, name: &str| format!("<programme start=\"{}\" stop=\"{}\" channel=\"{id}\">\n<title lang=\"ar\">{name}</title></programme>", at(t + a), at(t + b));
        let text = format!(
            "<tv><channel id=\"beINSports1.qa@SD\"><display-name>BEIN SPORT 1</display-name></channel>{}{}{}{}{}</tv>",
            show("beINSports1.qa@SD", -7200, -60, "مضى"),
            show("beINSports1.qa@SD", 600, 1200, "بعده"),
            show("beINSports1.qa@SD", -60, 600, "قط &amp; فأر"),
            show("beINSports1.qa@HD", -60, 600, "مكرر"),
            show("SBC.sa@SD", -60, 600, "جدول البرامج غير متاح"),
        );
        let g = read(&text, t);
        let c = |known: &str, name: &str| Channel { known: known.into(), name: name.into(), ..Default::default() };
        assert_eq!(g.of(&c("beINSports1.qa", "")).iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["قط & فأر", "بعده"]);
        assert_eq!(g.on_now(&c("", "AR: beIN SPORTS 1 FHD")).map(|p| p.name.as_str()), Some("قط & فأر"));
        assert!(g.on_now(&c("SBC.sa", "SBC")).is_none() && g.of(&c("", "beIN Sports 2")).is_empty());
    }
}
