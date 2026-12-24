//! «الترجمة»: the story in Arabic, and names from other scripts in English letters.
//! One question for a whole page, and nothing is ever asked twice.

use crate::cache::{name_for, write_whole};
use crate::details::Details;
use crate::net::Net;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const SERVER: &str = "https://generativelanguage.googleapis.com";
/// The second is only for when the first is busy or gone.
const MODELS: &[&str] = &["gemini-3.5-flash-lite", "gemini-3.1-flash-lite", "gemini-flash-lite-latest"];
const REMEMBERED: usize = 3000;
const LONGEST: usize = 3000;
const PEOPLE: usize = 24;

#[derive(Clone, Copy, PartialEq)]
enum Letters {
    None,
    Arabic,
    Latin,
    Other,
}

/// What a text is mostly written in.
fn letters(text: &str) -> Letters {
    let (mut arabic, mut latin, mut other) = (0, 0, 0);
    for c in text.chars().filter(|c| c.is_alphabetic()) {
        match c {
            '\u{0600}'..='\u{06ff}' | '\u{0750}'..='\u{077f}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}' => arabic += 1,
            '\0'..='\u{024f}' | '\u{1e00}'..='\u{1eff}' => latin += 1,
            // One Chinese or Korean sign says as much as a few Latin letters.
            _ => other += 2,
        }
    }
    match arabic.max(latin).max(other) {
        0 => Letters::None,
        n if n == arabic => Letters::Arabic,
        n if n == latin => Letters::Latin,
        _ => Letters::Other,
    }
}

/// Written in neither Arabic nor English letters.
pub fn foreign(text: &str) -> bool {
    letters(text) == Letters::Other
}

/// Written in Arabic.
pub fn arabic(text: &str) -> bool {
    letters(text) == Letters::Arabic
}

/// What one page still lacks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wish {
    pub about: Option<String>,
    pub title: Option<String>,
    pub people: Vec<String>,
    pub episodes: Vec<String>,
    /// Helps to recognise the work: its kind, its year and who made it.
    pub hint: String,
}

impl Wish {
    pub fn is_empty(&self) -> bool {
        self.about.is_none() && self.title.is_none() && self.people.is_empty() && self.episodes.is_empty()
    }
}

/// Everything translated so far, the oldest first.
#[derive(Default)]
pub struct Words {
    path: PathBuf,
    order: Vec<String>,
    known: HashMap<String, String>,
}

fn key(kind: char, text: &str) -> String {
    format!("{kind}{}", name_for(text.trim()))
}

impl Words {
    pub fn load(dir: &Path) -> Words {
        let path = dir.join("words.json");
        let list: Vec<(String, String)> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Words { path, order: list.iter().map(|w| w.0.clone()).collect(), known: list.into_iter().collect() }
    }

    fn get(&self, kind: char, text: &str) -> Option<&str> {
        self.known.get(&key(kind, text)).map(String::as_str)
    }

    pub fn about(&self, text: &str) -> Option<&str> {
        self.get('a', text)
    }

    /// A name to show: as it came, unless it is in another script and its English form is known.
    pub fn name<'a>(&'a self, text: &'a str) -> &'a str {
        if foreign(text) { self.get('n', text).unwrap_or(text) } else { text }
    }

    pub fn wish(&self, d: &Details, season: i32) -> Wish {
        let unknown = |n: &&String| foreign(n) && self.get('n', n).is_none();
        let mut people: Vec<String> = Vec::new();
        let roles = d.cast.iter().filter_map(|p| p.role.as_ref());
        for n in d.directors.iter().chain(d.cast.iter().take(20).map(|p| &p.name)).chain(roles).filter(unknown) {
            if !people.contains(n) && people.len() < PEOPLE {
                people.push(n.clone());
            }
        }
        let t = &d.title;
        let known: Vec<&str> = d.directors.iter().chain(d.cast.iter().map(|p| &p.name)).take(5).map(String::as_str).collect();
        Wish {
            about: t.description.clone().filter(|a| !matches!(letters(a), Letters::Arabic | Letters::None) && self.about(a).is_none()),
            title: Some(t.name.clone()).filter(|n| unknown(&n)),
            people,
            episodes: d.episodes.iter().filter(|e| e.season == season).map(|e| &e.title).filter(unknown).take(60).cloned().collect(),
            hint: format!("{}, {}, {}", t.kind, t.year.as_deref().unwrap_or("year unknown"), known.join(", ")),
        }
    }

    /// Takes in an answer and returns whether anything in it was of use.
    pub fn learn(&mut self, answer: Vec<(String, String)>) -> bool {
        let any = !answer.is_empty();
        for (k, v) in answer {
            if self.known.insert(k.clone(), v).is_none() {
                self.order.push(k);
            }
        }
        if self.order.len() > REMEMBERED {
            for old in self.order.drain(..self.order.len() - REMEMBERED) {
                self.known.remove(&old);
            }
        }
        any
    }

