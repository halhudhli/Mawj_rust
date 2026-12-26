//! Jellyfin and Emby: the owner's own films on a machine at home. The two speak nearly the same words.

use crate::addon::encode;
use crate::model::{text, Title};
use crate::net::{Body, Net};
use crate::streams::{describe, Stream};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Server {
    /// «Jellyfin» or «Emby».
    pub sort: String,
    pub name: String,
    pub base: String,
    pub user: String,
    pub who: String,
    pub token: String,
    pub device: String,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Server({} {})", self.sort, self.name)
    }
}

/// «192.168.1.5:8096», «https://home.example/jellyfin/web/index.html» and the like as an address to speak to.
pub fn address(said: &str) -> Option<String> {
    let s = said.trim().split(['?', '#']).next()?.trim_end_matches('/');
    let s = s.trim_end_matches("/web/index.html").trim_end_matches("/web").trim_end_matches('/');
    if s.is_empty() || s.contains(char::is_whitespace) {
        return None;
    }
    Some(if s.starts_with("http://") || s.starts_with("https://") { s.to_string() } else { format!("http://{s}") })
}

fn badge(device: &str, token: &str) -> String {
    let end = if token.is_empty() { String::new() } else { format!(", Token=\"{token}\"") };
    format!("MediaBrowser Client=\"Mawj\", Device=\"Tablet\", DeviceId=\"{device}\", Version=\"0.20\"{end}")
}

pub async fn enter(net: &Net, base: &str, who: &str, pass: &str, device: &str) -> Result<Server, String> {
    let say = |status: u16| match status {
        401 | 403 => "اسم المستخدم أو كلمة المرور غير صحيحة".to_string(),
        404 => "لا يوجد خادم Jellyfin أو Emby على هذا العنوان".into(),
        s => format!("ردّ الخادم بخطأ ({s})"),
    };
    let mine = badge(device, "");
    let head = [("authorization", mine.as_str()), ("x-emby-authorization", mine.as_str())];
    let ask = async {
        let (status, info) = net.talk("GET", &format!("{base}/System/Info/Public"), &[], Body::None).await.map_err(|_| "تعذّر الوصول إلى الخادم. يلزم أن يكون على الشبكة نفسها أو بعنوان خارجي".to_string())?;
        if status != 200 {
            return Err(say(status));
        }
        let sort = if text(&info, "ProductName").is_some_and(|p| p.contains("Jellyfin")) { "Jellyfin" } else { "Emby" };
        let (status, v) = net.talk("POST", &format!("{base}/Users/AuthenticateByName"), &head, Body::Json(&json!({ "Username": who, "Pw": pass }))).await?;
        if status != 200 {
            return Err(say(status));
        }
        Ok(Server {
            sort: sort.into(),
            name: text(&info, "ServerName").unwrap_or(sort.into()),
            base: base.into(),
            user: v.pointer("/User/Id").and_then(Value::as_str).ok_or("إجابة غير مفهومة")?.into(),
            who: v.pointer("/User/Name").and_then(Value::as_str).unwrap_or(who).into(),
            token: text(&v, "AccessToken").ok_or("إجابة غير مفهومة")?,
            device: device.into(),
        })
    };
    tokio::time::timeout(Duration::from_secs(20), ask).await.unwrap_or(Err("لم يرد الخادم في الوقت المحدد".into()))
}

impl Server {
    async fn ask(&self, net: &Net, how: &str, path: &str, body: Body<'_>) -> Result<Value, String> {
        let mine = badge(&self.device, &self.token);
        let head = [("authorization", mine.as_str()), ("x-emby-token", self.token.as_str())];
        let (status, v) = tokio::time::timeout(Duration::from_secs(15), net.talk(how, &format!("{}{path}", self.base), &head, body)).await.map_err(|_| "slow".to_string())??;
        if (200..300).contains(&status) { Ok(v) } else { Err(format!("HTTP {status}")) }
    }

    fn picture(&self, id: &str, what: &str, width: u32) -> String {
        format!("{}/Items/{id}/Images/{what}?maxWidth={width}&quality=90", self.base)
    }

