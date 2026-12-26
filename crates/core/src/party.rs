//! «السفينة»: several people watch one film at the same moment. It speaks as the apps of Nuvio do, so any
//! of them can be aboard.

use crate::account::{Account, Trouble};
use crate::model::{text, Title};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

const LETTERS: &str = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
pub const CODE: usize = 6;

/// A code as someone may write it: small letters, spaces, or the whole address of an invitation.
pub fn code(said: &str) -> Option<String> {
    let s = said.trim().trim_end_matches('/').rsplit('/').next().unwrap_or("").to_uppercase();
    let c: String = s.chars().filter(|c| LETTERS.contains(*c)).collect();
    (c.len() == CODE).then_some(c)
}

pub fn spaced(code: &str) -> String {
    if code.len() == CODE { format!("{} {}", &code[..3], &code[3..]) } else { code.into() }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Media {
    #[serde(rename = "type")]
    pub kind: String,
    pub meta_id: String,
    pub meta_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub season: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode: Option<i32>,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub poster: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
}

impl Media {
    pub fn of(t: &Title, place: Option<(i32, i32)>, id: &str, name: &str) -> Media {
        let some = |s: &str| (!s.is_empty()).then(|| s.to_string());
        Media {
            kind: t.kind.clone(),
            meta_id: t.id.clone(),
            meta_type: t.kind.clone(),
            video_id: some(id),
            season: place.map(|p| p.0),
            episode: place.map(|p| p.1),
            title: t.name.clone(),
            episode_title: some(name),
            poster: t.poster.clone(),
            background: t.background.clone(),
        }
    }

    pub fn work(&self) -> Title {
        Title { id: self.meta_id.clone(), kind: self.meta_type.clone(), name: self.title.clone(), poster: self.poster.clone(), background: self.background.clone(), ..Default::default() }
    }

    pub fn key(&self) -> String {
        let n = |n: Option<i32>| n.map(|n| n.to_string()).unwrap_or_default();
        format!("{}|{}|{}|{}", self.meta_type.to_lowercase(), self.meta_id, n(self.season), n(self.episode))
    }
}

/// Where the film stands for everyone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Playback {
    pub seq: i64,
    pub member_id: Option<String>,
    pub paused: bool,
    pub position_ms: i64,
    pub rate: f64,
    pub at: i64,
    pub media_key: Option<String>,
    pub waiting: bool,
}

impl Playback {
    pub fn now(&self, clock: i64) -> i64 {
        (self.position_ms + if self.paused { 0 } else { ((clock - self.at).max(0) as f64 * self.rate) as i64 }).max(0)
    }

    fn newer(&self, than: &Playback) -> bool {
        (self.seq, self.member_id.as_deref().unwrap_or("")) > (than.seq, than.member_id.as_deref().unwrap_or(""))
    }
}

/// What to do so as to be where the others are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fix {
    Nothing,
    Seek(i64),
    Speed(f64),
}

