//! The Nuvio account: signing in, the profiles, their add-ons, the order of the home rows, the kept
//! titles and where watching stopped. It is only written to when the owner has switched that on.

use crate::cache::write_whole;
use crate::library::Kept;
use crate::model::Title;
use crate::net::Net;
use crate::watching::Progress;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

pub const SERVERS: &[&str] = &["https://api.nuvio.tv", "https://api-two.nuvioapp.space"];
const LINK_PAGE: &str = "https://nuvio.tv/link";
const HOME_PLATFORM: &str = "home_catalog_shared";

#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// Wrong e-mail or password, in the server's own words when it gave any.
    Refused(String),
    /// The session is no longer accepted: signing in again is needed.
    SignedOut,
    /// No answer, or an answer that makes no sense.
    Unreachable(String),
}

#[derive(Clone, Serialize, Deserialize)]
struct Session {
    access_token: String,
    refresh_token: String,
    #[serde(default)]
    expires_at: u64,
    #[serde(default)]
    email: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub profile_index: i32,
    pub name: String,
    pub avatar_color_hex: String,
    pub avatar_id: Option<String>,
    pub avatar_url: Option<String>,
    pub uses_primary_addons: bool,
    pub uses_primary_plugins: bool,
    /// Not shown here, but kept as they are when a profile is changed.
    pub profile_background_id: Option<String>,
    pub profile_background_url: Option<String>,
    pub pin_enabled: bool,
}

/// The most profiles an account may have.
pub const PROFILES: i32 = 6;

/// A ready-made picture for a profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Avatar {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub url: String,
}

/// What may be changed of a profile. Its picture is a ready-made one, an address, or none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub name: String,
    pub color: String,
    pub avatar: Option<String>,
    pub url: Option<String>,
    pub primary_addons: bool,
}

/// How the account orders and names the home rows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RowChoice {
    pub addon_id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub catalog_id: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    pub order: i32,
    pub custom_title: String,
}

fn yes() -> bool {
    true
}

pub struct Link {
    pub code: String,
    pub page: String,
    device: String,
    nonce: String,
    every: Duration,
}

pub enum LinkState {
    Waiting,
    Done,
    Over,
}

#[derive(Clone)]
pub struct Account {
    net: Net,
    servers: Vec<String>,
    key: String,
    session: Arc<Mutex<Option<Session>>>,
    file: PathBuf,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Failures that happen before the account service itself is reached.
fn never_arrived(status: u16) -> bool {
    matches!(status, 502..=504 | 520..=526)
}

/// The server answers some calls with one record in a list and others with the record itself.
fn first(v: Value) -> Value {
    match v {
        Value::Array(a) => a.into_iter().next().unwrap_or(Value::Null),
        other => other,
    }
}

/// Skips a record it cannot read instead of losing the whole list.
fn list<T: DeserializeOwned>(v: Value) -> Vec<T> {
    match v {
        Value::Array(a) => a.into_iter().filter_map(|x| serde_json::from_value(x).ok()).collect(),
        _ => Vec::new(),
    }
}

impl Account {
    /// `key` is the service's public client key; without one the account cannot be used.
    pub fn new(net: Net, servers: Vec<String>, key: String, dir: &std::path::Path) -> Account {
        let file = dir.join("session.json");
        let session = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok());
        Account { net, servers, key, session: Arc::new(Mutex::new(session)), file }
    }

    pub fn available(&self) -> bool {
        !self.key.is_empty()
    }

    pub fn email_now(&self) -> Option<String> {
        self.session.try_lock().ok()?.as_ref()?.email.clone()
    }

    pub fn signed_in_now(&self) -> bool {
        self.session.try_lock().is_ok_and(|s| s.is_some())
    }

    fn keep(&self, slot: &mut Option<Session>, new: Option<Session>) {
        match &new {
            Some(s) => {
                if let Ok(b) = serde_json::to_vec(s) {
                    let _ = write_whole(&self.file, &b);
                }
            }
            None => {
                let _ = std::fs::remove_file(&self.file);
            }
        }
        *slot = new;
    }

