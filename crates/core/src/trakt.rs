//! Trakt, Simkl and AniList: signing in by a code, telling them what is watched, and what they already know.

use crate::anime;
use crate::model::{text, Title};
use crate::net::{Body, Net};
use crate::watching::Progress;
use crate::when;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Service {
    Trakt,
    Simkl,
    AniList,
}

pub const SERVICES: [Service; 3] = [Service::Trakt, Service::Simkl, Service::AniList];

impl Service {
    pub fn name(self) -> &'static str {
        ["Trakt", "Simkl", "AniList"][self as usize]
    }
}

/// What lets the app speak for its owner.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pass {
    pub access: String,
    pub refresh: String,
    /// When it ends, in seconds; 0 when that is not known.
    pub until: i64,
    pub who: String,
    /// The owner's number, where one is needed.
    pub number: u64,
}

impl std::fmt::Debug for Pass {
    /// Never the pass itself.
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Pass({}, {} letters)", self.who, self.access.len())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// No longer accepted: signing in again is needed.
    Out,
    /// The service has a rule against it, in words for the owner.
    Rule(String),
    Other(String),
}

impl Trouble {
    pub fn says(&self) -> String {
        match self {
            Trouble::Out => "انتهى الربط، ويلزم الربط من جديد".into(),
            Trouble::Rule(s) => s.clone(),
            Trouble::Other(e) => format!("تعذّر الوصول إلى الخدمة ({e})"),
        }
    }
}

/// A code to be written on the service's own page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Code {
    pub shown: String,
    pub page: String,
    device: String,
    pub every: u64,
    pub until: i64,
}

#[derive(Clone, Debug)]
pub enum Heard {
    Waiting,
    Slower,
    Over,
    In(Pass),
}

/// The app's own numbers at these services, given to the build.
#[derive(Clone, Default)]
pub struct Apps {
    pub trakt: Option<String>,
    pub trakt_secret: Option<String>,
    pub simkl: Option<String>,
    pub anilist: Option<String>,
    /// For the trials: one address in place of all of them.
    pub base: Option<String>,
}

pub fn api() -> String {
    std::env::var("MAWJ_TRAKT").unwrap_or("https://api.trakt.tv".into())
}

const VERSION: &str = "0.20";

/// A film, or an episode of a series, as these services want to hear of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub title: Title,
    pub place: Option<(i32, i32)>,
}

impl Item {
    fn ids(&self) -> Option<Value> {
        let id = &self.title.id;
        if id.starts_with("tt") {
            Some(json!({ "imdb": id }))
        } else {
            crate::films::own_number(id).map(|n| json!({ "tmdb": n }))
        }
    }

    fn body(&self) -> Option<Value> {
        let mut o = json!({ "title": self.title.name, "ids": self.ids()? });
        if let Some(y) = self.title.year.as_deref().and_then(|y| y.get(..4)?.parse::<i64>().ok()) {
            o["year"] = json!(y);
        }
        Some(match self.place {
            Some((s, e)) => json!({ "show": o, "episode": { "season": s, "number": e } }),
            None => json!({ "movie": o }),
        })
    }

    /// The same, for lists of what was seen, rated or wanted.
    fn listed(&self, more: Value) -> Option<Value> {
        let mut o = json!({ "title": self.title.name, "ids": self.ids()? });
        let add = |o: &mut Value| {
            for (k, v) in more.as_object().into_iter().flatten() {
                o[k] = v.clone();
            }
        };
        if self.title.kind == "movie" {
            add(&mut o);
            return Some(json!({ "movies": [o] }));
        }
        match self.place {
            Some((s, e)) => {
                let mut ep = json!({ "number": e });
                add(&mut ep);
                o["seasons"] = json!([{ "number": s, "episodes": [ep] }]);
            }
            None => add(&mut o),
        }
        Some(json!({ "shows": [o] }))
    }
}