pub fn fix(here: i64, there: i64, p: &Playback, leaning: bool) -> Fix {
    let off = here - there;
    if p.paused {
        return if off.abs() > 500 { Fix::Seek(there) } else { Fix::Nothing };
    }
    match off.abs() {
        1500.. => Fix::Seek(there),
        n if n > if leaning { 80 } else { 250 } => Fix::Speed(p.rate * if off > 0 { 0.95 } else { 1.05 }),
        _ => Fix::Nothing,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Member {
    pub id: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub avatar_color: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub who: String,
    pub words: String,
    pub mine: bool,
}

/// All that is known of the ship at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ship {
    pub id: String,
    pub code: String,
    pub me: String,
    pub host: String,
    pub members: Vec<Member>,
    /// How each stands: «ready», «loading» and so on.
    pub states: std::collections::BTreeMap<String, String>,
    pub media: Media,
    pub playback: Option<Playback>,
    pub host_only: bool,
    pub linked: bool,
    pub lines: Vec<Line>,
    /// What to add to this device's clock to have the server's.
    pub ahead: i64,
}

impl Ship {
    pub fn is_host(&self) -> bool {
        self.me == self.host
    }

    pub fn steers(&self) -> bool {
        !self.host_only || self.is_host()
    }

    pub fn name(&self, id: &str) -> String {
        self.members.iter().find(|m| m.id == id).map(|m| m.display_name.clone()).unwrap_or_default()
    }

    pub fn clock(&self) -> i64 {
        millis() + self.ahead
    }

    /// Takes what the server says of it. An error is a word such as «party_ended».
    fn take(&mut self, v: &Value) -> Result<(), String> {
        if let Some(e) = text(v, "error") {
            return Err(e);
        }
        let Some(p) = v.get("party").filter(|p| p.is_object()) else { return Ok(()) };
        self.id = text(p, "id").unwrap_or_default();
        self.code = text(p, "code").unwrap_or(self.code.clone());
        self.host = text(p, "host_member_id").unwrap_or_default();
        self.host_only = p.get("host_only").and_then(Value::as_bool).unwrap_or(false);
        if let Some(me) = text(v, "member_id") {
            self.me = me;
        }
        if let Some(m) = v.get("members").cloned().and_then(|m| serde_json::from_value::<Vec<Member>>(m).ok()) {
            self.members = m;
        }
        let media: Media = p.get("media").cloned().and_then(|m| serde_json::from_value(m).ok()).unwrap_or_default();
        if media.key() != self.media.key() {
            self.playback = None;
        }
        self.media = media;
        if let Some(b) = p.get("playback").cloned().and_then(|b| serde_json::from_value(b).ok()) {
            self.accept(b);
        }
        Ok(())
    }

    fn accept(&mut self, b: Playback) -> bool {
        let other = b.media_key.as_ref().is_some_and(|k| *k != self.media.key());
        let barred = self.host_only && b.member_id.as_deref() != Some(&self.host);
        if other || barred || self.playback.as_ref().is_some_and(|p| !b.newer(p)) {
            return false;
        }
        self.playback = Some(b);
        true
    }
}

pub fn millis() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    Play { paused: bool, position: i64, rate: f64 },
    Media(Media, i64),
    State(&'static str),
    Say(String),
    HostOnly(bool),
    Leave,
    End,
}

/// What happened aboard, for whoever shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Now(Ship),
    /// A word to show for a moment: «أوقفت نورة العرض».
    Note(String),
    Over(String),
}

#[derive(Clone, Debug, Default)]
pub struct Me {
    pub device: String,
    pub name: String,
    pub avatar: Option<String>,
    pub color: Option<String>,
    pub profile: i32,
}

pub fn says(e: &str) -> String {
    match e {
        "party_not_found" => "لا توجد سفينة بهذا الرمز",
        "party_full" => "السفينة ممتلئة",
        "removed" | "not_member" => "انتهت المشاركة في هذه السفينة",
        "party_ended" => "انتهت الرحلة",
        "rate_limited" => "محاولات كثيرة، وتُعاد بعد دقيقة",
        "unavailable" => "المشاهدة الجماعية متوقفة في خدمة نوفيو الآن",
        "signed_out" => "يلزم تسجيل الدخول بحساب نوفيو",
        _ => "تعذّر الوصول إلى خدمة المشاهدة الجماعية",
    }
    .into()
}

fn why(t: Trouble) -> String {
    if t == Trouble::SignedOut { "signed_out".into() } else { "network".into() }
}

/// Makes a ship for a film, or goes aboard one by its code.
pub async fn board(a: &Account, me: &Me, how: Result<Media, String>) -> Result<Ship, String> {
    let mut with = json!({ "p_device_id": me.device, "p_display_name": me.name, "p_avatar_url": me.avatar, "p_avatar_color": me.color, "p_profile_index": me.profile });
    let name = match &how {
        Ok(m) => {
            with["p_media"] = serde_json::to_value(m).unwrap_or_default();
            with["p_playback"] = Value::Null;
            "watch_party_create"
        }
        Err(code) => {
            with["p_code"] = json!(code);
            "watch_party_join"
        }
    };
    let sent = millis();
    let mut got = a.rpc(name, with.clone()).await;
    // An older server does not know of the profile's number.
    if matches!(&got, Err(Trouble::Unreachable(e)) if e.contains("404")) {
        with.as_object_mut().map(|o| o.remove("p_profile_index"));
        got = a.rpc(name, with).await;
    }
    let v = got.map_err(why)?;
    let mut s = Ship::default();
    s.take(&v)?;
    if s.id.is_empty() || s.me.is_empty() {
        return Err("network".into());
    }
    if let Some(t) = v.get("server_time_ms").and_then(Value::as_i64) {
        let back = millis();
        s.ahead = t + (back - sent) / 2 - back;
    }
    Ok(s)
}

