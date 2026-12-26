//! «ديبريد»: paid services that hold torrents already and give a direct address. Each works by the owner's own key.

use crate::net::{Body, Net};
use crate::swarm::{is_film, Torrent};
use regex_lite::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum House {
    RealDebrid,
    TorBox,
    Premiumize,
    AllDebrid,
}

pub const HOUSES: [House; 4] = [House::RealDebrid, House::TorBox, House::Premiumize, House::AllDebrid];

impl House {
    pub fn name(self) -> &'static str {
        ["Real-Debrid", "TorBox", "Premiumize", "AllDebrid"][self as usize]
    }

    /// Where its key is found.
    pub fn page(self) -> &'static str {
        ["https://real-debrid.com/apitoken", "https://torbox.app/settings", "https://www.premiumize.me/account", "https://alldebrid.com/apikeys"][self as usize]
    }

    fn at(self) -> String {
        std::env::var("MAWJ_DEBRID").unwrap_or_else(|_| ["https://api.real-debrid.com", "https://api.torbox.app", "https://www.premiumize.me", "https://api.alldebrid.com"][self as usize].into())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// It is not held there, and waiting for it is not what an evening is for.
    NotReady,
    /// The key is wrong, or what was paid for has ended.
    Refused,
    NoFilm,
    Other(String),
}

impl Trouble {
    pub fn says(&self, h: House) -> String {
        match self {
            Trouble::NotReady => format!("هذا المصدر غير محفوظ في {} الآن. يُختار مصدر آخر.", h.name()),
            Trouble::Refused => format!("رفضت خدمة {} الطلب. يلزم التحقق من المفتاح والاشتراك.", h.name()),
            Trouble::NoFilm => "لا يوجد ملف فيديو في هذا المصدر".into(),
            Trouble::Other(e) => format!("تعذّر الوصول إلى {} ({e})", h.name()),
        }
    }
}

struct Desk<'a> {
    net: &'a Net,
    base: String,
    bearer: String,
}

impl Desk<'_> {
    async fn ask(&self, how: &str, path: &str, body: Body<'_>) -> Result<Value, Trouble> {
        let (status, v) = self.net.talk(how, &format!("{}{path}", self.base), &[("authorization", &self.bearer)], body).await.map_err(Trouble::Other)?;
        match status {
            200..=299 => Ok(v),
            401..=403 => Err(Trouble::Refused),
            _ => Err(Trouble::Other(format!("HTTP {status}"))),
        }
    }
}

fn desk<'a>(net: &'a Net, h: House, key: &str) -> Desk<'a> {

    Desk { net, base: h.at(), bearer: format!("Bearer {key}") }
}

/// Whose key it is and until when, in words. An error when it opens nothing.
pub async fn check(net: &Net, h: House, key: &str) -> Result<String, Trouble> {
    let d = desk(net, h, key);
    let word = |v: Option<&Value>| v.and_then(|v| v.as_str().map(String::from).or_else(|| v.as_i64().map(|n| crate::details::day_of(n / 86_400)))).unwrap_or_default();
    let (who, until, paid) = match h {
        House::RealDebrid => {
            let v = d.ask("GET", "/rest/1.0/user", Body::None).await?;
            (word(v.get("username")), word(v.get("expiration")), v.get("premium").and_then(Value::as_i64).unwrap_or(0) > 0)
        }
        House::TorBox => {
            let v = d.ask("GET", "/v1/api/user/me", Body::None).await?;
            (String::new(), word(v.pointer("/data/premium_expires_at")), v.pointer("/data/plan").and_then(Value::as_i64).unwrap_or(0) > 0)
        }
        House::Premiumize => {
            let v = d.ask("GET", "/api/account/info", Body::None).await?;
            if v.get("status").and_then(Value::as_str) != Some("success") {
                return Err(Trouble::Refused);
            }
            let until = v.get("premium_until");
            (String::new(), word(until), until.is_some_and(Value::is_number))
        }
        House::AllDebrid => {
            let v = d.ask("GET", "/v4/user?agent=mawj", Body::None).await?;
            let u = v.pointer("/data/user").ok_or(Trouble::Refused)?;
            (word(u.get("username")), word(u.get("premiumUntil")), u.get("isPremium").and_then(Value::as_bool).unwrap_or(false))
        }
    };
    let day = until.get(..10).map(crate::arabic::day).unwrap_or_default();
    let state = match (paid, day.is_empty()) {
        (true, false) => format!("الاشتراك حتى {day}"),
        (true, true) => "الاشتراك سارٍ".into(),
        _ => "بلا اشتراك سارٍ".into(),
    };
    Ok(if who.is_empty() { state } else { format!("{who}  ·  {state}") })
}