/// A work as Trakt tells of it.
pub fn title(v: &Value, series: bool) -> Option<Title> {
    let ids = v.get("ids")?;
    let id = text(ids, "imdb").filter(|i| i.starts_with("tt")).or_else(|| ids.get("tmdb").and_then(|t| t.as_u64().map(|n| n.to_string()).or_else(|| t.as_str().map(String::from))).map(|n| format!("tmdb:{n}")))?;
    // Trakt says where the picture is without saying how to get there.
    let picture = |k: &str| v.pointer(&format!("/images/{k}/0")).and_then(Value::as_str).map(|p| if p.starts_with("http") { p.to_string() } else { format!("https://{p}") });
    Some(Title {
        id,
        kind: if series { "series" } else { "movie" }.into(),
        name: text(v, "title")?,
        year: text(v, "year"),
        poster: picture("poster"),
        background: picture("fanart"),
        logo: None,
        description: text(v, "overview"),
        runtime: text(v, "runtime").map(|m| format!("{m} min")),
        rating: v.get("rating").and_then(Value::as_f64).filter(|r| *r > 0.0).map(|r| format!("{r:.1}")),
        genres: v.get("genres").and_then(Value::as_array).into_iter().flatten().filter_map(|g| Some(capital(g.as_str()?))).collect(),
    })
}

fn capital(g: &str) -> String {
    let mut c = g.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default().replace("Science-fiction", "Sci-Fi")
}

impl Apps {
    pub fn number(&self, s: Service) -> Option<&str> {
        match s {
            Service::Trakt => self.trakt.as_deref(),
            Service::Simkl => self.simkl.as_deref(),
            Service::AniList => self.anilist.as_deref(),
        }
    }

    fn at(&self, own: &str) -> String {
        self.base.clone().unwrap_or(own.into())
    }

    fn door(&self) -> String {
        self.at("https://auth.trakt.tv")
    }

    fn simkl_at(&self) -> String {
        self.at("https://api.simkl.com")
    }

    /// Where the owner gives AniList's leave; the word it shows is pasted in the app.
    pub fn anilist_page(&self) -> Option<String> {
        Some(format!("https://anilist.co/api/v2/oauth/authorize?client_id={}&response_type=token", self.anilist.as_deref()?))
    }

    pub async fn code(&self, net: &Net, s: Service) -> Result<Code, Trouble> {
        let id = self.number(s).ok_or(Trouble::Rule("مفتاح الخدمة غير موجود في هذه النسخة".into()))?;
        let got = match s {
            Service::Trakt => net.talk("POST", &format!("{}/oauth/device/code", self.door()), &[], Body::Json(&json!({ "client_id": id }))).await,
            _ => net.talk("POST", &format!("{}/oauth2/device", self.simkl_at()), &[], Body::Form(&[("client_id", id), ("scope", "media:read media:write")])).await,
        };
        let (status, v) = got.map_err(Trouble::Other)?;
        let field = |k: &str| text(&v, k);
        let page = field("verification_uri_complete").or_else(|| field("verification_url")).or_else(|| field("verification_uri"));
        match (field("device_code"), field("user_code"), page) {
            (Some(device), Some(shown), Some(page)) if status < 300 => Ok(Code {
                shown,
                page,
                device,
                every: v.get("interval").and_then(Value::as_u64).unwrap_or(5).clamp(1, 30),
                until: when::now() + v.get("expires_in").and_then(Value::as_i64).unwrap_or(600),
            }),
            _ => Err(refused(s, status, &v)),
        }
    }

    pub async fn heard(&self, net: &Net, s: Service, c: &Code) -> Result<Heard, Trouble> {
        if when::now() >= c.until {
            return Ok(Heard::Over);
        }
        let id = self.number(s).unwrap_or_default();
        let (status, v) = match s {
            Service::Trakt => {
                let mut b = json!({ "code": c.device, "client_id": id });
                // Only the apps made before October 2026 have one.
                if let Some(x) = &self.trakt_secret {
                    b["client_secret"] = json!(x);
                }
                net.talk("POST", &format!("{}/oauth/device/token", self.door()), &[], Body::Json(&b)).await
            }
            _ => net.talk("POST", &format!("{}/oauth2/token", self.simkl_at()), &[], Body::Form(&[("grant_type", "urn:ietf:params:oauth:grant-type:device_code"), ("client_id", id), ("device_code", &c.device)])).await,
        }
        .map_err(Trouble::Other)?;
        if status == 200 {
            return pass(&v).map(Heard::In).ok_or(Trouble::Other("إجابة غير مفهومة".into()));
        }
        Ok(match (status, text(&v, "error").as_deref()) {
            (_, Some("slow_down")) | (429, _) => Heard::Slower,
            (_, Some("authorization_pending")) => Heard::Waiting,
            (_, Some("expired_token" | "access_denied")) | (404 | 409 | 410 | 418, _) => Heard::Over,
            // Trakt says nothing more than «not yet» by this number.
            (400, _) if s == Service::Trakt => Heard::Waiting,
            _ => return Err(refused(s, status, &v)),
        })
    }