    fn title(&self, v: &Value) -> Option<Title> {
        let id = text(v, "Id")?;
        let ids = v.get("ProviderIds").unwrap_or(&Value::Null);
        let of = |a: &str, b: &str| text(ids, a).or_else(|| text(ids, b));
        let known = of("Imdb", "IMDB").filter(|i| i.starts_with("tt")).or_else(|| of("Tmdb", "TMDB").map(|n| format!("tmdb:{n}")))?;
        let series = text(v, "Type").as_deref() == Some("Series");
        Some(Title {
            id: known,
            kind: if series { "series" } else { "movie" }.into(),
            name: text(v, "Name")?,
            poster: Some(self.picture(&id, "Primary", 480)),
            background: v.get("BackdropImageTags").and_then(Value::as_array).filter(|a| !a.is_empty()).map(|_| self.picture(&id, "Backdrop", 1600)),
            description: text(v, "Overview"),
            year: text(v, "ProductionYear"),
            rating: v.get("CommunityRating").and_then(Value::as_f64).map(|r| format!("{r:.1}")),
            genres: v.get("Genres").and_then(Value::as_array).into_iter().flatten().filter_map(|g| g.as_str().map(String::from)).collect(),
            ..Default::default()
        })
    }

    /// What was added last, films or series, and how many of it have no number the app could know them by.
    pub async fn newest(&self, net: &Net, series: bool, from: usize) -> Result<(Vec<Title>, bool), String> {
        const MANY: usize = 60;
        let kind = if series { "Series" } else { "Movie" };
        let v = self.ask(net, "GET", &format!("/Users/{}/Items?Recursive=true&IncludeItemTypes={kind}&SortBy=DateCreated,SortName&SortOrder=Descending&Fields=ProviderIds,Overview,Genres,ProductionYear&StartIndex={from}&Limit={MANY}", self.user), Body::None).await?;
        let all = v.get("Items").and_then(Value::as_array).cloned().unwrap_or_default();
        Ok((all.iter().filter_map(|i| self.title(i)).collect(), all.len() == MANY))
    }

    /// The same work on this machine, ready to play. `names` are all it is known by, the likeliest first.
    pub async fn sources(&self, net: &Net, series: bool, names: &[String], imdb: Option<&str>, film: Option<u64>, place: Option<(i32, i32)>) -> Result<Vec<Stream>, String> {
        let kind = if series { "Series" } else { "Movie" };
        let fields = "Fields=ProviderIds,MediaSources,ProductionYear";
        // The search there finds a work by its first words; what it finds is then told by its numbers.
        let mine = |i: &&Value| {
            let ids = i.get("ProviderIds").unwrap_or(&Value::Null);
            let is = |a: &str, b: &str, n: Option<String>| n.is_some_and(|n| text(ids, a).or_else(|| text(ids, b)) == Some(n));
            is("Imdb", "IMDB", imdb.map(String::from)) || is("Tmdb", "TMDB", film.map(|n| n.to_string()))
        };
        let mut item = None;
        for (i, name) in names.iter().enumerate() {
            let words = name.split_whitespace().take(3).collect::<Vec<_>>().join(" ");
            if words.is_empty() || item.is_some() || names[..i].contains(name) {
                continue;
            }
            let v = self.ask(net, "GET", &format!("/Users/{}/Items?Recursive=true&IncludeItemTypes={kind}&SearchTerm={}&{fields}&Limit=30", self.user, encode(&words)), Body::None).await?;
            item = v.get("Items").and_then(Value::as_array).into_iter().flatten().find(mine).cloned();
        }
        let Some(item) = item else { return Ok(Vec::new()) };
        let item = match place {
            None => item,
            Some((s, e)) => {
                let id = text(&item, "Id").unwrap_or_default();
                let v = self.ask(net, "GET", &format!("/Shows/{id}/Episodes?Season={s}&UserId={}&Fields=MediaSources", self.user), Body::None).await?;
                let n = |i: &Value, k: &str| i.get(k).and_then(Value::as_i64);
                match v.get("Items").and_then(Value::as_array).into_iter().flatten().find(|i| n(i, "IndexNumber") == Some(e.into()) && n(i, "ParentIndexNumber") == Some(s.into())) {
                    Some(i) => i.clone(),
                    None => return Ok(Vec::new()),
                }
            }
        };
        let id = text(&item, "Id").unwrap_or_default();
        Ok(item.get("MediaSources").and_then(Value::as_array).into_iter().flatten().filter_map(|m| self.stream(&id, m)).collect())
    }