/// Which of these it holds already. Nothing when the service does not tell.
pub async fn held(net: &Net, h: House, key: &str, hashes: &[String]) -> Option<HashSet<String>> {
    if hashes.is_empty() {
        return Some(HashSet::new());
    }
    let d = desk(net, h, key);
    match h {
        House::TorBox => {
            let v = d.ask("POST", "/v1/api/torrents/checkcached?format=object", Body::Json(&serde_json::json!({ "hashes": hashes }))).await.ok()?;
            Some(v.get("data")?.as_object()?.keys().map(|k| k.to_lowercase()).collect())
        }
        House::Premiumize => {
            let fields: Vec<(&str, &str)> = hashes.iter().map(|h| ("items[]", h.as_str())).collect();
            let v = d.ask("POST", "/api/cache/check", Body::Form(&fields)).await.ok()?;
            Some(v.get("response")?.as_array()?.iter().zip(hashes).filter(|(y, _)| y.as_bool() == Some(true)).map(|(_, h)| h.clone()).collect())
        }
        _ => None,
    }
}

/// «S02E05», «2x05»: whether a file is of that episode.
fn is_place(name: &str, place: (i32, i32)) -> bool {
    let (s, e) = place;
    Regex::new(&format!(r"(?i)(?:^|[^a-z0-9])(?:s0*{s}[ ._-]*e0*{e}|0*{s}x0*{e})(?:[^0-9]|$)")).is_ok_and(|r| r.is_match(name))
}

/// The file that was meant: the episode by its mark, then the add-on's own number or name, then the longest film.
fn choose(files: &[(String, u64)], want: &Torrent, place: Option<(i32, i32)>) -> Option<usize> {
    let end = |n: &str| n.rsplit(['/', '\\']).next().unwrap_or(n).to_lowercase();
    let film = |i: &usize| files.get(*i).is_some_and(|f| is_film(&f.0));
    let named = (!want.file.is_empty()).then(|| (0..files.len()).find(|i| film(i) && end(&files[*i].0) == end(&want.file))).flatten();
    let marked = || place.and_then(|p| (0..files.len()).filter(film).filter(|i| is_place(&end(&files[*i].0), p)).max_by_key(|i| files[*i].1));
    let films = (0..files.len()).filter(film).count();
    named
        .or_else(marked)
        .or_else(|| want.index.filter(film))
        // A whole season with no marks is not to be guessed at.
        .or_else(|| (place.is_none() || films == 1).then(|| (0..files.len()).filter(film).max_by_key(|i| files[*i].1)).flatten())
}

fn magnet(t: &Torrent) -> String {
    let trackers: String = t.trackers.iter().take(8).map(|t| format!("&tr={}", crate::addon::encode(t).replace(':', "%3A"))).collect();
    format!("magnet:?xt=urn:btih:{}{trackers}", t.hash)
}