    /// A pass that still holds; a new one when it is about to end.
    pub async fn fresh(&self, net: &Net, s: Service, p: &Pass) -> Result<Pass, Trouble> {
        if p.until == 0 || p.until > when::now() + 6 * 3600 || p.refresh.is_empty() {
            return if p.until != 0 && p.until <= when::now() { Err(Trouble::Out) } else { Ok(p.clone()) };
        }
        let id = self.number(s).unwrap_or_default();
        let got = match s {
            Service::Trakt => {
                let mut b = json!({ "refresh_token": p.refresh, "client_id": id, "redirect_uri": "http://localhost", "grant_type": "refresh_token" });
                if let Some(x) = &self.trakt_secret {
                    b["client_secret"] = json!(x);
                }
                net.talk("POST", &format!("{}/oauth/token", self.door()), &[], Body::Json(&b)).await
            }
            _ => net.talk("POST", &format!("{}/oauth2/token", self.simkl_at()), &[], Body::Form(&[("grant_type", "refresh_token"), ("client_id", id), ("refresh_token", &p.refresh)])).await,
        };
        match got {
            Ok((200, v)) => pass(&v).map(|n| Pass { who: p.who.clone(), number: p.number, refresh: if n.refresh.is_empty() { p.refresh.clone() } else { n.refresh.clone() }, ..n }).ok_or(Trouble::Other("إجابة غير مفهومة".into())),
            Ok((400 | 401 | 403, _)) => Err(Trouble::Out),
            // Without a network the old one may still hold for a while.
            _ if p.until > when::now() => Ok(p.clone()),
            Ok((n, _)) => Err(Trouble::Other(format!("HTTP {n}"))),
            Err(e) => Err(Trouble::Other(e)),
        }
    }

    async fn call(&self, net: &Net, s: Service, p: &Pass, how: &str, path: &str, body: Option<&Value>) -> Result<(u16, Value), Trouble> {
        let id = self.number(s).unwrap_or_default();
        let bearer = format!("Bearer {}", p.access);
        let body = body.map_or(Body::None, Body::Json);
        let (status, v) = match s {
            Service::Trakt => net.talk(how, &format!("{}{path}", self.at("https://api.trakt.tv")), &[("authorization", &bearer), ("trakt-api-key", id), ("trakt-api-version", "2")], body).await,
            _ => {
                let join = if path.contains('?') { '&' } else { '?' };
                net.talk(how, &format!("{}{path}{join}client_id={id}&app-name=mawj&app-version={VERSION}", self.simkl_at()), &[("authorization", &bearer)], body).await
            }
        }
        .map_err(Trouble::Other)?;
        match status {
            200..=299 | 404 | 409 => Ok((status, v)),
            401 => Err(Trouble::Out),
            _ => Err(refused(s, status, &v)),
        }
    }

    pub async fn who(&self, net: &Net, s: Service, p: &Pass) -> Result<(String, u64), Trouble> {
        match s {
            Service::Trakt => {
                let (_, v) = self.call(net, s, p, "GET", "/users/settings", None).await?;
                Ok((v.pointer("/user/username").and_then(Value::as_str).unwrap_or_default().into(), 0))
            }
            Service::Simkl => {
                let (_, v) = self.call(net, s, p, "POST", "/users/settings", None).await?;
                Ok((v.pointer("/user/name").and_then(Value::as_str).unwrap_or_default().into(), 0))
            }
            Service::AniList => {
                let v = anime::ask(net, Some(&p.access), "query { Viewer { id name } }", json!({})).await.map_err(|e| if e.contains("nvalid") || e.contains("401") { Trouble::Out } else { Trouble::Other(e) })?;
                let me = v.get("Viewer").ok_or(Trouble::Out)?;
                Ok((text(me, "name").unwrap_or_default(), me.get("id").and_then(Value::as_u64).unwrap_or(0)))
            }
        }
    }