    /// One call. The second server is tried only when the first was never reached, so nothing is
    /// ever done twice.
    async fn call(&self, path: &str, token: Option<&str>, body: Option<&Value>) -> Result<(u16, Value), Trouble> {
        if !self.available() {
            return Err(Trouble::Unreachable("خدمة الحساب غير مهيأة في هذه النسخة".into()));
        }
        let mut why = String::new();
        for server in &self.servers {
            let mut headers = vec![("apikey", self.key.clone())];
            if let Some(t) = token {
                headers.push(("authorization", format!("Bearer {t}")));
            }
            match self.net.exchange(&format!("{server}{path}"), &headers, body).await {
                Ok((status, _)) if never_arrived(status) => why = format!("HTTP {status}"),
                Ok((status, bytes)) => return Ok((status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))),
                Err((e, true)) => why = e,
                Err((e, false)) => return Err(Trouble::Unreachable(e)),
            }
        }
        Err(Trouble::Unreachable(why))
    }

    fn take_session(v: &Value, email: Option<String>) -> Option<Session> {
        let life = v.get("expires_in").and_then(Value::as_u64).unwrap_or(3600);
        Some(Session {
            access_token: v.get("access_token")?.as_str()?.into(),
            refresh_token: v.get("refresh_token")?.as_str()?.into(),
            expires_at: now() + life,
            email: v.pointer("/user/email").and_then(Value::as_str).map(str::to_string).or(email),
        })
    }

    pub async fn sign_in(&self, email: &str, password: &str) -> Result<(), Trouble> {
        let body = json!({ "email": email.trim(), "password": password });
        let (status, v) = self.call("/auth/v1/token?grant_type=password", None, Some(&body)).await?;
        if status != 200 {
            let says = ["error_code", "msg", "error_description", "error"].iter().find_map(|k| v.get(*k).and_then(Value::as_str));
            return Err(match (status, says) {
                (400 | 401 | 422, Some(s)) => Trouble::Refused(s.into()),
                (400 | 401 | 422, None) => Trouble::Refused(String::new()),
                (s, _) => Trouble::Unreachable(format!("HTTP {s}")),
            });
        }
        let s = Self::take_session(&v, Some(email.trim().into())).ok_or(Trouble::Unreachable("إجابة غير مفهومة".into()))?;
        let mut slot = self.session.lock().await;
        self.keep(&mut slot, Some(s));
        Ok(())
    }

    pub async fn sign_out(&self) {
        let old = {
            let mut slot = self.session.lock().await;
            let old = slot.take();
            self.keep(&mut slot, None);
            old
        };
        if let Some(s) = old {
            // Only this tablet's session ends; other devices stay signed in.
            let _ = self.call("/auth/v1/logout?scope=local", Some(&s.access_token), Some(&json!({}))).await;
        }
    }

    /// A valid token. Callers wait for each other here, so a session is renewed once, not by each.
    async fn token(&self, refused: Option<&str>) -> Result<String, Trouble> {
        let mut slot = self.session.lock().await;
        let Some(s) = slot.clone() else { return Err(Trouble::SignedOut) };
        let still_good = s.expires_at > now() + 60 && refused != Some(s.access_token.as_str());
        if still_good {
            return Ok(s.access_token);
        }
        let body = json!({ "refresh_token": s.refresh_token });
        let (status, v) = self.call("/auth/v1/token?grant_type=refresh_token", None, Some(&body)).await?;
        match status {
            200 => {
                let new = Self::take_session(&v, s.email).ok_or(Trouble::Unreachable("إجابة غير مفهومة".into()))?;
                let token = new.access_token.clone();
                self.keep(&mut slot, Some(new));
                Ok(token)
            }
            400 | 401 | 403 => {
                self.keep(&mut slot, None);
                Err(Trouble::SignedOut)
            }
            s => Err(Trouble::Unreachable(format!("HTTP {s}"))),
        }
    }

    async fn ask(&self, path: &str, body: Option<Value>) -> Result<Value, Trouble> {
        let token = self.token(None).await?;
        let (mut status, mut v) = self.call(path, Some(&token), body.as_ref()).await?;
        if status == 401 {
            let token = self.token(Some(&token)).await?;
            (status, v) = self.call(path, Some(&token), body.as_ref()).await?;
        }
        match status {
            200..=299 => Ok(v),
            401 => Err(Trouble::SignedOut),
            s => Err(Trouble::Unreachable(format!("HTTP {s}"))),
        }
    }

    /// One of the service's own functions, by its name.
    pub async fn rpc(&self, name: &str, with: Value) -> Result<Value, Trouble> {
        Ok(first(self.ask(&format!("/rest/v1/rpc/{name}"), Some(with)).await?))
    }

    /// Where the service speaks without being asked, and the word that opens it.
    pub async fn wire(&self) -> Result<(String, String), Trouble> {
        let token = self.token(None).await?;
        let base = self.servers[0].replacen("http", "ws", 1);
        Ok((format!("{base}/realtime/v1/websocket?apikey={}&vsn=1.0.0", self.key), token))
    }

    /// «الجزر» as the account keeps them.
    pub async fn isles(&self, profile: i32) -> Result<Value, Trouble> {
        Ok(self.rpc("sync_pull_collections", json!({ "p_profile_id": profile })).await?.get("collections_json").cloned().unwrap_or(Value::Null))
    }

    pub async fn profiles(&self) -> Result<Vec<Profile>, Trouble> {
        let mut p: Vec<Profile> = list(self.ask("/rest/v1/rpc/sync_pull_profiles", Some(json!({}))).await?);
        p.sort_by_key(|p| p.profile_index);
        self.fill_avatars(&mut p).await;
        Ok(p)
    }

    /// Ready-made avatars come by number; their pictures are looked up once here.
    async fn fill_avatars(&self, profiles: &mut [Profile]) {
        if !profiles.iter().any(|p| p.avatar_url.is_none() && p.avatar_id.is_some()) {
            return;
        }
        let Ok(all) = self.avatars().await else { return };
        for p in profiles.iter_mut().filter(|p| p.avatar_url.is_none()) {
            p.avatar_url = all.iter().find(|a| Some(&a.id) == p.avatar_id.as_ref()).map(|a| a.url.clone());
        }
    }

    /// The pictures the service offers, in its order.
    pub async fn avatars(&self) -> Result<Vec<Avatar>, Trouble> {
        let all = self.ask("/rest/v1/rpc/get_avatar_catalog", Some(json!({}))).await?;
        let mut out: Vec<(i64, Avatar)> = all
            .as_array()
            .into_iter()
            .flatten()
            .filter(|a| a.get("is_active").and_then(Value::as_bool) != Some(false))
            .filter_map(|a| {
                let word = |k: &str| a.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from);
                let path = word("storage_path")?;
                let url = if path.starts_with("http") { path } else { format!("{}/storage/v1/object/public/avatars/{path}", self.servers[0]) };
                Some((a.get("sort_order").and_then(Value::as_i64).unwrap_or(0), Avatar { id: word("id")?, name: word("display_name").unwrap_or_default(), kind: word("category").unwrap_or_default(), url }))
            })
            .collect();
        out.sort_by_key(|a| a.0);
        Ok(out.into_iter().map(|a| a.1).collect())
    }

    /// Changes one profile, or makes a new one, and answers with its number. The service takes them all
    /// together, so they are read once more just before: what another device changed stays.
    pub async fn dress(&self, profile: Option<i32>, look: &Look) -> Result<i32, Trouble> {
        let told = self.ask("/rest/v1/rpc/sync_pull_profiles", Some(json!({}))).await?;
        let count = told.as_array().map_or(0, Vec::len);
        let mut all: Vec<Profile> = list(told);
        // One that could not be read would be lost by sending the rest without it.
        if all.len() != count {
            return Err(Trouble::Unreachable("ملف غير مفهوم".into()));
        }
        let n = match profile {
            Some(n) => n,
            None => (1..=PROFILES).find(|n| !all.iter().any(|p| p.profile_index == *n)).ok_or(Trouble::Refused("full".into()))?,
        };
        if !all.iter().any(|p| p.profile_index == n) {
            all.push(Profile { profile_index: n, ..Default::default() });
        }
        let p = all.iter_mut().find(|p| p.profile_index == n).expect("it was just put there");
        (p.name, p.avatar_color_hex, p.avatar_id, p.avatar_url, p.uses_primary_addons) = (look.name.clone(), look.color.clone(), look.avatar.clone(), look.url.clone(), look.primary_addons && n != 1);
        let told: Vec<Value> = all
            .iter()
            .map(|p| {
                json!({ "profile_index": p.profile_index, "name": p.name, "avatar_color_hex": p.avatar_color_hex, "uses_primary_addons": p.uses_primary_addons, "uses_primary_plugins": p.uses_primary_plugins,
                    "avatar_id": p.avatar_id, "avatar_url": p.avatar_url, "profile_background_id": p.profile_background_id, "profile_background_url": p.profile_background_url })
            })
            .collect();
        self.ask("/rest/v1/rpc/sync_push_profiles", Some(json!({ "p_client_max_profiles": PROFILES, "p_profiles": told }))).await?;
        Ok(n)
    }

    /// Everything of a profile leaves the account: what it watched, its library and its add-ons.
    pub async fn drop_profile(&self, profile: i32) -> Result<(), Trouble> {
        self.ask("/rest/v1/rpc/sync_delete_profile_data", Some(json!({ "p_profile_id": profile }))).await.map(|_| ())
    }

    /// A new code for a profile, or none. The old one is asked for when there is one.
    pub async fn set_pin(&self, profile: i32, new: Option<&str>, old: Option<&str>) -> Result<(), Trouble> {
        let mut with = json!({ "p_profile_id": profile });
        if let Some(old) = old {
            with["p_current_pin"] = old.into();
        }
        let name = match new {
            Some(pin) => {
                with["p_pin"] = pin.into();
                "set_profile_pin"
            }
            None => "clear_profile_pin",
        };
        self.ask(&format!("/rest/v1/rpc/{name}"), Some(with)).await.map(|_| ())
    }

    pub async fn check_pin(&self, profile: i32, pin: &str) -> Result<(bool, i64), Trouble> {
        let v = first(self.ask("/rest/v1/rpc/verify_profile_pin", Some(json!({ "p_profile_id": profile, "p_pin": pin }))).await?);
        Ok((
            v.get("unlocked").and_then(Value::as_bool).unwrap_or(false),
            v.get("retry_after_seconds").and_then(Value::as_i64).unwrap_or(0),
        ))
    }

    /// The enabled add-ons of a profile, in the account's order.
    pub async fn addons(&self, p: &Profile) -> Result<Vec<String>, Trouble> {
        #[derive(Deserialize)]
        struct Line {
            url: String,
            #[serde(default = "yes")]
            enabled: bool,
        }
        let owner = if p.uses_primary_addons { 1 } else { p.profile_index };
        let path = format!("/rest/v1/addons?select=url,enabled,sort_order&profile_id=eq.{owner}&order=sort_order.asc");
        let mut out: Vec<String> = Vec::new();
        for line in list::<Line>(self.ask(&path, None).await?).into_iter().filter(|l| l.enabled) {
            let url = manifest_url(&line.url);
            if !out.contains(&url) {
                out.push(url);
            }
        }
        Ok(out)
    }

    pub async fn row_choices(&self, profile: i32) -> Result<Vec<RowChoice>, Trouble> {
        let ask = json!({ "p_profile_id": profile, "p_platform": HOME_PLATFORM });
        let v = first(self.ask("/rest/v1/rpc/sync_pull_home_catalog_settings", Some(ask)).await?);
        Ok(v.pointer("/settings_json/items").cloned().map(list).unwrap_or_default())
    }

    pub async fn progress(&self, profile: i32) -> Result<Vec<Progress>, Trouble> {
        let ask = json!({ "p_profile_id": profile, "p_limit": 300 });
        Ok(list(self.ask("/rest/v1/rpc/sync_pull_watch_progress", Some(ask)).await?))
    }

    /// Everything that was marked as watched, on any device.
    pub async fn watched(&self, profile: i32) -> Result<Vec<crate::harvest::Watched>, Trouble> {
        let mut out = Vec::new();
        const PAGE: usize = 900;
        for page in 1..=20 {
            let ask = json!({ "p_profile_id": profile, "p_page": page, "p_page_size": PAGE });
            let all = self.ask("/rest/v1/rpc/sync_pull_watched_items", Some(ask)).await?;
            let count = all.as_array().map_or(0, Vec::len);
            out.extend(list::<crate::harvest::Watched>(all));
            if count < PAGE {
                break;
            }
        }
        Ok(out)
    }

    /// Tells the account where watching stopped, so another device can go on from there.
    pub async fn save_progress(&self, profile: i32, p: &Progress) -> Result<(), Trouble> {
        let mut entry = serde_json::to_value(p).unwrap_or_default();
        entry["progress_key"] = Value::String(match (p.season, p.episode) {
            (Some(s), Some(e)) => format!("{}_s{s}e{e}", p.content_id),
            _ => p.content_id.clone(),
        });
        self.ask("/rest/v1/rpc/sync_push_watch_progress", Some(json!({ "p_profile_id": profile, "p_entries": [entry] }))).await.map(|_| ())
    }

    pub async fn library(&self, profile: i32) -> Result<Vec<Kept>, Trouble> {
        let mut out: Vec<Kept> = Vec::new();
        const PAGE: usize = 500;
        for page in 0..10 {
            let ask = json!({ "p_profile_id": profile, "p_limit": PAGE, "p_offset": page * PAGE });
            let all = self.ask("/rest/v1/rpc/sync_pull_library", Some(ask)).await?;
            let count = all.as_array().map_or(0, Vec::len);
            out.extend(all.as_array().into_iter().flatten().filter_map(Kept::from_account));
            if count < PAGE {
                break;
            }
        }
        Ok(out)
    }

    pub async fn library_add(&self, profile: i32, k: &Kept) -> Result<(), Trouble> {
        self.ask("/rest/v1/rpc/sync_push_library_items", Some(json!({ "p_profile_id": profile, "p_items": [k.to_account()] }))).await.map(|_| ())
    }

    pub async fn library_remove(&self, profile: i32, t: &Title) -> Result<(), Trouble> {
        let key = json!({ "content_id": t.id, "content_type": t.kind });
        self.ask("/rest/v1/rpc/sync_delete_library_items", Some(json!({ "p_profile_id": profile, "p_keys": [key] }))).await.map(|_| ())
    }

    /// Starts signing in from a phone: the code is shown here and approved there.
    pub async fn start_link(&self) -> Result<Link, Trouble> {
        let nonce = random_id();
        let ask = json!({ "p_device_nonce": nonce, "p_redirect_base_url": LINK_PAGE, "p_device_name": "Mawj", "p_device_type": "mobile" });
        let (status, v) = self.call("/rest/v1/rpc/start_device_login_session", None, Some(&ask)).await?;
        let v = first(v);
        let field = |k: &str| v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
        match (field("device_code"), field("user_code"), field("verification_uri_complete")) {
            (Some(device), Some(code), Some(page)) => {
                let code: String = code.to_uppercase().chars().filter(char::is_ascii_alphanumeric).take(6).collect();
                Ok(Link {
                    code: if code.len() > 3 { format!("{}-{}", &code[..3], &code[3..]) } else { code },
                    page,
                    device,
                    nonce,
                    every: Duration::from_secs(v.get("poll_interval_seconds").and_then(Value::as_u64).unwrap_or(3).clamp(2, 10)),
                })
            }
            _ => {
                let says = ["message", "msg", "error"].iter().find_map(|k| field(k)).unwrap_or_default();
                Err(Trouble::Unreachable(format!("HTTP {status} {says}").trim().to_string()))
            }
        }
    }

    /// Waits one step, then asks whether the phone has approved.
    pub async fn follow_link(&self, link: &Link) -> Result<LinkState, Trouble> {
        tokio::time::sleep(link.every).await;
        let ask = json!({ "p_code": link.device, "p_device_nonce": link.nonce });
        let (_, v) = self.call("/rest/v1/rpc/poll_tv_login_session", None, Some(&ask)).await?;
        match first(v).get("status").and_then(Value::as_str).unwrap_or("").trim().to_lowercase().as_str() {
            "pending" => Ok(LinkState::Waiting),
            "approved" => {
                let ask = json!({ "code": link.device, "device_nonce": link.nonce });
                let (_, v) = self.call("/functions/v1/tv-logins-exchange", None, Some(&ask)).await?;
                let s = Self::take_session(&v, None).ok_or(Trouble::Unreachable("إجابة غير مفهومة".into()))?;
                let mut slot = self.session.lock().await;
                self.keep(&mut slot, Some(s));
                Ok(LinkState::Done)
            }
            "" => Err(Trouble::Unreachable("إجابة غير مفهومة".into())),
            _ => Ok(LinkState::Over),
        }
    }
}