    /// Where to keep it, and what.
    pub fn whole(&self) -> (PathBuf, Vec<u8>) {
        let list: Vec<(&String, &String)> = self.order.iter().filter_map(|k| self.known.get_key_value(k)).collect();
        (self.path.clone(), serde_json::to_vec(&list).unwrap_or_default())
    }
}

pub fn keep(whole: (PathBuf, Vec<u8>)) {
    let _ = write_whole(&whole.0, &whole.1);
}

/// Why nothing came.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// The key is wrong or has been taken back.
    Refused,
    /// The service is not offered where the tablet is.
    Place,
    /// The key's share for today is used up.
    DayOver,
    Busy,
    Other(String),
}

impl Trouble {
    /// Asking again before this much time would be of no use.
    pub fn wait(&self) -> Duration {
        Duration::from_secs(if matches!(self, Trouble::Busy | Trouble::Other(_)) { 60 } else { 3600 })
    }
}

/// A key as it was pasted: without the spaces and line ends that come along. Nothing if it cannot be one.
pub fn clean_key(pasted: &str) -> Option<String> {
    let k: String = pasted.chars().filter(|c| !c.is_whitespace()).collect();
    ((20..=200).contains(&k.len()) && k.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))).then_some(k)
}

/// The smallest real question, to see whether a key works.
pub fn trial() -> Wish {
    Wish { about: Some("The sea is calm tonight.".into()), hint: "movie, 2026".into(), ..Default::default() }
}

fn question(w: &Wish) -> String {
    let mut ask = serde_json::Map::new();
    let mut rules = vec![format!("The work: {}.", w.hint), "Return only JSON with exactly the same keys as the input.".to_string()];
    if let Some(a) = &w.about {
        ask.insert("about".into(), json!(a.chars().take(LONGEST).collect::<String>()));
        rules.push("\"about\": translate into clear, natural Modern Standard Arabic (الفصحى), not word for word, adding and leaving out nothing. Inside this text write the names of people and places in Arabic letters.".into());
    }
    if let Some(t) = &w.title {
        ask.insert("title".into(), json!(t));
        rules.push("\"title\": the work's official international English title if it has one; otherwise a faithful short English translation. No Arabic here.".into());
    }
    if !w.people.is_empty() {
        ask.insert("people".into(), json!(w.people));
        rules.push("\"people\": the same names in Latin letters, as they are usually spelled in English credits (Chinese: Pinyin without tone marks, as «Zhang Ziyi»). Same order, same count.".into());
    }
    if !w.episodes.is_empty() {
        ask.insert("episodes".into(), json!(w.episodes));
        rules.push("\"episodes\": the episode titles in English. Same order, same count.".into());
    }
    format!("{}\n\nInput:\n{}", rules.join("\n"), Value::Object(ask))
}

/// Reads the model's words. Only what looks right is taken; the rest stays as it was.
fn read(w: &Wish, body: &[u8]) -> Option<Vec<(String, String)>> {
    let v: Value = serde_json::from_slice(body).ok()?;
    let said: String = v.pointer("/candidates/0/content/parts")?.as_array()?.iter().filter(|p| p.get("thought").is_none()).filter_map(|p| p.get("text")?.as_str()).collect();
    let inner = said.get(said.find('{')?..=said.rfind('}')?)?;
    let v: Value = serde_json::from_str(inner).ok()?;
    let mut out = Vec::new();
    let one = |k: &str| v.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    if let (Some(a), Some(s)) = (&w.about, one("about")) {
        if letters(s) == Letters::Arabic {
            out.push((key('a', a), s.to_string()));
        }
    }
    if let (Some(t), Some(s)) = (&w.title, one("title")) {
        if letters(s) == Letters::Latin {
            out.push((key('n', t), s.to_string()));
        }
    }
    for (name, asked) in [("people", &w.people), ("episodes", &w.episodes)] {
        // A list of another length cannot be matched to the names it answers.
        let Some(list) = v.get(name).and_then(Value::as_array).filter(|l| l.len() == asked.len()) else { continue };
        for (from, to) in asked.iter().zip(list) {
            if let Some(to) = to.as_str().map(str::trim).filter(|s| letters(s) == Letters::Latin) {
                out.push((key('n', from), to.to_string()));
            }
        }
    }
    Some(out)
}