    /// «start», «pause» or «stop», with how much was seen from 0 to 100. A stop near the end counts as watched.
    pub async fn watching(&self, net: &Net, s: Service, p: &Pass, how: &str, i: &Item, part: f64) -> Result<(), Trouble> {
        let Some(mut b) = i.body() else { return Ok(()) };
        b["progress"] = json!((part.clamp(0.0, 100.0) * 100.0).round() / 100.0);
        self.call(net, s, p, "POST", &format!("/scrobble/{how}"), Some(&b)).await.map(|_| ())
    }

    /// From 1 to 10; 0 takes it back.
    pub async fn rate(&self, net: &Net, s: Service, p: &Pass, i: &Item, score: u8) -> Result<(), Trouble> {
        let Some(b) = i.listed(if score > 0 { json!({ "rating": score }) } else { json!({}) }) else { return Ok(()) };
        self.call(net, s, p, "POST", if score > 0 { "/sync/ratings" } else { "/sync/ratings/remove" }, Some(&b)).await.map(|_| ())
    }

    pub async fn want(&self, net: &Net, s: Service, p: &Pass, i: &Item, on: bool) -> Result<(), Trouble> {
        let path = match (s, on) {
            (Service::Trakt, true) => "/sync/watchlist",
            (Service::Trakt, false) => "/sync/watchlist/remove",
            (_, true) => "/sync/add-to-list",
            // There a work leaves the list with all its history, which is too much for one press.
            (_, false) => return Ok(()),
        };
        let Some(b) = i.listed(if s == Service::Simkl { json!({ "to": "plantowatch" }) } else { json!({}) }) else { return Ok(()) };
        self.call(net, s, p, "POST", path, Some(&b)).await.map(|_| ())
    }

    /// Everything the service knows was watched, and where watching stopped.
    pub async fn history(&self, net: &Net, s: Service, p: &Pass) -> Result<Vec<Progress>, Trouble> {
        let mut out = Vec::new();
        if s == Service::Trakt {
            for (path, series) in [("/sync/watched/movies", false), ("/sync/watched/shows", true)] {
                let (_, v) = self.call(net, s, p, "GET", path, None).await?;
                out.extend(v.as_array().into_iter().flatten().flat_map(|x| seen(x, series)));
            }
            for (path, series) in [("/sync/playback/movies?extended=full", false), ("/sync/playback/episodes?extended=full", true)] {
                let (_, v) = self.call(net, s, p, "GET", path, None).await?;
                out.extend(v.as_array().into_iter().flatten().filter_map(|x| half(x, series)));
            }
        } else {
            let (_, v) = self.call(net, s, p, "GET", "/sync/all-items/?extended=full&episode_watched_at=yes", None).await?;
            for (key, series) in [("movies", false), ("shows", true), ("anime", true)] {
                for x in v.get(key).and_then(Value::as_array).into_iter().flatten() {
                    if !series && text(x, "status").as_deref() != Some("completed") {
                        continue;
                    }
                    out.extend(seen(x, series));
                }
            }
            if let Ok((_, v)) = self.call(net, s, p, "GET", "/sync/playback", None).await {
                out.extend(v.as_array().into_iter().flatten().filter_map(|x| half(x, x.get("episode").is_some())));
            }
        }
        Ok(out)
    }