struct Wire {
    topic: String,
    number: u64,
}

impl Wire {
    fn say(&mut self, event: &str, payload: Value) -> Message {
        self.number += 1;
        Message::text(json!({ "topic": self.topic, "event": event, "payload": payload, "ref": self.number.to_string(), "join_ref": "1" }).to_string())
    }

    fn tell(&mut self, event: &str, payload: Value) -> Message {
        self.say("broadcast", json!({ "type": "broadcast", "event": event, "payload": payload }))
    }
}

/// Stays aboard until it is left or it ends. The orders come from this device, and the events are for its screen.
pub async fn sail(a: Account, me: Me, mut s: Ship, mut orders: mpsc::UnboundedReceiver<Order>, told: impl Fn(Event) + Send) {
    let mut state = ("browsing", None::<String>);
    let mut keep: Option<tokio::time::Instant> = None;
    let mut beat = tokio::time::Instant::now() + Duration::from_secs(60);
    let mut resumed = 0i64;
    let mut waited = 0i64;
    let mut ignored: Vec<String> = Vec::new();
    told(Event::Now(s.clone()));
    let mut fails = 0u32;
    'aboard: loop {
        let line = match a.wire().await {
            Ok((url, token)) => tokio_tungstenite::connect_async(url).await.ok().map(|l| (l.0, token)),
            Err(Trouble::SignedOut) => return told(Event::Over(says("signed_out"))),
            Err(_) => None,
        };
        let Some((mut line, token)) = line else {
            fails += 1;
            if fails > 40 {
                return told(Event::Over(says("network")));
            }
            // Nothing is lost while there is no line: the server is asked how things stand.
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(3)) => {}
                o = orders.recv() => match o {
                    Some(Order::Leave | Order::End) | None => {
                        let _ = a.rpc("watch_party_leave", json!({ "p_party_id": s.id, "p_device_id": me.device })).await;
                        return;
                    }
                    _ => {}
                }
            }
            match a.rpc("watch_party_heartbeat", json!({ "p_party_id": s.id, "p_device_id": me.device })).await {
                Ok(v) => match s.take(&v) {
                    Ok(()) => told(Event::Now(s.clone())),
                    Err(e) => return told(Event::Over(says(&e))),
                },
                Err(Trouble::SignedOut) => return told(Event::Over(says("signed_out"))),
                Err(_) => {}
            }
            continue;
        };
        fails = 0;
        let mut w = Wire { topic: format!("realtime:watch-party:{}", s.id), number: 0 };
        let hello = json!({ "config": { "broadcast": { "ack": false, "self": false }, "presence": { "key": s.me, "enabled": true }, "postgres_changes": [], "private": true }, "access_token": token });
        if line.send(w.say("phx_join", hello)).await.is_err() {
            tokio::time::sleep(Duration::from_secs(2)).await;
            continue;
        }
        let mut pulse = tokio::time::interval(Duration::from_secs(25));
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        loop {
            tokio::select! {
                m = line.next() => {
                    let Some(Ok(m)) = m else { break };
                    let Message::Text(words) = m else { continue };
                    let Ok(v) = serde_json::from_str::<Value>(&words) else { continue };
                    let payload = v.get("payload").cloned().unwrap_or(Value::Null);
                    match text(&v, "event").unwrap_or_default().as_str() {
                        "phx_reply" if v.get("ref").and_then(Value::as_str) == Some("1") => {
                            if payload.get("status").and_then(Value::as_str) != Some("ok") {
                                tokio::time::sleep(Duration::from_secs(4)).await;
                                break;
                            }
                            s.linked = true;
                            let mine = json!({ "member_id": s.me, "status": state.0, "media_key": state.1 });
                            for m in [w.say("presence", json!({ "type": "presence", "event": "track", "payload": mine })), w.tell("status", mine.clone()), w.tell("state_request", json!({ "member_id": s.me }))] {
                                let _ = line.send(m).await;
                            }
                            told(Event::Now(s.clone()));
                        }
                        "phx_error" | "phx_close" => break,
                        "presence_state" => {
                            for (k, x) in payload.as_object().into_iter().flatten() {
                                let how = x.pointer("/metas/0/status").and_then(Value::as_str).unwrap_or("browsing");
                                s.states.insert(k.clone(), how.into());
                            }
                            told(Event::Now(s.clone()));
                        }
                        "presence_diff" => {
                            for k in payload.get("leaves").and_then(Value::as_object).into_iter().flatten().map(|x| x.0) {
                                if payload.pointer(&format!("/joins/{k}")).is_none() {
                                    s.states.remove(k);
                                }
                            }
                            for (k, x) in payload.get("joins").and_then(Value::as_object).into_iter().flatten() {
                                s.states.entry(k.clone()).or_insert_with(|| x.pointer("/metas/0/status").and_then(Value::as_str).unwrap_or("browsing").into());
                            }
                            told(Event::Now(s.clone()));
                        }
                        "broadcast" => {
                            let p = payload.get("payload").cloned().unwrap_or(Value::Null);
                            match text(&payload, "event").unwrap_or_default().as_str() {
                                "state" => {
                                    if let Ok(b) = serde_json::from_value::<Playback>(p) {
                                        let old = s.playback.clone();
                                        if s.accept(b.clone()) {
                                            if old.as_ref().is_some_and(|o| o.paused) && !b.paused { resumed = millis(); }
                                            if let Some(n) = note(&s, old.as_ref(), &b) { told(Event::Note(n)); }
                                            told(Event::Now(s.clone()));
                                        }
                                    }
                                }
                                "state_request" => {
                                    let mine = json!({ "member_id": s.me, "status": state.0, "media_key": state.1 });
                                    let _ = line.send(w.tell("status", mine)).await;
                                    if let Some(b) = &s.playback { let _ = line.send(w.tell("state", serde_json::to_value(b).unwrap_or_default())).await; }
                                }
                                "status" => {
                                    if let (Some(who), Some(how)) = (text(&p, "member_id"), text(&p, "status")) {
                                        if how == "ready" { ignored.retain(|i| *i != who); }
                                        s.states.insert(who, how);
                                        told(Event::Now(s.clone()));
                                    }
                                }
                                "control" => { s.host_only = p.get("host_only").and_then(Value::as_bool).unwrap_or(s.host_only); told(Event::Now(s.clone())); }
                                "chat" => {
                                    let body = text(&p, "body").unwrap_or_default();
                                    let who = text(&p, "member_id").unwrap_or_default();
                                    if !body.is_empty() && who != s.me {
                                        s.lines.push(Line { who: text(&p, "name").unwrap_or_else(|| s.name(&who)), words: body, mine: false });
                                        told(Event::Now(s.clone()));
                                    }
                                }
                                "ended" => return told(Event::Over(says("party_ended"))),
                                "media" => {
                                    if let Some(m) = p.get("media").cloned().and_then(|m| serde_json::from_value::<Media>(m).ok()) {
                                        if m.key() != s.media.key() { s.playback = None; ignored.clear(); }
                                        s.media = m;
                                        if let Some(b) = p.get("playback").cloned().and_then(|b| serde_json::from_value(b).ok()) { s.accept(b); }
                                        told(Event::Now(s.clone()));
                                    }
                                }
                                "member_joined" | "member_left" => {
                                    let who = text(&p, "member_id").unwrap_or_default();
                                    let left = s.name(&who);
                                    if who == s.me && text(&p, "reason").as_deref() == Some("removed") { return told(Event::Over(says("removed"))); }
                                    if let Ok(v) = a.rpc("watch_party_heartbeat", json!({ "p_party_id": s.id, "p_device_id": me.device })).await {
                                        if let Err(e) = s.take(&v) { return told(Event::Over(says(&e))); }
                                    }
                                    let came = s.name(&who);
                                    if who != s.me {
                                        if !came.is_empty() && left.is_empty() { told(Event::Note(format!("{came} على متن السفينة"))); }
                                        if came.is_empty() && !left.is_empty() { told(Event::Note(format!("غادر السفينة: {left}"))); s.states.remove(&who); }
                                    }
                                    told(Event::Now(s.clone()));
                                }
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
                o = orders.recv() => {
                    let Some(o) = o else { break 'aboard };
                    match o {
                        Order::Play { paused, position, rate } if s.steers() => {
                            let b = Playback { seq: s.playback.as_ref().map_or(0, |p| p.seq) + 1, member_id: Some(s.me.clone()), paused, position_ms: position.max(0), rate: rate.clamp(0.25, 4.0), at: s.clock(), media_key: Some(s.media.key()), waiting: false };
                            if !paused { resumed = millis(); }
                            let _ = line.send(w.tell("state", serde_json::to_value(&b).unwrap_or_default())).await;
                            s.playback = Some(b);
                            keep = Some(tokio::time::Instant::now() + Duration::from_millis(1500));
                            told(Event::Now(s.clone()));
                        }
                        Order::Play { .. } => {}
                        Order::Media(m, position) if s.is_host() => {
                            if m.key() != s.media.key() {
                                s.media = m.clone();
                                s.playback = Some(Playback { seq: s.playback.as_ref().map_or(0, |p| p.seq) + 1, member_id: Some(s.me.clone()), paused: false, position_ms: position, rate: 1.0, at: s.clock(), media_key: Some(m.key()), waiting: false });
                                ignored.clear();
                                let with = json!({ "p_party_id": s.id, "p_device_id": me.device, "p_media": m, "p_playback": s.playback });
                                if let Ok(v) = a.rpc("watch_party_update", with).await { let _ = s.take(&v); }
                                told(Event::Now(s.clone()));
                            }
                        }
                        Order::Media(..) => {}
                        Order::State(how) => {
                            let next = (how, Some(s.media.key()));
                            if next != state {
                                state = next;
                                s.states.insert(s.me.clone(), how.into());
                                let _ = line.send(w.tell("status", json!({ "member_id": s.me, "status": how, "media_key": state.1 }))).await;
                                told(Event::Now(s.clone()));
                            }
                        }
                        Order::Say(words) => {
                            let with = json!({ "p_party_id": s.id, "p_device_id": me.device, "p_body": words, "p_client_id": format!("mawj-{}", millis()) });
                            match a.rpc("watch_party_send_message", with).await {
                                Ok(v) if text(&v, "error").is_none() => { s.lines.push(Line { who: me.name.clone(), words, mine: true }); told(Event::Now(s.clone())); }
                                _ => told(Event::Note("لم تُرسل الرسالة".into())),
                            }
                        }
                        Order::HostOnly(on) => {
                            if let Ok(v) = a.rpc("watch_party_set_host_only", json!({ "p_party_id": s.id, "p_device_id": me.device, "p_host_only": on })).await { let _ = s.take(&v); }
                            told(Event::Now(s.clone()));
                        }
                        Order::Leave => break 'aboard,
                        Order::End => {
                            let _ = a.rpc("watch_party_end", json!({ "p_party_id": s.id, "p_device_id": me.device })).await;
                            return;
                        }
                    }
                }
                _ = pulse.tick() => {
                    w.number += 1;
                    let m = json!({ "topic": "phoenix", "event": "heartbeat", "payload": {}, "ref": w.number.to_string() });
                    if line.send(Message::text(m.to_string())).await.is_err() { break; }
                }
                _ = tick.tick() => {
                    let now = tokio::time::Instant::now();
                    if keep.is_some_and(|k| k <= now) {
                        keep = None;
                        let with = json!({ "p_party_id": s.id, "p_device_id": me.device, "p_playback": s.playback });
                        if let Ok(v) = a.rpc("watch_party_update", with).await { if let Err(e) = s.take(&v) { return told(Event::Over(says(&e))); } }
                    }
                    if beat <= now {
                        beat = now + Duration::from_secs(120);
                        if let Ok(v) = a.rpc("watch_party_heartbeat", json!({ "p_party_id": s.id, "p_device_id": me.device })).await {
                            if let Err(e) = s.take(&v) { return told(Event::Over(says(&e))); }
                            told(Event::Now(s.clone()));
                        }
                    }
                    if let Some(b) = wait_for_all(&s, &mut ignored, &mut waited, resumed) {
                        if !b.paused { resumed = millis(); }
                        let _ = line.send(w.tell("state", serde_json::to_value(&b).unwrap_or_default())).await;
                        s.playback = Some(b);
                        keep = Some(now + Duration::from_millis(1500));
                        told(Event::Now(s.clone()));
                    }
                }
            }
        }
        s.linked = false;
        told(Event::Now(s.clone()));
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let _ = a.rpc("watch_party_leave", json!({ "p_party_id": s.id, "p_device_id": me.device })).await;
}

/// The film stops for those whose film has not come yet, and goes on when it has. One device decides for all.
fn wait_for_all(s: &Ship, ignored: &mut Vec<String>, waited: &mut i64, resumed: i64) -> Option<Playback> {
    let here = |id: &str| id == s.me || s.states.contains_key(id);
    let decides = if here(&s.host) || s.host_only { s.host.clone() } else { s.members.iter().find(|m| here(&m.id)).map(|m| m.id.clone()).unwrap_or(s.me.clone()) };
    let p = s.playback.as_ref()?;
    if decides != s.me {
        *waited = 0;
        return None;
    }
    let late: Vec<String> = s.states.iter().filter(|(k, v)| matches!(v.as_str(), "loading" | "buffering") && !ignored.contains(k)).map(|(k, _)| k.clone()).collect();
    let next = |paused: bool, position_ms: i64, waiting: bool| Playback { seq: p.seq + 1, member_id: Some(s.me.clone()), paused, position_ms, rate: p.rate, at: s.clock(), media_key: Some(s.media.key()), waiting };
    if !p.paused && !late.is_empty() && millis() - resumed > 3000 {
        *waited = millis();
        return Some(next(true, p.now(s.clock()), true));
    }
    if p.paused && p.waiting {
        if *waited == 0 {
            *waited = millis();
        }
        if late.is_empty() || millis() - *waited > 15_000 {
            ignored.extend(late);
            *waited = 0;
            return Some(next(false, p.position_ms, false));
        }
    }
    None
}

fn note(s: &Ship, old: Option<&Playback>, new: &Playback) -> Option<String> {
    let old = old.filter(|o| !o.waiting && !new.waiting)?;
    let who = new.member_id.as_deref().filter(|m| *m != s.me).map(|m| s.name(m)).filter(|n| !n.is_empty())?;
    let t = new.position_ms.max(0) / 1000;
    if old.paused != new.paused {
        Some(if new.paused { format!("إيقاف مؤقت من {who}") } else { format!("استئناف من {who}") })
    } else if (new.position_ms - old.now(new.at)).abs() > 2000 {
        Some(format!("انتقال إلى {}:{:02}:{:02} من {who}", t / 3600, t / 60 % 60, t % 60))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_moments() {
        assert_eq!(code(" abc-de2 ").as_deref(), Some("ABCDE2"));
        assert_eq!(code("https://nuvio.tv/party/ABCDE2/").as_deref(), Some("ABCDE2"));
        assert_eq!((code("ABC"), spaced("ABCDE2").as_str()), (None, "ABC DE2"));
        let p = Playback { position_ms: 10_000, rate: 2.0, at: 1000, seq: 3, ..Default::default() };
        assert_eq!((p.now(2000), Playback { paused: true, ..p.clone() }.now(9000)), (12_000, 10_000));
        assert_eq!(fix(12_100, 12_000, &p, false), Fix::Nothing);
        assert_eq!(fix(12_100, 12_000, &p, true), Fix::Speed(1.9));
        assert_eq!(fix(11_000, 12_000, &p, false), Fix::Speed(2.1));
        assert_eq!(fix(1000, 12_000, &p, false), Fix::Seek(12_000));
        let mut s = Ship { me: "a".into(), host: "a".into(), playback: Some(p.clone()), ..Default::default() };
        assert!(!s.accept(Playback { seq: 2, ..p.clone() }) && s.accept(Playback { seq: 4, media_key: None, ..p.clone() }));
        s.states.insert("b".into(), "buffering".into());
        let (mut ignored, mut waited) = (Vec::new(), 0);
        let b = wait_for_all(&s, &mut ignored, &mut waited, 0).unwrap();
        assert!(b.paused && b.waiting);
        s.playback = Some(b);
        s.states.insert("b".into(), "ready".into());
        assert!(!wait_for_all(&s, &mut ignored, &mut waited, 0).unwrap().paused);
        let m = Media::of(&Title { id: "tt1".into(), kind: "Series".into(), ..Default::default() }, Some((1, 2)), "tt1:1:2", "");
        assert_eq!(m.key(), "series|tt1|1|2");
    }
}