/// A direct address for the film in it.
pub async fn open(net: &Net, h: House, key: &str, t: &Torrent, place: Option<(i32, i32)>) -> Result<String, Trouble> {
    let d = desk(net, h, key);
    let m = magnet(t);
    let odd = || Trouble::Other("إجابة غير مفهومة".into());
    let word = |v: Option<&Value>| v.and_then(Value::as_str).filter(|s| s.starts_with("http")).map(String::from);
    let list = |v: Option<&Value>, name: &str, size: &str| -> Vec<(String, u64)> {
        v.and_then(Value::as_array).into_iter().flatten().map(|f| (f.get(name).and_then(Value::as_str).unwrap_or_default().to_string(), f.get(size).and_then(Value::as_u64).unwrap_or(0))).collect()
    };
    match h {
        House::RealDebrid => {
            let v = d.ask("POST", "/rest/1.0/torrents/addMagnet", Body::Form(&[("magnet", &m)])).await?;
            let id = v.get("id").and_then(Value::as_str).ok_or_else(odd)?.to_string();
            let got = real(&d, &id, t, place).await;
            // What was not ready is not left among the owner's things.
            if got.is_err() {
                let _ = d.ask("DELETE", &format!("/rest/1.0/torrents/delete/{id}"), Body::None).await;
            }
            let link = got?;
            let v = d.ask("POST", "/rest/1.0/unrestrict/link", Body::Form(&[("link", &link)])).await?;
            word(v.get("download")).ok_or_else(odd)
        }
        House::TorBox => {
            const EDGE: &str = "mawj-7f3a91c2";
            let mut b = String::new();
            for (k, v) in [("magnet", m.as_str()), ("add_only_if_cached", "true"), ("allow_zip", "false")] {
                b += &format!("--{EDGE}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n");
            }
            b += &format!("--{EDGE}--\r\n");
            let v = match d.ask("POST", "/v1/api/torrents/createtorrent", Body::Raw(&format!("multipart/form-data; boundary={EDGE}"), b.into_bytes())).await {
                Ok(v) if v.get("success").and_then(Value::as_bool) != Some(false) => v,
                Ok(_) => return Err(Trouble::NotReady),
                Err(Trouble::Other(e)) if e.contains("400") || e.contains("404") || e.contains("500") => return Err(Trouble::NotReady),
                Err(e) => return Err(e),
            };
            let id = v.pointer("/data/torrent_id").and_then(Value::as_i64).ok_or(Trouble::NotReady)?;
            let mut files = Vec::new();
            let mut numbers = Vec::new();
            for wait in [0, 1, 2] {
                tokio::time::sleep(Duration::from_secs(wait)).await;
                let v = d.ask("GET", &format!("/v1/api/torrents/mylist?id={id}&bypass_cache=true"), Body::None).await?;
                files = list(v.pointer("/data/files"), "name", "size");
                numbers = v.pointer("/data/files").and_then(Value::as_array).into_iter().flatten().map(|f| f.get("id").and_then(Value::as_i64).unwrap_or(0)).collect();
                if !files.is_empty() {
                    break;
                }
            }
            let n = numbers[choose(&files, t, place).ok_or(Trouble::NoFilm)?];
            let v = d.ask("GET", &format!("/v1/api/torrents/requestdl?token={}&torrent_id={id}&file_id={n}&zip_link=false&redirect=false", crate::addon::encode(key)), Body::None).await?;
            word(v.get("data")).ok_or_else(odd)
        }
        House::Premiumize => {
            let v = d.ask("POST", "/api/transfer/directdl", Body::Form(&[("src", &m)])).await?;
            if v.get("status").and_then(Value::as_str) != Some("success") {
                return Err(Trouble::NotReady);
            }
            let files = list(v.get("content"), "path", "size");
            let i = choose(&files, t, place).ok_or(Trouble::NoFilm)?;
            let f = &v["content"][i];
            word(f.get("link")).or_else(|| word(f.get("stream_link"))).ok_or_else(odd)
        }
        House::AllDebrid => {
            let v = d.ask("POST", "/v4/magnet/upload?agent=mawj", Body::Form(&[("magnets[]", &m)])).await?;
            let one = v.pointer("/data/magnets/0").ok_or(Trouble::Refused)?;
            let id = one.get("id").and_then(Value::as_i64).ok_or(Trouble::NotReady)?.to_string();
            if one.get("ready").and_then(Value::as_bool) != Some(true) {
                let _ = d.ask("POST", "/v4/magnet/delete?agent=mawj", Body::Form(&[("id", &id)])).await;
                return Err(Trouble::NotReady);
            }
            let v = d.ask("POST", "/v4/magnet/files?agent=mawj", Body::Form(&[("id[]", &id)])).await?;
            let mut found: Vec<(String, u64, String)> = Vec::new();
            leaves(v.pointer("/data/magnets/0/files").unwrap_or(&Value::Null), &mut found);
            let files: Vec<(String, u64)> = found.iter().map(|f| (f.0.clone(), f.1)).collect();
            // Its numbers are its own, so the add-on's is of no use here.
            let i = choose(&files, &Torrent { index: None, ..t.clone() }, place).ok_or(Trouble::NoFilm)?;
            let v = d.ask("POST", "/v4/link/unlock?agent=mawj", Body::Form(&[("link", &found[i].2)])).await?;
            word(v.pointer("/data/link")).ok_or_else(odd)
        }
    }
}