    /// What the owner means to watch.
    pub async fn wanted(&self, net: &Net, s: Service, p: &Pass) -> Result<Vec<Title>, Trouble> {
        match s {
            Service::Trakt => {
                let (_, v) = self.call(net, s, p, "GET", "/sync/watchlist?extended=full,images&limit=200", None).await?;
                Ok(v.as_array().into_iter().flatten().filter_map(|x| x.get("movie").map(|m| (m, false)).or_else(|| x.get("show").map(|m| (m, true)))).filter_map(|(m, s)| title(m, s)).collect())
            }
            Service::Simkl => {
                let (_, v) = self.call(net, s, p, "GET", "/sync/all-items/all/plantowatch", None).await?;
                Ok(["movies", "shows", "anime"].iter().flat_map(|k| v.get(*k).and_then(Value::as_array).into_iter().flatten().map(move |x| (x, *k))).filter_map(|(x, k)| {
                    let m = x.get("show").or_else(|| x.get("movie"))?;
                    let mut t = title(m, k != "movies")?;
                    t.poster = text(m, "poster").map(|p| format!("https://simkl.in/posters/{p}_m.jpg"));
                    Some(t)
                }).collect())
            }
            Service::AniList => Ok(self.anime_list(net, p).await?.into_iter().filter(|a| a.0 == "PLANNING").map(|a| a.1).collect()),
        }
    }

    /// The owner's anime: how each stands, the work, and the episodes seen.
    pub async fn anime_list(&self, net: &Net, p: &Pass) -> Result<Vec<(String, Title, i64)>, Trouble> {
        let q = "query ($u: Int) { MediaListCollection(userId: $u, type: ANIME) { lists { isCustomList entries { status progress updatedAt media { id format episodes averageScore genres title { romaji english } startDate { year } coverImage { extraLarge large } bannerImage } } } } }";
        let v = anime::ask(net, Some(&p.access), q, json!({ "u": p.number })).await.map_err(|e| if e.contains("nvalid token") { Trouble::Out } else { Trouble::Other(e) })?;
        let mut all: Vec<(i64, String, Title, i64)> = v
            .pointer("/MediaListCollection/lists")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|l| l.get("isCustomList").and_then(Value::as_bool) != Some(true))
            .flat_map(|l| l.get("entries").and_then(Value::as_array).into_iter().flatten())
            .filter_map(|e| Some((e.get("updatedAt")?.as_i64()?, text(e, "status")?, anime::read(e.get("media")?)?.title(), e.get("progress")?.as_i64()?)))
            .collect();
        all.sort_by_key(|a| std::cmp::Reverse(a.0));
        Ok(all.into_iter().map(|a| (a.1, a.2, a.3)).collect())
    }

    /// Tells AniList that an episode was seen; a lower number than it knows is left alone.
    pub async fn anime_seen(&self, net: &Net, p: &Pass, id: u64, episode: i64) -> Result<(), Trouble> {
        let bad = |e: String| if e.contains("nvalid token") { Trouble::Out } else { Trouble::Other(e) };
        let v = anime::ask(net, Some(&p.access), "query ($id: Int) { Media(id: $id) { episodes mediaListEntry { progress status } } }", json!({ "id": id })).await.map_err(bad)?;
        let known = v.pointer("/Media/mediaListEntry/progress").and_then(Value::as_i64).unwrap_or(0);
        if episode <= known {
            return Ok(());
        }
        let last = v.pointer("/Media/episodes").and_then(Value::as_i64) == Some(episode);
        let q = "mutation ($id: Int, $n: Int, $s: MediaListStatus) { SaveMediaListEntry(mediaId: $id, progress: $n, status: $s) { id } }";
        anime::ask(net, Some(&p.access), q, json!({ "id": id, "n": episode, "s": if last { "COMPLETED" } else { "CURRENT" } })).await.map(|_| ()).map_err(bad)
    }
}

/// The anime behind an episode as the rest of the app counts it: AniList has a number for each season.
pub async fn anime_of(net: &Net, i: &Item) -> Option<(u64, i64)> {
    let (season, episode) = i.place.unwrap_or((1, 1));
    let (source, id) = match i.title.id.split_once(':') {
        Some(("kitsu", n)) => ("kitsu", n.split(':').next()?.to_string()),
        Some(("mal", n)) => ("myanimelist", n.split(':').next()?.to_string()),
        Some(("tmdb", n)) => ("themoviedb", n.to_string()),
        _ if i.title.id.starts_with("tt") => ("imdb", i.title.id.clone()),
        _ => return None,
    };
    let url = if source == "imdb" || source == "themoviedb" { format!("https://arm.haglund.dev/api/v2/{source}?id={id}&include=anilist,thetvdb-season") } else { format!("https://arm.haglund.dev/api/v2/ids?source={source}&id={id}&include=anilist") };
    let (status, v) = net.talk("GET", &url, &[], Body::None).await.ok()?;
    if status != 200 {
        return None;
    }
    pick_season(&v, season).map(|n| (n, i64::from(episode)))
}

