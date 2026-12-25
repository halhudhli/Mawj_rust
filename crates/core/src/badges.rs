//! Badges of a source: small signs for its picture, its sound and how it was made. Those we know are
//! written; others come as pictures from a list at an address, in the way of «Fusion».

use crate::model::text;
use crate::streams::Stream;
use fancy_regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// As many lists as the original keeps.
pub const MOST: usize = 3;
/// A list longer than this would hold every source back.
const RULES: usize = 400;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub name: String,
    pub pattern: String,
    pub picture: String,
    /// Behind the picture, and around it; 0 for none.
    pub fill: u32,
    pub line: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct List {
    pub url: String,
    pub on: bool,
    pub rules: Vec<Rule>,
}

/// «#RRGGBB» or «#AARRGGBB».
fn colour(s: &str) -> u32 {
    let s = s.trim().trim_start_matches('#');
    match s.len() {
        6 => u32::from_str_radix(s, 16).map_or(0, |c| c | 0xff00_0000),
        8 => u32::from_str_radix(s, 16).unwrap_or(0),
        _ => 0,
    }
}

pub fn read(url: &str, body: &str) -> Result<List, &'static str> {
    let v: Value = serde_json::from_str(body.trim_start_matches('\u{feff}')).map_err(|_| "لا يحتوي هذا الرابط على قائمة شارات")?;
    let all = v.get("filters").and_then(Value::as_array).ok_or("لا يحتوي هذا الرابط على قائمة شارات")?;
    let rules: Vec<Rule> = all
        .iter()
        .filter(|f| f.get("isEnabled").and_then(Value::as_bool).unwrap_or(true))
        .filter_map(|f| {
            let word = |k: &str| text(f, k).unwrap_or_default().trim().to_string();
            let (name, pattern, picture) = (word("name"), word("pattern"), word("imageURL"));
            let filled = word("tagStyle").eq_ignore_ascii_case("filled");
            (!name.is_empty() && make(&pattern).is_some()).then(|| Rule {
                fill: if filled { colour(&word("tagColor")) } else { 0 },
                line: colour(&word("borderColor")),
                picture: if picture.starts_with("http") { picture } else { String::new() },
                name,
                pattern,
            })
        })
        .take(RULES)
        .collect();
    if rules.is_empty() { Err("لا توجد شارات صالحة في هذا الرابط") } else { Ok(List { url: url.into(), on: true, rules }) }
}

fn make(pattern: &str) -> Option<Regex> {
    if pattern.is_empty() || pattern.len() > 4000 {
        return None;
    }
    // One that would go round for ever gives up.
    RegexBuilder::new(pattern).backtrack_limit(20_000).delegate_size_limit(2 << 20).build().ok()
}

/// The list that is on, ready to be asked.
pub struct Ready(Vec<(Regex, usize)>);

pub fn ready(list: Option<&List>) -> Ready {
    Ready(list.into_iter().flat_map(|l| l.rules.iter().enumerate()).filter_map(|(i, r)| Some((make(&r.pattern)?, i))).collect())
}

impl Ready {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Which rules a source meets, each picture once.
    pub fn of(&self, s: &Stream, list: &List) -> Vec<usize> {
        let words = [s.torrent.as_ref().map_or("", |t| t.file.as_str()), &s.file, &s.name, &s.about, &s.addon];
        let mut all: Vec<String> = words.iter().map(|w| w.trim()).filter(|w| !w.is_empty()).map(String::from).collect();
        all.push(all.join(" "));
        let mut out: Vec<usize> = Vec::new();
        for (r, i) in &self.0 {
            let Some(rule) = list.rules.get(*i) else { continue };
            let same = |o: &usize| list.rules.get(*o).is_some_and(|x| if rule.picture.is_empty() { x.name == rule.name } else { x.picture == rule.picture });
            if !out.iter().any(same) && all.iter().any(|w| r.is_match(w).unwrap_or(false)) {
                out.push(*i);
            }
        }
        out
    }
}

/// What a written badge speaks of, which gives it its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Of {
    Picture = 0,
    Sound = 1,
    Made = 2,
    Words = 3,
}

pub fn kind(tag: &str) -> Of {
    match tag {
        "Dolby Vision" | "HDR10+" | "HDR" => Of::Picture,
        "Atmos" | "TrueHD" | "DTS-HD" | "DTS" | "7.1" | "5.1" => Of::Sound,
        t if t.chars().any(|c| ('\u{600}'..'\u{700}').contains(&c)) => Of::Words,
        _ => Of::Made,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_badges() {
        let body = r##"{"filters":[
          {"id":"1","name":"4K","pattern":"(?i)\\b(2160p|4k)\\b","imageURL":"https://x/4k.png","tagColor":"#112233","tagStyle":"filled","borderColor":"#80FFFFFF"},
          {"name":"4K again","pattern":"2160","imageURL":"https://x/4k.png"},
          {"name":"DV not HDR","pattern":"(?i)^(?!.*hdr).*\\bdv\\b","imageURL":"https://x/dv.png","tagColor":"#112233"},
          {"name":"off","pattern":"x","isEnabled":false},
          {"name":"broken","pattern":"("},
          {"name":"slow","pattern":"(?=(a+)+$)b","imageURL":""}],"groups":[]}"##;
        let l = read("https://x", body).unwrap();
        assert_eq!(l.rules.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["4K", "4K again", "DV not HDR", "slow"]);
        assert_eq!((l.rules[0].fill, l.rules[0].line, l.rules[2].fill), (0xff11_2233, 0x80ff_ffff, 0));
        let r = ready(Some(&l));
        let s = |name: &str| Stream { name: name.into(), ..Default::default() };
        assert_eq!(r.of(&s("Film 2160p DV"), &l), [0, 2]);
        assert_eq!(r.of(&s("Film 2160p DV HDR"), &l), [0]);
        assert_eq!(r.of(&s(&"a".repeat(3000)), &l), [] as [usize; 0]);
        assert!(read("u", "<html>").is_err() && read("u", r#"{"filters":[]}"#).is_err());
        assert!(ready(None).is_empty());
        assert_eq!([kind("HDR"), kind("Atmos"), kind("REMUX"), kind("ترجمة عربية")], [Of::Picture, Of::Sound, Of::Made, Of::Words]);
    }
}