    fn stream(&self, item: &str, m: &Value) -> Option<Stream> {
        let id = text(m, "Id")?;
        let all: Vec<&Value> = m.get("MediaStreams").and_then(Value::as_array).into_iter().flatten().collect();
        let film = all.iter().find(|s| text(s, "Type").as_deref() == Some("Video"));
        let file = text(m, "Path").map(|p| p.rsplit(['/', '\\']).next().unwrap_or(&p).to_string()).or_else(|| text(m, "Name")).unwrap_or_default();
        let marks: Vec<String> = [film.and_then(|f| text(f, "DisplayTitle")), film.and_then(|f| text(f, "Codec")), film.and_then(|f| text(f, "VideoRange"))].into_iter().flatten().collect();
        let words = format!("{file} {}", marks.join(" "));
        let mut s = describe(&self.name, &words);
        let height = film.and_then(|f| f.get("Height")?.as_u64()).unwrap_or(0);
        let width = film.and_then(|f| f.get("Width")?.as_u64()).unwrap_or(0);
        s.quality = match (width, height) {
            (3000.., _) | (_, 1700..) => 2160,
            (1800.., _) | (_, 900..) => 1080,
            (1200.., _) | (_, 650..) => 720,
            (1.., _) => 480,
            _ => s.quality,
        };
        s.about = file.clone();
        s.file = file;
        s.size = m.get("Size").and_then(Value::as_u64);
        // It stands in the owner's house: nothing is readier.
        s.cached = true;
        s.group = Some(format!("server:{}", self.base));
        s.url = Some(format!("{}/Videos/{item}/stream?static=true&mediaSourceId={}&api_key={}", self.base, encode(&id), self.token));
        s.subtitles = all
            .iter()
            .filter(|x| text(x, "Type").as_deref() == Some("Subtitle") && x.get("IsExternal").and_then(Value::as_bool) == Some(true) && x.get("IsTextSubtitleStream").and_then(Value::as_bool) != Some(false))
            .filter_map(|x| Some((format!("{}/Videos/{item}/{}/Subtitles/{}/0/Stream.srt?api_key={}", self.base, encode(&id), x.get("Index")?.as_i64()?, self.token), text(x, "Language").unwrap_or("und".into()))))
            .collect();
        s.arabic = all.iter().any(|x| text(x, "Type").as_deref() == Some("Subtitle") && matches!(text(x, "Language").as_deref(), Some("ara" | "ar")));
        Some(s)
    }

    /// Tells the machine how far a film of its own was watched. The address says which film it is.
    pub async fn told(&self, net: &Net, url: &str, at: f64, ended: bool) {
        let Some(item) = url.strip_prefix(&format!("{}/Videos/", self.base)).and_then(|r| r.split('/').next()) else { return };
        let b = json!({ "ItemId": item, "MediaSourceId": url.split("mediaSourceId=").nth(1).and_then(|r| r.split('&').next()), "PositionTicks": (at * 10_000_000.0) as i64, "CanSeek": true, "IsPaused": false, "PlayMethod": "DirectStream" });
        let _ = self.ask(net, "POST", if ended { "/Sessions/Playing/Stopped" } else { "/Sessions/Playing/Progress" }, Body::Json(&b)).await;
    }

    pub fn owns(&self, url: &str) -> bool {
        url.starts_with(&format!("{}/Videos/", self.base))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_as_people_write_them() {
        assert_eq!(address(" 192.168.1.5:8096/ ").as_deref(), Some("http://192.168.1.5:8096"));
        assert_eq!(address("https://home.example/jellyfin/web/index.html#/home").as_deref(), Some("https://home.example/jellyfin"));
        assert_eq!((address(""), address("my server")), (None, None));
    }

    #[test]
    fn a_film_at_home() {
        let s = Server { sort: "Jellyfin".into(), name: "البيت".into(), base: "http://h".into(), token: "t0".into(), ..Default::default() };
        let m = json!({"Id":"m1","Path":"/films/Heat.1995.2160p.HDR.mkv","Size":20_000_000_000u64,"MediaStreams":[{"Type":"Video","Width":3840,"Height":1600,"Codec":"hevc","VideoRange":"HDR"},{"Type":"Subtitle","IsExternal":true,"Index":3,"Language":"ara"}]});
        let x = s.stream("i1", &m).unwrap();
        assert_eq!((x.quality, x.arabic, x.cached, x.url.as_deref()), (2160, true, true, Some("http://h/Videos/i1/stream?static=true&mediaSourceId=m1&api_key=t0")));
        assert_eq!(x.subtitles[0].0, "http://h/Videos/i1/m1/Subtitles/3/0/Stream.srt?api_key=t0");
        assert!(x.tags.contains(&"HEVC".to_string()));
        assert!(s.owns(x.url.as_deref().unwrap()));
        assert!(!format!("{s:?}").contains("t0"));
        let t = s.title(&json!({"Id":"i1","Name":"Heat","Type":"Movie","ProductionYear":1995,"ProviderIds":{"Imdb":"tt2"}})).unwrap();
        assert_eq!((t.id.as_str(), t.year.as_deref()), ("tt2", Some("1995")));
        assert!(s.title(&json!({"Id":"i1","Name":"Home video","Type":"Movie"})).is_none());
    }
}