fn pick_season(v: &Value, season: i32) -> Option<u64> {
    let Some(all) = v.as_array() else { return v.get("anilist")?.as_u64() };
    let of = |x: &Value| x.get("thetvdb-season").and_then(Value::as_i64);
    let known: Vec<&Value> = all.iter().filter(|x| x.get("anilist").is_some_and(Value::is_u64)).collect();
    // Two parts of one season cannot be told apart here, and a wrong mark is worse than none.
    let mine: Vec<&&Value> = known.iter().filter(|x| of(x) == Some(i64::from(season))).collect();
    match (mine.len(), known.len()) {
        (1, _) => mine[0].get("anilist")?.as_u64(),
        (0, 1) if season <= 1 => known[0].get("anilist")?.as_u64(),
        _ => None,
    }
}

fn pass(v: &Value) -> Option<Pass> {
    Some(Pass { access: text(v, "access_token")?, refresh: text(v, "refresh_token").unwrap_or_default(), until: v.get("expires_in").and_then(Value::as_i64).map_or(0, |s| when::now() + s), ..Default::default() })
}

fn refused(s: Service, status: u16, v: &Value) -> Trouble {
    let said = ["error_description", "message", "error"].iter().find_map(|k| text(v, k)).unwrap_or_default();
    match (s, status) {
        (Service::Trakt, 420) => Trouble::Rule("بلغ حساب Trakt المجاني حدّه في هذه القائمة".into()),
        (Service::Trakt, 423) => Trouble::Rule("حساب Trakt مقفل من الخدمة نفسها".into()),
        (Service::Trakt, 403) => Trouble::Rule("رفض Trakt الطلب. يلزم أن يكون الحساب مضافاً في مستخدمي التطبيق في موقع مطوري Trakt، وألا يكون مربوطاً بتطبيق خارجي آخر إن كان مجانياً".into()),
        (Service::Simkl, _) if said.contains("not enabled for OAuth 2.0") => Trouble::Rule("مفتاح Simkl من النظام القديم، ويلزم مفتاح جديد".into()),
        (_, 429) => Trouble::Other("الخدمة مشغولة، وتُعاد المحاولة لاحقاً".into()),
        _ if said.is_empty() => Trouble::Other(format!("HTTP {status}")),
        _ => Trouble::Other(format!("HTTP {status}: {said}")),
    }
}

/// A film or a series that was seen, with each of its episodes. Its length is not told, so it is counted
/// as one whole of an hour.
fn seen(x: &Value, series: bool) -> Vec<Progress> {
    const WHOLE: i64 = 3_600_000;
    let Some(m) = x.get(if series { "show" } else { "movie" }) else { return Vec::new() };
    let Some(t) = title(m, series) else { return Vec::new() };
    let at = |v: &Value| ["last_watched_at", "watched_at"].iter().find_map(|k| when::moment(&text(v, k)?)).map(|s| s * 1000);
    let whole = |place: Option<(i32, i32)>, at: i64| {
        let video = place.map_or(t.id.clone(), |(s, e)| format!("{}:{s}:{e}", t.id));
        Progress { content_id: t.id.clone(), content_type: t.kind.clone(), video_id: video, season: place.map(|p| p.0), episode: place.map(|p| p.1), position: WHOLE, duration: WHOLE, last_watched: at }
    };
    let last = at(x).unwrap_or(0);
    if !series {
        return vec![whole(None, last)];
    }
    let n = |v: &Value| v.get("number").and_then(Value::as_i64).map(|n| n as i32);
    x.get("seasons")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| Some((n(s)?, s.get("episodes")?.as_array()?)))
        .flat_map(|(s, all)| all.iter().filter_map(move |e| Some((s, n(e)?, e))))
        .map(|(s, e, v)| whole(Some((s, e)), at(v).unwrap_or(last)))
        .collect()
}