/// What a refusal means.
pub fn trouble(status: u16, said: &str) -> Trouble {
    match status {
        400 | 403 if said.contains("location is not supported") => Trouble::Place,
        401 | 403 => Trouble::Refused,
        400 if said.contains("API key") || said.contains("API_KEY") => Trouble::Refused,
        429 if said.contains("PerDay") => Trouble::DayOver,
        429 | 500 | 503 | 504 => Trouble::Busy,
        _ => Trouble::Other(format!("HTTP {status}")),
    }
}

pub async fn ask(net: &Net, server: &str, secret: &str, w: &Wish) -> Result<Vec<(String, String)>, Trouble> {
    let body = json!({
        "contents": [{ "role": "user", "parts": [{ "text": question(w) }] }],
        "generationConfig": { "temperature": 0.2, "responseMimeType": "application/json" },
    });
    let mut trouble = Trouble::Other("no answer".into());
    for model in MODELS {
        // The key travels in a header, so it never shows in an address or an error.
        let headers = [("x-goog-api-key", secret.to_string())];
        match net.exchange(&format!("{server}/v1beta/models/{model}:generateContent"), &headers, Some(&body)).await {
            Ok((200, b)) => match read(w, &b) {
                Some(out) => return Ok(out),
                None => trouble = Trouble::Other("an answer that cannot be read".into()),
            },
            Ok((status, b)) => {
                trouble = self::trouble(status, &String::from_utf8_lossy(&b));
                // These are the same for every model.
                if matches!(trouble, Trouble::Place | Trouble::Refused) {
                    return Err(trouble);
                }
            }
            Err((e, _)) => trouble = Trouble::Other(e),
        }
    }
    Err(trouble)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::details::{Episode, Person};
    use crate::model::Title;

    fn page() -> Details {
        Details {
            title: Title { id: "tt1".into(), kind: "series".into(), name: "红衣".into(), description: Some("一名女子回到城市。".into()), year: Some("2026".into()), ..Default::default() },
            directors: vec!["Bo Yin".into()],
            cast: vec![Person { name: "章子怡".into(), role: Some("Chao Xi".into()), ..Default::default() }, Person { name: "Zhang Jinming".into(), ..Default::default() }],
            episodes: vec![
                Episode { season: 1, number: 1, title: "归来".into(), ..Default::default() },
                Episode { season: 1, number: 2, title: "Episode 2".into(), ..Default::default() },
                Episode { season: 2, number: 1, title: "夜".into(), ..Default::default() },
            ],
            ..Default::default()
        }
    }

    fn answer(inner: &str) -> Vec<u8> {
        json!({"candidates":[{"content":{"parts":[{"text": inner}]}}]}).to_string().into_bytes()
    }

    #[test]
    fn a_page_is_asked_once_and_remembered() {
        let dir = std::env::temp_dir().join(format!("mawj-words-{}", std::process::id()));
        let mut words = Words::load(&dir);
        let w = words.wish(&page(), 1);
        assert_eq!((w.title.as_deref(), &w.people[..], &w.episodes[..]), (Some("红衣"), &["章子怡".to_string()][..], &["归来".to_string()][..]));
        assert!(!question(&w).contains("Zhang Jinming\""));
        let got = read(&w, &answer("```json\n{\"about\":\"تعود امرأة إلى المدينة.\",\"title\":\"Red Dress\",\"people\":[\"Zhang Ziyi\"],\"episodes\":[\"The Return\"]}\n```")).unwrap();
        assert!(words.learn(got));
        keep(words.whole());
        let words = Words::load(&dir);
        assert!(words.wish(&page(), 1).is_empty());
        assert_eq!(words.wish(&page(), 2).episodes, ["夜"]);
        assert_eq!((words.name("章子怡"), words.name("Bo Yin"), words.name("夜")), ("Zhang Ziyi", "Bo Yin", "夜"));
        assert_eq!(words.about("一名女子回到城市。"), Some("تعود امرأة إلى المدينة."));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_pasted_key_is_cleaned() {
        assert_eq!(clean_key(" abcdefghij_klmnop-1234\n").as_deref(), Some("abcdefghij_klmnop-1234"));
        assert!(clean_key("short").is_none() && clean_key("https://aistudio.google.com/apikey").is_none());
        assert!(!trial().is_empty());
    }

    #[test]
    fn a_strange_answer_changes_nothing() {
        let w = Words::default().wish(&page(), 1);
        // Another language, a name left as it was, and a list too short.
        assert_eq!(read(&w, &answer(r#"{"about":"A woman returns.","title":"红衣","people":[],"episodes":["归来"]}"#)), Some(vec![]));
        assert_eq!(read(&w, b"{}"), None);
        let mut d = page();
        d.title.description = Some("قصة عربية فيها Night Ferry".into());
        d.title.name = "Night Ferry".into();
        let w = Words::default().wish(&d, 3);
        assert_eq!((w.about, w.title), (None, None));
    }
}