pub fn manifest_url(url: &str) -> String {
    let url = url.trim();
    let url = url.strip_prefix("stremio://").map(|r| format!("https://{r}")).unwrap_or_else(|| url.to_string());
    let (path, query) = url.split_once('?').map_or((url.as_str(), ""), |(p, q)| (p, q));
    let path = path.trim_end_matches('/');
    let path = if path.ends_with("/manifest.json") { path.to_string() } else { format!("{path}/manifest.json") };
    if query.is_empty() { path } else { format!("{path}?{query}") }
}

/// A random UUID from the system's own source of randomness.
fn random_id() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("the system gives random bytes");
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn addresses() {
        assert_eq!(manifest_url("https://a.b/c/"), "https://a.b/c/manifest.json");
        assert_eq!(manifest_url("stremio://a.b/manifest.json?k=1"), "https://a.b/manifest.json?k=1");
        let id = random_id();
        assert!(id.len() == 36 && id != random_id());
    }

    /// Answers one request per connection with what `reply` decides from the request's text.
    async fn server(reply: impl Fn(&str) -> (u16, String) + Send + Sync + 'static) -> String {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = l.local_addr().unwrap();
        let reply = Arc::new(reply);
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                let reply = reply.clone();
                tokio::spawn(async move {
                    let mut got = Vec::new();
                    let mut buf = [0u8; 4096];
                    loop {
                        let n = s.read(&mut buf).await.unwrap_or(0);
                        got.extend_from_slice(&buf[..n]);
                        let t = String::from_utf8_lossy(&got).to_lowercase();
                        let len = t.split("content-length: ").nth(1).and_then(|x| x.split("\r\n").next()?.parse().ok()).unwrap_or(0usize);
                        if n == 0 || t.split_once("\r\n\r\n").is_some_and(|(_, b)| b.len() >= len) {
                            break;
                        }
                    }
                    let (code, body) = reply(&String::from_utf8_lossy(&got));
                    let a = format!("HTTP/1.1 {code} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                    let _ = s.write_all(a.as_bytes()).await;
                });
            }
        });
        format!("http://{at}")
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mawj-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[tokio::test]
    async fn a_changed_profile_leaves_the_others_as_they_were() {
        static SENT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
        let up = server(|r| {
            if r.contains("grant_type=password") {
                return (200, r#"{"access_token":"t","refresh_token":"r","expires_in":3600}"#.into());
            }
            if r.contains("sync_push_profiles") {
                *SENT.lock().unwrap() = r.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
            }
            (200, r##"[{"profile_index":1,"name":"أ","avatar_id":"a7","uses_primary_plugins":true,"profile_background_id":"b1"},{"profile_index":3,"name":"ج"}]"##.into())
        })
        .await;
        let a = Account::new(Net::new().unwrap(), vec![up], "pub".into(), &folder("dress"));
        a.sign_in("x@y.z", "p").await.unwrap();
        let look = Look { name: "ب".into(), color: "#D6B36A".into(), url: Some("https://x/f.jpg".into()), primary_addons: true, ..Default::default() };
        assert_eq!(a.dress(None, &look).await, Ok(2));
        let v: Value = serde_json::from_str(&SENT.lock().unwrap()).unwrap();
        let p = v["p_profiles"].as_array().unwrap();
        assert_eq!(p.len(), 3);
        assert_eq!((&p[0]["avatar_id"], &p[0]["uses_primary_plugins"], &p[0]["profile_background_id"], &p[0]["avatar_url"]), (&json!("a7"), &json!(true), &json!("b1"), &Value::Null));
        assert_eq!((&p[2]["name"], &p[2]["profile_index"], &p[2]["uses_primary_addons"]), (&json!("ب"), &json!(2), &json!(true)));
    }

    #[tokio::test]
    async fn signs_in_renews_once_and_uses_the_second_server() {
        static RENEWALS: AtomicU32 = AtomicU32::new(0);
        let down = server(|_| (503, String::new())).await;
        let up = server(|r| {
            let low = r.to_lowercase();
            assert!(low.contains("apikey: pub"));
            assert!(!low.contains("bearer pub"), "the client key is never sent as a person's token");
            if r.contains("grant_type=password") {
                if r.contains("wrong") {
                    return (400, r#"{"error_code":"invalid_credentials"}"#.into());
                }
                return (200, r#"{"access_token":"old","refresh_token":"r1","expires_in":3600,"user":{"email":"a@b.c"}}"#.into());
            }
            if r.contains("grant_type=refresh_token") {
                assert!(r.contains("r1"));
                RENEWALS.fetch_add(1, Ordering::SeqCst);
                return (200, r#"{"access_token":"new","refresh_token":"r2","expires_in":3600}"#.into());
            }
            if low.contains("bearer old") {
                return (401, "{}".into());
            }
            if r.contains("sync_pull_profiles") {
                return (200, r##"[{"profile_index":2,"name":"ب","pin_enabled":true},{"profile_index":1,"name":"أ","avatar_url":null,"new_field":1},"junk"]"##.into());
            }
            if r.contains("/addons?") {
                return (200, r#"[{"url":"https://x/a","enabled":true},{"url":"https://x/b","enabled":false},{"url":"https://x/a/manifest.json"}]"#.into());
            }
            (404, "{}".into())
        })
        .await;
        let dir = folder("account");
        let a = Account::new(Net::new().unwrap(), vec![down, up], "pub".into(), &dir);
        assert_eq!(a.sign_in("a@b.c", "wrong").await, Err(Trouble::Refused("invalid_credentials".into())));
        assert!(!a.signed_in_now());
        a.sign_in(" a@b.c ", "right").await.unwrap();
        assert_eq!(a.email_now().as_deref(), Some("a@b.c"));
        let (p, q) = tokio::join!(a.profiles(), a.profiles());
        let p = p.unwrap();
        assert_eq!(p, q.unwrap());
        assert_eq!(p.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["أ", "ب"]);
        assert!(p[1].pin_enabled);
        assert_eq!(RENEWALS.load(Ordering::SeqCst), 1);
        assert_eq!(a.addons(&p[0]).await.unwrap(), ["https://x/a/manifest.json"]);
        // The session is still there after the app is closed and opened again.
        let again = Account::new(Net::new().unwrap(), vec![], "pub".into(), &dir);
        assert!(again.signed_in_now());
        assert_eq!(again.email_now().as_deref(), Some("a@b.c"));
        a.sign_out().await;
        assert!(!dir.join("session.json").exists());
    }

    #[tokio::test]
    async fn a_dead_session_signs_out_but_a_dead_network_does_not() {
        let dir = folder("dead");
        write_whole(&dir.join("session.json"), br#"{"access_token":"x","refresh_token":"y","expires_at":1}"#).unwrap();
        let offline = Account::new(Net::new().unwrap(), vec!["http://127.0.0.1:9".into()], "k".into(), &dir);
        assert!(matches!(offline.profiles().await, Err(Trouble::Unreachable(_))));
        assert!(offline.signed_in_now());
        let gone = server(|_| (400, "{}".into())).await;
        let a = Account::new(Net::new().unwrap(), vec![gone], "k".into(), &dir);
        assert_eq!(a.profiles().await, Err(Trouble::SignedOut));
        assert!(!a.signed_in_now());
    }
}