fn half(x: &Value, series: bool) -> Option<Progress> {
    let part = x.get("progress")?.as_f64()?;
    let m = x.get(if series { "show" } else { "movie" }).or_else(|| x.get("anime"))?;
    let t = title(m, series)?;
    let e = x.get("episode");
    let n = |k: &[&str]| k.iter().find_map(|k| e?.get(*k)?.as_i64()).map(|n| n as i32);
    let place = if series { Some((n(&["season", "tvdb_season"])?, n(&["number", "episode", "tvdb_number"])?)) } else { None };
    let minutes = e.and_then(|e| e.get("runtime")?.as_i64()).or_else(|| m.get("runtime")?.as_i64()).filter(|m| *m > 0).unwrap_or(60);
    let whole = minutes * 60_000;
    Some(Progress {
        video_id: place.map_or(t.id.clone(), |(s, e)| format!("{}:{s}:{e}", t.id)),
        content_id: t.id,
        content_type: t.kind,
        season: place.map(|p| p.0),
        episode: place.map(|p| p.1),
        position: (whole as f64 * part / 100.0) as i64,
        duration: whole,
        last_watched: text(x, "paused_at").and_then(|p| when::moment(&p)).unwrap_or(0) * 1000,
    })
}

/// How long to wait between two looks at the code.
pub fn pause(every: u64) -> Duration {
    Duration::from_secs(every.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_seen_and_left() {
        let x = json!({"last_watched_at":"2026-01-02T00:00:00Z","show":{"title":"Dark","year":2017,"ids":{"imdb":"tt1","tmdb":9}},"seasons":[{"number":1,"episodes":[{"number":1,"last_watched_at":"2026-01-01T00:00:00Z"},{"number":2}]}]});
        let s = seen(&x, true);
        assert_eq!(s.iter().map(|p| (p.video_id.as_str(), p.done(), p.last_watched)).collect::<Vec<_>>(), [("tt1:1:1", true, 1_767_225_600_000), ("tt1:1:2", true, 1_767_312_000_000)]);
        let h = half(&json!({"progress":25.0,"paused_at":"2026-01-02T00:00:00.000Z","movie":{"title":"Heat","runtime":170,"ids":{"imdb":"tt2"}}}), false).unwrap();
        assert_eq!((h.position, h.duration, h.done()), (2_550_000, 10_200_000, false));
    }

    #[test]
    fn what_is_told() {
        let film = Item { title: Title { id: "tt2".into(), kind: "movie".into(), name: "Heat".into(), year: Some("1995".into()), ..Default::default() }, place: None };
        assert_eq!(film.body(), Some(json!({"movie":{"title":"Heat","year":1995,"ids":{"imdb":"tt2"}}})));
        assert_eq!(film.listed(json!({"rating":8})), Some(json!({"movies":[{"title":"Heat","ids":{"imdb":"tt2"},"rating":8}]})));
        let show = Item { title: Title { id: "tmdb:7".into(), kind: "series".into(), name: "Dark".into(), ..Default::default() }, place: Some((2, 3)) };
        assert_eq!(show.body(), Some(json!({"show":{"title":"Dark","ids":{"tmdb":7}},"episode":{"season":2,"number":3}})));
        assert!(Item { title: Title { id: "kitsu:1".into(), ..Default::default() }, place: None }.body().is_none());
        assert_eq!(format!("{:?}", Pass { access: "secret".into(), who: "sara".into(), ..Default::default() }), "Pass(sara, 6 letters)");
    }

    #[test]
    fn the_right_season_or_none() {
        let v = json!([{"anilist":1,"thetvdb-season":1},{"anilist":2,"thetvdb-season":2},{"anilist":3,"thetvdb-season":3},{"anilist":4,"thetvdb-season":3}]);
        assert_eq!((pick_season(&v, 2), pick_season(&v, 3), pick_season(&v, 9)), (Some(2), None, None));
        assert_eq!(pick_season(&json!([{"anilist":7,"thetvdb-season":null}]), 1), Some(7));
        assert_eq!(pick_season(&json!({"anilist":5}), 1), Some(5));
    }
}