/// Folders within folders: each has a name, and either a size and a link or more of the same.
fn leaves(v: &Value, out: &mut Vec<(String, u64, String)>) {
    for f in v.as_array().into_iter().flatten() {
        match (f.get("e"), f.get("l").and_then(Value::as_str)) {
            (Some(more), _) => leaves(more, out),
            (_, Some(l)) => out.push((f.get("n").and_then(Value::as_str).unwrap_or_default().into(), f.get("s").and_then(Value::as_u64).unwrap_or(0), l.into())),
            _ => {}
        }
    }
}

async fn real(d: &Desk<'_>, id: &str, t: &Torrent, place: Option<(i32, i32)>) -> Result<String, Trouble> {
    let mut chosen = false;
    for turn in 0..12u64 {
        tokio::time::sleep(Duration::from_millis(if turn == 0 { 0 } else { 700 })).await;
        let v = d.ask("GET", &format!("/rest/1.0/torrents/info/{id}"), Body::None).await?;
        match v.get("status").and_then(Value::as_str).unwrap_or_default() {
            "waiting_files_selection" if !chosen => {
                let all: Vec<&Value> = v.get("files").and_then(Value::as_array).into_iter().flatten().collect();
                let files: Vec<(String, u64)> = all.iter().map(|f| (f.get("path").and_then(Value::as_str).unwrap_or_default().into(), f.get("bytes").and_then(Value::as_u64).unwrap_or(0))).collect();
                let n = all[choose(&files, t, place).ok_or(Trouble::NoFilm)?].get("id").and_then(Value::as_i64).unwrap_or(1).to_string();
                d.ask("POST", &format!("/rest/1.0/torrents/selectFiles/{id}"), Body::Form(&[("files", &n)])).await?;
                chosen = true;
            }
            "downloaded" => return v.pointer("/links/0").and_then(Value::as_str).map(String::from).ok_or(Trouble::NoFilm),
            // Held already, it passes through these in a moment; otherwise they last.
            "magnet_conversion" | "queued" | "waiting_files_selection" => {}
            "downloading" if turn < 6 => {}
            _ => return Err(Trouble::NotReady),
        }
    }
    Err(Trouble::NotReady)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_right_file() {
        let f = |n: &str, s: u64| (n.to_string(), s);
        let pack = [f("Show/S02E04.mkv", 9), f("Show/Show.S02E05.1080p.mkv", 5), f("Show/s02e15.mkv", 7), f("x.nfo", 1)];
        let t = |file: &str, index| Torrent { file: file.into(), index, ..Default::default() };
        assert_eq!(choose(&pack, &t("", None), Some((2, 5))), Some(1));
        assert_eq!(choose(&pack, &t("s02e04.MKV", None), Some((2, 5))), Some(0));
        assert_eq!(choose(&pack, &t("", Some(2)), Some((3, 1))), Some(2));
        assert_eq!(choose(&pack, &t("", None), Some((3, 1))), None);
        assert_eq!(choose(&pack, &t("", Some(3)), None), Some(0));
        assert!(is_place("Show 2x05 Name.mkv", (2, 5)) && !is_place("S12E05.mkv", (2, 5)) && !is_place("s02e055.mkv", (2, 5)));
        let mut out = Vec::new();
        leaves(&serde_json::json!([{"n":"d","e":[{"n":"a.mkv","s":4,"l":"https://a"}]},{"n":"b.txt","s":1,"l":"https://b"}]), &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(magnet(&Torrent { hash: "ab".into(), trackers: vec!["udp://a:1/x".into()], ..Default::default() }), "magnet:?xt=urn:btih:ab&tr=udp%3A%2F%2Fa%3A1%2Fx");
    }
}
