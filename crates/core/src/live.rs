//! «مباشر»: lists of channels, where they come from, and which of them really play.

use crate::cache::{name_for, write_whole};
use crate::countries::COUNTRIES;
use crate::net::Net;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const AGENT: &str = "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0 Mobile Safari/537.36";
/// How a Stalker portal expects its boxes to call themselves.
const BOX: &str = "Mozilla/5.0 (QtEmbedded; U; Linux; C) AppleWebKit/533.3 (KHTML, like Gecko) MAG200 stbapp ver: 2 rev: 250 Safari/533.3";
const LIST_BYTES: usize = 40 << 20;
const RECENT: usize = 12;
/// A channel that played is taken at its word for this long, and a dead one is left alone.
const TRUSTED: u64 = 12 * 3600;
const LEFT_ALONE: u64 = 24 * 3600;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    M3u,
    Xtream,
    Stalker,
}

/// Where channels come from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub address: String,
    pub user: String,
    pub secret: String,
    pub on: bool,
}

const READY: &str = "ready:";

impl Source {
    /// Public lists hold many dead channels; an account of the owner's own is not to be knocked on.
    pub fn checked(&self) -> bool {
        self.id.starts_with(READY)
    }

    /// Lists of the whole world are chosen from by country, the others by kind.
    pub fn by_country(&self) -> bool {
        matches!(self.id.as_str(), "ready:all" | "ready:free")
    }
}

/// The lists every new owner starts with. Only their addresses are in the app.
pub fn ready() -> Vec<Source> {
    [
        ("sa", "السعودية", "https://iptv-org.github.io/iptv/countries/sa.m3u", true),
        ("ar", "العربية", "https://iptv-org.github.io/iptv/languages/ara.m3u", true),
        ("all", "كل الدول", "https://iptv-org.github.io/iptv/index.m3u", false),
        ("free", "Free-TV", "https://raw.githubusercontent.com/Free-TV/IPTV/master/playlist.m3u8", false),
    ]
    .iter()
    .map(|(id, name, address, on)| Source { id: format!("{READY}{id}"), name: name.to_string(), address: address.to_string(), on: *on, ..Default::default() })
    .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Way {
    pub url: String,
    pub headers: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Channel {
    pub name: String,
    pub logo: String,
    pub groups: Vec<String>,
    pub country: String,
    /// The channel's name among all lists, such as «AlEkhbariya.sa».
    pub known: String,
    pub source: String,
    /// The same channel often has several addresses; the first that plays is used.
    pub ways: Vec<Way>,
}

impl Channel {
    pub fn key(&self) -> String {
        if self.known.is_empty() { name_for(self.ways.first().map_or("", |w| &w.url)) } else { format!("{}|{}", self.known, self.name) }
    }

    pub fn group_line(&self) -> String {
        match self.groups.first() {
            Some(g) => category(g).to_string(),
            None => country(&self.country).unwrap_or("عامة").to_string(),
        }
    }

    pub fn fits(&self, words: &str) -> bool {
        let all = loose(&format!("{} {} {}", self.name, arabic_name(&self.known).unwrap_or_default(), self.known));
        loose(words).split_whitespace().all(|w| all.contains(w))
    }

    /// Its Arabic name when it has one that everybody knows.
    pub fn shown(&self) -> &str {
        arabic_name(&self.known).unwrap_or(&self.name)
    }
}

/// Letters that people write in more than one way are made one.
fn loose(words: &str) -> String {
    words
        .to_lowercase()
        .chars()
        .filter(|c| !matches!(c, '\u{064b}'..='\u{0652}' | 'ـ'))
        .map(|c| match c {
            'أ' | 'إ' | 'آ' => 'ا',
            'ة' => 'ه',
            'ى' => 'ي',
            c => c,
        })
        .collect()
}

pub fn country(code: &str) -> Option<&'static str> {
    COUNTRIES.iter().find(|c| c.0 == code).map(|c| c.1)
}

pub fn category(name: &str) -> &str {
    match name.trim().to_lowercase().as_str() {
        "" | "general" | "undefined" => "عامة",
        "news" | "news (ar)" => "أخبار",
        "sports" | "sport" => "رياضة",
        "kids" | "children" => "أطفال",
        "animation" => "رسوم متحركة",
        "documentary" => "وثائقي",
        "movies" => "أفلام",
        "series" => "مسلسلات",
        "music" => "موسيقى",
        "religious" | "religion" => "دينية",
        "entertainment" => "ترفيه",
        "culture" => "ثقافة",
        "education" => "تعليم",
        "business" => "اقتصاد",
        "family" => "عائلية",
        "cooking" => "طبخ",
        "comedy" => "كوميديا",
        "classic" => "كلاسيكية",
        "lifestyle" => "نمط الحياة",
        "outdoor" => "طبيعة",
        "relax" => "استرخاء",
        "science" => "علوم",
        "travel" => "سفر",
        "weather" => "طقس",
        "auto" => "سيارات",
        "legislative" => "برلمانية",
        "public" => "عامة",
        "shop" => "تسوّق",
        "interactive" => "تفاعلية",
        _ => name,
    }
}

fn arabic_name(known: &str) -> Option<&'static str> {
    Some(match known {
        "AlEkhbariya.sa" => "الإخبارية",
        "AlSaudiya.sa" => "السعودية",
        "AlSaudiyaAlaan.sa" => "السعودية الآن",
        "SBC.sa" => "SBC",
        "ThikrayatTV.sa" => "ذكريات",
        "SaudiThaqafiyaTV.sa" => "الثقافية",
        "AlQuranAlKareemTV.sa" => "القرآن الكريم",
        "AlSunnahAlNabawiyahTV.sa" => "السنة النبوية",
        "MakkahTV.sa" => "مكة",
        "AlResalah.sa" => "الرسالة",
        "IqraaArabic.sa" => "اقرأ",
        "IqraaQuran.sa" => "اقرأ للقرآن",
        "Alarabiya.ae" => "العربية",
        "AlHadath.sa" => "الحدث",
        "AlArabiyaBusiness.ae" => "العربية Business",
        "AsharqNews.sa" => "الشرق للأخبار",
        "AsharqDocumentary.sa" => "الشرق الوثائقية",
        "AsharqDiscovery.sa" => "الشرق ديسكفري",
        "RotanaCinemaKSA.sa" => "روتانا سينما",
        "RotanaCinemaEgypt.eg" => "روتانا سينما مصر",
        "RotanaClassic.sa" => "روتانا كلاسيك",
        "RotanaComedy.sa" => "روتانا كوميدي",
        "RotanaDrama.sa" => "روتانا دراما",
        "RotanaKhalijia.sa" => "روتانا خليجية",
        "RotanaMusic.sa" => "روتانا موسيقى",
        "RotanaClip.sa" => "روتانا كليب",
        "SkyNewsArabia.ae" => "سكاي نيوز عربية",
        "CNBCArabiya.ae" => "CNBC عربية",
        "AlJazeera.qa" => "الجزيرة",
        "AlJazeeraMubasher.qa" => "الجزيرة مباشر",
        "AlJazeeraDocumentary.qa" => "الجزيرة الوثائقية",
        "AlArabyTV.qa" => "العربي",
        "SpacetoonArabic.ae" => "سبيستون",
        "Baraem.qa" => "براعم",
        "JeemTV.qa" => "جيم",
        "SharjahTV.ae" => "الشارقة",
        "SharjahSports.ae" => "الشارقة الرياضية",
        "AjmanTV.ae" => "عجمان",
        "FujairahTV.ae" => "الفجيرة",
        "AlMashhad.ae" => "المشهد",
        "OmanTV.om" => "عُمان",
        "BahrainTV.bh" => "البحرين",
        "QatarTelevision.qa" => "قطر",
        "KTV1.kw" => "الكويت الأولى",
        "KTV2.kw" => "الكويت الثانية",
        "AlraiTV.kw" => "الراي",
        "JordanTV.jo" => "الأردن",
        "RoyaTV.jo" => "رؤيا",
        "AlMamlakaTV.jo" => "المملكة",
        "AlJadeed.lb" => "الجديد",
        "AlIraqia.iq" => "العراقية",
        "AlSharqiya.iq" => "الشرقية",
        "ExtraNews.eg" => "إكسترا نيوز",
        "AlQaheraNews.eg" => "القاهرة الإخبارية",
        "SudanTV.sd" => "السودان",
        "AlArabiyaEnglish.sa" => "العربية English",
        "KSASports1.sa" => "السعودية الرياضية 1",
        "KSASports2.sa" => "السعودية الرياضية 2",
        "KSASports3.sa" => "السعودية الرياضية 3",
        "KSASports4.sa" => "السعودية الرياضية 4",
        "IqraaAfricaEurope.sa" => "اقرأ أفريقيا وأوروبا",
        "AtfalMawahebTV.sa" => "أطفال ومواهب",
        "Aflam.sa" => "أفلام",
        "MoviesAction.sa" => "أفلام الأكشن",
        "MoviesThriller.sa" => "أفلام الإثارة",
        "BabAlHara.sa" => "باب الحارة",
        "Maraya.sa" => "مرايا",
        "Tarab.sa" => "طرب",
        "Fairuz.sa" => "فيروز",
        "MohammedAbdo.sa" => "محمد عبده",
        "AbdulmajeedAbdullah.sa" => "عبد المجيد عبد الله",
        "RabehSaqer.sa" => "رابح صقر",
        "RashidAlMajed.sa" => "راشد الماجد",
        "MajidAlMohandis.sa" => "ماجد المهندس",
        "SaudiaRadio.sa" => "إذاعة السعودية",
        "AlRiyadhRadio.sa" => "إذاعة الرياض",
        "JeddahRadio.sa" => "إذاعة جدة",
        "HolyQuranRadio.sa" => "إذاعة القرآن الكريم",
        "NidaeAlIslamRadio.sa" => "إذاعة نداء الإسلام",
        "AsharqRadio.sa" => "راديو الشرق",
        "AlkhuzamaRadio.sa" => "إذاعة الخزامى",
        "PanoramaFM.sa" => "بانوراما FM",
        _ => return None,
    })
}

/// Channels that everybody knows come first, and stations with no picture last.
pub fn standing(c: &Channel) -> u8 {
    let heard = [" radio", " fm", "إذاعة", "راديو"].iter().any(|w| c.name.to_lowercase().contains(w)) || c.known.contains("Radio.");
    if heard { 2 } else if arabic_name(&c.known).is_some() { 0 } else { 1 }
}

// ---------------------------------------------------------------- reading a list

/// The parts of `#EXTINF:-1 tvg-id="…" group-title="…",Name`.
fn entry(line: &str) -> (HashMap<&str, &str>, &str) {
    let (mut parts, mut rest) = (HashMap::new(), line);
    // A comma inside quotes does not end the attributes.
    while let Some(q) = rest.find('"') {
        if rest[..q].contains(',') {
            break;
        }
        let Some(end) = rest[q + 1..].find('"').map(|e| q + 1 + e) else { break };
        if let Some(name) = rest[..q].trim_end().strip_suffix('=').and_then(|n| n.rsplit([' ', '\t']).next()) {
            parts.insert(name, rest[q + 1..end].trim());
        }
        rest = &rest[end + 1..];
    }
    (parts, rest.split_once(',').map_or("", |r| r.1).trim())
}

/// «Al Hadath (1080p) [Not 24/7]» is «Al Hadath»; the rest says how the channel is.
fn plain_name(raw: &str) -> (String, bool) {
    let blocked = raw.to_lowercase().contains("[geo-blocked]");
    let mut name = raw.to_string();
    for (open, close) in [('[', ']'), ('(', ')')] {
        while let (Some(a), Some(b)) = (name.rfind(open), name.rfind(close)) {
            let inner = name.get(a + 1..b).unwrap_or("");
            let size = inner.ends_with(['p', 'i']) && inner[..inner.len() - 1].chars().all(|c| c.is_ascii_digit());
            if a > b || name[b + close.len_utf8()..].trim() != "" || (open == '(' && !size) {
                break;
            }
            name.truncate(a);
        }
    }
    (name.trim_end_matches(['Ⓢ', 'Ⓖ', 'Ⓨ', 'Ⓣ', ' ']).trim().to_string(), blocked || raw.contains('Ⓖ'))
}

/// Pages that show a video but are none.
fn playable(url: &str) -> bool {
    let Some(host) = url.strip_prefix("http").and_then(|u| u.trim_start_matches('s').strip_prefix("://")).and_then(|u| u.split(['/', ':', '?']).next()) else { return false };
    !["youtube.com", "youtu.be", "twitch.tv", "dailymotion.com"].iter().any(|s| host == *s || host.ends_with(&format!(".{s}")))
}

pub fn parse_m3u(body: &str, source: &Source) -> Vec<Channel> {
    let mut out: Vec<Channel> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut next: Option<(Channel, bool, Vec<(String, String)>)> = None;
    let mut group = String::new();
    for line in body.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            let (parts, title) = entry(info);
            let part = |k: &str| parts.get(k).copied().unwrap_or("");
            let (name, blocked) = plain_name(if title.is_empty() { part("tvg-name") } else { title });
            let known = part("tvg-id").split('@').next().unwrap_or("").to_string();
            let mut code = part("tvg-country").split([';', ',']).next().unwrap_or("").to_lowercase();
            if code.len() != 2 {
                code = known.rsplit_once('.').map(|k| k.1.to_lowercase()).filter(|c| c.len() == 2).unwrap_or_default();
            }
            if code == "gb" {
                code = "uk".into();
            }
            let headers = [("http-user-agent", "User-Agent"), ("user-agent", "User-Agent"), ("http-referrer", "Referer")]
                .iter()
                .filter(|(k, _)| !part(k).is_empty())
                .map(|(k, h)| (h.to_string(), part(k).to_string()))
                .collect();
            let groups = part("group-title").split(';').map(str::trim).filter(|g| !g.is_empty()).map(String::from).collect();
            next = Some((Channel { name, logo: part("tvg-logo").to_string(), groups, country: code, known, source: source.id.clone(), ways: Vec::new() }, blocked, headers));
        } else if let Some(g) = line.strip_prefix("#EXTGRP:") {
            group = g.trim().to_string();
        } else if let Some(o) = line.strip_prefix("#EXTVLCOPT:") {
            if let (Some((_, _, headers)), Some((k, v))) = (&mut next, o.split_once('=')) {
                let name = match k.trim() {
                    "http-user-agent" => "User-Agent",
                    "http-referrer" => "Referer",
                    "http-origin" => "Origin",
                    _ => continue,
                };
                if !headers.iter().any(|h| h.0 == name) {
                    headers.push((name.into(), v.trim().into()));
                }
            }
        } else if !line.starts_with('#') {
            let Some((mut c, blocked, mut headers)) = next.take() else { continue };
            // «address|User-Agent=…&Referer=…» is how some players write headers.
            let (url, more) = line.split_once('|').unwrap_or((line, ""));
            for (k, v) in more.split('&').filter_map(|p| p.split_once('=')) {
                headers.push((k.to_string(), v.to_string()));
            }
            let film = c.groups.iter().any(|g| g.starts_with("VOD"));
            // A list of the owner's own is shown as it is.
            if !playable(url) || c.name.is_empty() || (source.checked() && (blocked || film)) {
                continue;
            }
            if c.groups.is_empty() && !group.is_empty() {
                c.groups.push(group.clone());
            }
            if source.id == "ready:free" {
                // Its groups are the countries' names, which are read from the code instead.
                c.groups.retain(|g| category(g) != g);
            }
            let way = Way { url: url.to_string(), headers };
            // Another address for a channel already read, or a channel of its own.
            let same = (source.checked() && !c.known.is_empty()).then(|| c.known.clone());
            match same.as_ref().and_then(|k| places.get(k)) {
                Some(at) => {
                    let o = &mut out[*at];
                    if !o.ways.contains(&way) {
                        o.ways.push(way);
                    }
                }
                None => {
                    if let Some(k) = same {
                        places.insert(k, out.len());
                    }
                    c.ways.push(way);
                    out.push(c);
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- the accounts

/// «host:8080/get.php?username=…» or «host/c/»: whatever was pasted, the server is its beginning.
pub fn server_of(address: &str) -> String {
    let a = address.trim();
    let a = if a.starts_with("http://") || a.starts_with("https://") { a.to_string() } else { format!("http://{a}") };
    let cut = ["/get.php", "/player_api.php", "/xmltv.php", "/portal.php", "/server/load.php", "/c/"].iter().filter_map(|e| a.find(e)).min().unwrap_or(a.len());
    a[..cut].trim_end_matches('/').trim_end_matches("/c").to_string()
}

fn some_text(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

async fn json(net: &Net, url: &str, headers: &[(String, String)]) -> Result<Value, String> {
    let a = net.peek(url, headers, LIST_BYTES, Duration::from_secs(40)).await.map_err(|e| e.0)?;
    match a.status {
        200 => serde_json::from_slice(&a.body).map_err(|_| "الخادم لم يرد بما يُفهم".to_string()),
        401 | 403 => Err("رُفضت بيانات الدخول".into()),
        s => Err(format!("HTTP {s}")),
    }
}

fn xtream_api(s: &Source, action: &str) -> String {
    let e = crate::addon::encode;
    format!("{}/player_api.php?username={}&password={}{}", server_of(&s.address), e(&s.user), e(&s.secret), if action.is_empty() { String::new() } else { format!("&action={action}") })
}

fn plain_agent() -> Vec<(String, String)> {
    vec![("User-Agent".into(), AGENT.into())]
}

async fn xtream(net: &Net, s: &Source) -> Result<Vec<Channel>, String> {
    let me = json(net, &xtream_api(s, ""), &plain_agent()).await?;
    let info = me.get("user_info").ok_or("رُفضت بيانات الدخول")?;
    if some_text(info, "auth") == "0" {
        return Err("رُفضت بيانات الدخول".into());
    }
    if let state @ ("Expired" | "Banned" | "Disabled") = some_text(info, "status").as_str() {
        return Err(if state == "Expired" { "انتهى الاشتراك".into() } else { "الاشتراك موقوف".into() });
    }
    let groups = json(net, &xtream_api(s, "get_live_categories"), &plain_agent()).await.unwrap_or_default();
    let groups: HashMap<String, String> = groups.as_array().into_iter().flatten().map(|g| (some_text(g, "category_id"), some_text(g, "category_name"))).collect();
    let list = json(net, &xtream_api(s, "get_live_streams"), &plain_agent()).await?;
    let e = crate::addon::encode;
    let base = format!("{}/live/{}/{}", server_of(&s.address), e(&s.user), e(&s.secret));
    Ok(list.as_array().into_iter().flatten().filter_map(|c| {
        let id = some_text(c, "stream_id");
        let name = some_text(c, "name");
        (!id.is_empty() && !name.is_empty()).then(|| Channel {
            name,
            logo: some_text(c, "stream_icon"),
            groups: groups.get(&some_text(c, "category_id")).cloned().into_iter().collect(),
            known: String::new(),
            country: String::new(),
            source: s.id.clone(),
            ways: vec![Way { url: format!("{base}/{id}.ts"), headers: plain_agent() }],
        })
    }).collect())
}

/// An open door to a Stalker portal.
struct Portal {
    load: String,
    headers: Vec<(String, String)>,
}

async fn stalker_open(net: &Net, s: &Source) -> Result<Portal, String> {
    let server = server_of(&s.address);
    let mac = s.user.trim().to_uppercase();
    let mut headers = vec![
        ("User-Agent".to_string(), BOX.to_string()),
        ("X-User-Agent".into(), "Model: MAG250; Link: WiFi".into()),
        ("Referer".into(), format!("{server}/c/")),
        ("Cookie".into(), format!("mac={}; stb_lang=en; timezone=Asia/Riyadh", mac.replace(':', "%3A"))),
    ];
    let mut why = String::from("لم يرد الخادم");
    for path in ["portal.php", "stalker_portal/server/load.php", "server/load.php"] {
        let load = format!("{server}/{path}");
        match json(net, &format!("{load}?type=stb&action=handshake&token=&JsHttpRequest=1-xml"), &headers).await {
            Ok(v) => {
                let token = v.pointer("/js/token").and_then(Value::as_str).unwrap_or("").to_string();
                if token.is_empty() {
                    why = "رُفض عنوان MAC".into();
                    continue;
                }
                headers.push(("Authorization".into(), format!("Bearer {token}")));
                let me = json(net, &format!("{load}?type=stb&action=get_profile&JsHttpRequest=1-xml"), &headers).await?;
                if me.pointer("/js/id").is_none_or(Value::is_null) {
                    return Err("رُفض عنوان MAC".into());
                }
                return Ok(Portal { load, headers });
            }
            Err(e) => why = e,
        }
    }
    Err(why)
}

const STALKER: &str = "stalker:";

async fn stalker(net: &Net, s: &Source) -> Result<Vec<Channel>, String> {
    let p = stalker_open(net, s).await?;
    let genres = json(net, &format!("{}?type=itv&action=get_genres&JsHttpRequest=1-xml", p.load), &p.headers).await.unwrap_or_default();
    let genres: HashMap<String, String> = genres.get("js").and_then(Value::as_array).into_iter().flatten().map(|g| (some_text(g, "id"), some_text(g, "title"))).collect();
    let list = json(net, &format!("{}?type=itv&action=get_all_channels&JsHttpRequest=1-xml", p.load), &p.headers).await?;
    let list = list.pointer("/js/data").and_then(Value::as_array).cloned().ok_or("لا توجد قنوات في هذا الاشتراك")?;
    Ok(list.iter().filter_map(|c| {
        let (name, cmd, logo) = (some_text(c, "name"), some_text(c, "cmd"), some_text(c, "logo"));
        (!name.is_empty() && !cmd.is_empty()).then(|| Channel {
            name,
            logo: if logo.is_empty() || logo.starts_with("http") { logo } else { format!("{}/misc/logos/320/{logo}", p.load.rsplit_once("/server/").map_or(p.load.trim_end_matches("/portal.php"), |l| l.0)) },
            groups: genres.get(&some_text(c, "tv_genre_id")).cloned().into_iter().collect(),
            source: s.id.clone(),
            // The address is given anew each time it is asked for.
            ways: vec![Way { url: format!("{STALKER}{}:{cmd}", some_text(c, "id")), headers: Vec::new() }],
            ..Default::default()
        })
    }).collect())
}

/// Channels, and the guides that their list names for itself.
pub async fn channels(net: &Net, s: &Source) -> Result<(Vec<Channel>, Vec<String>), String> {
    let mut guides = Vec::new();
    let list = match s.kind {
        Kind::Xtream => xtream(net, s).await?,
        Kind::Stalker => stalker(net, s).await?,
        Kind::M3u => {
            let a = net.peek(&s.address, &plain_agent(), LIST_BYTES, Duration::from_secs(60)).await.map_err(|e| e.0)?;
            if a.status != 200 {
                return Err(format!("HTTP {}", a.status));
            }
            let body = String::from_utf8_lossy(&a.body);
            if !body.contains("#EXTINF") {
                return Err("الرابط ليس قائمة قنوات".into());
            }
            if !s.checked() {
                guides = guides_of(&body);
            }
            tokio::task::spawn_blocking({
                let (body, s) = (body.into_owned(), s.clone());
                move || parse_m3u(&body, &s)
            })
            .await
            .unwrap_or_default()
        }
    };
    if list.is_empty() { Err("لا توجد قنوات في هذا المصدر".into()) } else { Ok((list, guides)) }
}

/// The guides named in a list's first line. A line that names dozens means the whole world's, which is not for a tablet.
fn guides_of(body: &str) -> Vec<String> {
    let first = body.trim_start_matches('\u{feff}').lines().next().unwrap_or("");
    let (parts, _) = entry(first);
    let all: Vec<String> = ["x-tvg-url", "url-tvg", "tvg-url"].iter().filter_map(|k| parts.get(k)).flat_map(|v| v.split(',')).map(|u| u.trim().to_string()).filter(|u| u.starts_with("http")).collect();
    if all.len() > 3 { Vec::new() } else { all }
}

/// The address to play now. Only a Stalker portal has to be asked for it.
pub async fn address(net: &Net, s: Option<&Source>, way: &Way) -> Result<Way, String> {
    let Some(cmd) = way.url.strip_prefix(STALKER) else { return Ok(way.clone()) };
    let s = s.ok_or("حُذف مصدر هذه القناة")?;
    let cmd = cmd.split_once(':').map_or(cmd, |c| c.1);
    let p = stalker_open(net, s).await?;
    let v = json(net, &format!("{}?type=itv&action=create_link&cmd={}&forced_storage=0&disable_ad=0&JsHttpRequest=1-xml", p.load, crate::addon::encode(cmd)), &p.headers).await?;
    let said = v.pointer("/js/cmd").and_then(Value::as_str).unwrap_or(cmd);
    let url = said.split_whitespace().find(|w| w.starts_with("http")).ok_or("لم يُعطِ الخادم رابط القناة")?;
    Ok(Way { url: url.to_string(), headers: vec![("User-Agent".into(), BOX.into())] })
}

/// What is on now and after it, when the account tells.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Programme {
    pub name: String,
    pub from: i64,
    pub to: i64,
}

pub async fn guide(net: &Net, s: &Source, c: &Channel) -> Vec<Programme> {
    let Some(way) = c.ways.first() else { return Vec::new() };
    let list = match s.kind {
        Kind::M3u => return Vec::new(),
        Kind::Xtream => {
            let id = way.url.rsplit('/').next().unwrap_or("").trim_end_matches(".ts").to_string();
            let Ok(v) = json(net, &format!("{}&stream_id={id}&limit=14", xtream_api(s, "get_short_epg")), &plain_agent()).await else { return Vec::new() };
            v.get("epg_listings").and_then(Value::as_array).cloned().unwrap_or_default()
        }
        Kind::Stalker => {
            let id = way.url.trim_start_matches(STALKER).split(':').next().unwrap_or("").to_string();
            let Ok(p) = stalker_open(net, s).await else { return Vec::new() };
            let Ok(v) = json(net, &format!("{}?type=itv&action=get_short_epg&ch_id={id}&size=14&JsHttpRequest=1-xml", p.load), &p.headers).await else { return Vec::new() };
            v.get("js").and_then(Value::as_array).cloned().unwrap_or_default()
        }
    };
    use base64::Engine;
    let words = |v: &Value| {
        let raw = if s.kind == Kind::Xtream { some_text(v, "title") } else { some_text(v, "name") };
        if s.kind != Kind::Xtream {
            return raw;
        }
        base64::engine::general_purpose::STANDARD.decode(&raw).ok().and_then(|b| String::from_utf8(b).ok()).unwrap_or(raw)
    };
    list.iter()
        .map(|v| Programme { name: words(v).trim().to_string(), from: some_text(v, "start_timestamp").parse().unwrap_or(0), to: some_text(v, "stop_timestamp").parse().unwrap_or(0) })
        .filter(|p| !p.name.is_empty() && p.to > p.from)
        .collect()
}

// ---------------------------------------------------------------- does it play?

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Works {
    Yes,
    No,
    /// Nothing was reached at all, which may be the tablet's own doing.
    Unsure,
}

fn join(base: &str, next: &str) -> Option<String> {
    reqwest::Url::parse(base).ok()?.join(next).ok().map(String::from)
}

/// Follows a channel to its pictures: the list, the list inside it, and the first piece of film.
pub async fn works(net: &Net, w: &Way) -> Works {
    let mut headers = w.headers.clone();
    if !headers.iter().any(|h| h.0.eq_ignore_ascii_case("user-agent")) {
        headers.extend(plain_agent());
    }
    let mut url = w.url.clone();
    for step in 0..4 {
        let a = match net.peek(&url, &headers, 256 << 10, Duration::from_secs(9)).await {
            Ok(a) => a,
            Err((_, reached)) => return if reached || step > 0 { Works::No } else { Works::Unsure },
        };
        if a.status != 200 && a.status != 206 {
            return Works::No;
        }
        if !a.body.starts_with(b"#EXTM3U") && !a.body.starts_with(b"\xef\xbb\xbf#EXTM3U") {
            // Film, unless it is a page that says sorry.
            let head = String::from_utf8_lossy(&a.body[..a.body.len().min(400)]).to_lowercase();
            let page = head.contains("<html") || head.contains("<!doctype") || head.trim_start().starts_with('{');
            return if a.body.len() > 188 && !page { Works::Yes } else { Works::No };
        }
        let text = String::from_utf8_lossy(&a.body).into_owned();
        // The newest piece is the one a player would ask for; in a list of lists, the first.
        let inner = text.contains("#EXT-X-STREAM-INF");
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
        let Some(next) = (if inner { lines.next() } else { lines.next_back() }).and_then(|n| join(&a.address, n)) else { return Works::No };
        url = next;
    }
    Works::No
}

// ---------------------------------------------------------------- what the owner has

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Sources, favourites and the channels watched last. It holds accounts, and never leaves the app's folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    pub sources: Vec<Source>,
    pub favourites: Vec<Channel>,
    pub recent: Vec<Channel>,
}

impl Default for Book {
    fn default() -> Self {
        Book { sources: ready(), favourites: Vec::new(), recent: Vec::new() }
    }
}

impl Book {
    pub fn load(dir: &Path) -> Book {
        std::fs::read(dir.join("live.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) {
        let _ = write_whole(&dir.join("live.json"), &serde_json::to_vec(self).unwrap_or_default());
    }

    pub fn source(&self, id: &str) -> Option<&Source> {
        self.sources.iter().find(|s| s.id == id)
    }

    pub fn is_favourite(&self, c: &Channel) -> bool {
        self.favourites.iter().any(|f| f.key() == c.key())
    }

    pub fn flip_favourite(&mut self, c: &Channel) -> bool {
        let had = self.is_favourite(c);
        if had { self.favourites.retain(|f| f.key() != c.key()) } else { self.favourites.push(c.clone()) }
        !had
    }

    pub fn watched(&mut self, c: &Channel) {
        self.recent.retain(|r| r.key() != c.key());
        self.recent.insert(0, c.clone());
        self.recent.truncate(RECENT);
    }

    /// Addresses change; what is kept follows the list it came from.
    pub fn renew(&mut self, list: &[Channel]) -> bool {
        let mut changed = false;
        for k in self.favourites.iter_mut().chain(&mut self.recent) {
            if let Some(n) = list.iter().find(|c| c.source == k.source && c.key() == k.key() && *c != k) {
                *k = n.clone();
                changed = true;
            }
        }
        changed
    }
}

/// Which channels were seen to play, and when.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Seen(HashMap<String, (bool, u64, usize)>);

impl Seen {
    pub fn load(dir: &Path) -> Seen {
        let mut s: Seen = std::fs::read(dir.join("live-seen.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let now = now();
        s.0.retain(|_, v| now.saturating_sub(v.1) < if v.0 { TRUSTED } else { LEFT_ALONE });
        s
    }

    pub fn save(&self, dir: &Path) {
        let _ = write_whole(&dir.join("live-seen.json"), &serde_json::to_vec(self).unwrap_or_default());
    }

    pub fn note(&mut self, c: &Channel, plays: bool, way: usize) {
        self.0.insert(c.key(), (plays, now(), way));
    }

    /// Whether it plays, if that is known.
    pub fn of(&self, c: &Channel) -> Option<bool> {
        self.0.get(&c.key()).map(|v| v.0)
    }

    pub fn way(&self, c: &Channel) -> usize {
        self.0.get(&c.key()).filter(|v| v.0).map_or(0, |v| v.2).min(c.ways.len().saturating_sub(1))
    }
}

/// The choices under a source: its countries or its kinds of channel, the fullest first.
pub fn groups(list: &[Channel], by_country: bool, home: &str) -> Vec<(String, String)> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for c in list {
        if by_country {
            if country(&c.country).is_some() {
                *count.entry(&c.country).or_default() += 1;
            }
        } else {
            for g in &c.groups {
                *count.entry(category(g)).or_default() += 1;
            }
        }
    }
    let mut out: Vec<(&str, usize)> = count.into_iter().collect();
    // The owner's own country comes first, then its neighbours in language, then by size.
    const NEAR: &[&str] = &["sa", "ae", "kw", "qa", "bh", "om", "eg", "jo", "lb", "iq", "sy", "ps", "ye", "ma", "dz", "tn", "ly", "sd"];
    out.sort_by_key(|(g, n)| {
        let near = if by_country { NEAR.iter().position(|c| c == g).unwrap_or(NEAR.len()) } else { 0 };
        (by_country && *g != home, near, std::cmp::Reverse(*n), g.to_string())
    });
    out.into_iter().map(|(g, _)| (g.to_string(), if by_country { country(g).unwrap_or(g) } else { category(g) }.to_string())).collect()
}

pub fn in_group(c: &Channel, by_country: bool, group: &str) -> bool {
    group.is_empty() || if by_country { c.country == group } else { c.groups.iter().any(|g| category(g) == group) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready_list() -> Source {
        ready().remove(0)
    }

    const LIST: &str = r#"#EXTM3U x-tvg-url="https://x/a,b.xml"
#EXTINF:-1 tvg-id="AlEkhbariya.sa@SD" tvg-logo="https://x/e.png" group-title="News;General",Al Ekhbariya (1080p) [Not 24/7]
https://a/one.m3u8
#EXTINF:-1 tvg-id="AlEkhbariya.sa@SD" tvg-logo="https://x/e.png" group-title="News",Al Ekhbariya (360p)
#EXTVLCOPT:http-referrer=https://site/
#EXTVLCOPT:http-user-agent=Box, one
https://a/two.m3u8
#EXTINF:-1 tvg-id="Shut.sa",Shut [Geo-blocked]
https://a/shut.m3u8
#EXTINF:-1 tvg-country="GB" group-title="Kids, and more",Tiny (Junior), HD
http://b:80/t.ts|User-Agent=X&Referer=Y
#EXTINF:-1,Page
https://www.youtube.com/watch?v=1
#EXTINF:-1,Socket
rtmp://c/live
"#;

    #[test]
    fn a_list_is_read_as_it_is_written() {
        let l = parse_m3u(LIST, &ready_list());
        assert_eq!(l.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Al Ekhbariya", "Tiny (Junior), HD"]);
        let e = &l[0];
        assert_eq!((e.known.as_str(), e.country.as_str(), e.shown(), e.ways.len()), ("AlEkhbariya.sa", "sa", "الإخبارية", 2));
        assert_eq!(e.ways[1].headers, [("Referer".to_string(), "https://site/".to_string()), ("User-Agent".into(), "Box, one".into())]);
        assert_eq!(e.group_line(), "أخبار");
        assert!(e.fits("الاخباريه") && e.fits("al ekh") && !e.fits("tiny"));
        let t = &l[1];
        assert_eq!((t.country.as_str(), t.groups[0].as_str(), t.ways[0].url.as_str(), t.ways[0].headers.len()), ("uk", "Kids, and more", "http://b:80/t.ts", 2));
        // The owner's own list keeps what a ready one leaves out.
        assert_eq!(parse_m3u(LIST, &Source { id: "own:1".into(), ..Default::default() }).len(), 4);
        let g = groups(&l, false, "sa");
        assert_eq!(g.iter().map(|g| g.1.as_str()).collect::<std::collections::HashSet<_>>(), ["أخبار", "عامة", "Kids, and more"].into());
        assert_eq!(groups(&l, true, "sa")[0].1, "السعودية");
        assert!(in_group(e, false, "أخبار") && in_group(e, true, "sa") && !in_group(e, true, "uk"));
    }

    #[test]
    fn a_pasted_address_leads_to_the_server() {
        for (from, to) in [
            ("host.tv:8080", "http://host.tv:8080"),
            ("http://host.tv:8080/get.php?username=a&password=b", "http://host.tv:8080"),
            ("http://host.tv/c/", "http://host.tv"),
            ("https://host.tv/stalker_portal/c/", "https://host.tv/stalker_portal"),
            (" http://host.tv/ ", "http://host.tv"),
        ] {
            assert_eq!(server_of(from), to);
        }
    }

    #[test]
    fn what_is_kept_follows_its_list() {
        let l = parse_m3u(LIST, &ready_list());
        let mut b = Book::default();
        assert!(b.flip_favourite(&l[0]) && b.is_favourite(&l[0]));
        b.watched(&l[1]);
        b.watched(&l[0]);
        b.watched(&l[1]);
        assert_eq!(b.recent.len(), 2);
        let mut newer = l.clone();
        newer[0].ways.remove(0);
        assert!(b.renew(&newer) && !b.renew(&newer));
        assert_eq!(b.favourites[0].ways.len(), 1);
        let mut s = Seen::default();
        s.note(&l[0], true, 1);
        assert_eq!((s.of(&l[0]), s.way(&l[0]), s.of(&l[1])), (Some(true), 1, None));
        assert!(!b.flip_favourite(&l[0]) && b.favourites.is_empty());
    }

    /// Small servers of our own: a list of lists, an account, and doors that are shut.
    #[tokio::test]
    async fn channels_are_followed_to_their_pictures() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = l.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = s.read(&mut buf).await.unwrap();
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
                    let film = "F".repeat(2000);
                    let (code, body) = match path.as_str() {
                        "/good.m3u8" => (200, "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nin/low.m3u8\n".to_string()),
                        "/in/low.m3u8" => (200, "#EXTM3U\n#EXTINF:4,\nold.ts\n#EXTINF:4,\nnew.ts\n".into()),
                        "/in/new.ts" => (200, film),
                        "/hollow.m3u8" => (200, "#EXTM3U\n#EXTINF:4,\ngone.ts\n".into()),
                        "/sorry" => (200, format!("<!DOCTYPE html><html>{film}</html>")),
                        p if p.starts_with("/player_api.php") && !p.contains("password=right") => (200, r#"{"user_info":{"auth":0}}"#.into()),
                        p if p.contains("get_live_categories") => (200, r#"[{"category_id":"7","category_name":"SPORT"}]"#.into()),
                        p if p.contains("get_live_streams") => (200, r#"[{"stream_id":12,"name":"One","stream_icon":"","category_id":"7"},{"name":"no id"}]"#.into()),
                        p if p.contains("get_short_epg") => (200, r#"{"epg_listings":[{"title":"2YXYqNin2LHYp9ip","start_timestamp":"100","stop_timestamp":200}]}"#.into()),
                        p if p.starts_with("/player_api.php") => (200, r#"{"user_info":{"auth":1,"status":"Active"}}"#.into()),
                        p if p.contains("handshake") => (200, r#"{"js":{"token":"T"}}"#.into()),
                        p if p.contains("get_profile") && req.contains("Bearer T") && req.contains("mac=00%3A1A") => (200, r#"{"js":{"id":5}}"#.into()),
                        p if p.contains("get_genres") => (200, r#"{"js":[{"id":"3","title":"News"}]}"#.into()),
                        p if p.contains("get_all_channels") => (200, r#"{"js":{"data":[{"id":"9","name":"Nine","cmd":"ffmpeg http://localhost/ch/9","tv_genre_id":"3","logo":"9.png"}]}}"#.into()),
                        p if p.contains("create_link") && p.contains("ch%2F9") => (200, r#"{"js":{"cmd":"ffmpeg http://real/9.ts?t=1"}}"#.into()),
                        _ => (404, String::new()),
                    };
                    let _ = s.write_all(format!("HTTP/1.1 {code} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
                });
            }
        });
        let net = Net::new().unwrap();
        for (path, works_out) in [("good.m3u8", Works::Yes), ("hollow.m3u8", Works::No), ("sorry", Works::No), ("nothing", Works::No), ("in/new.ts", Works::Yes)] {
            assert_eq!(works(&net, &Way { url: format!("http://{at}/{path}"), headers: vec![] }).await, works_out, "{path}");
        }
        assert_eq!(works(&net, &Way { url: "http://127.0.0.1:1/x".into(), headers: vec![] }).await, Works::Unsure);

        let mut x = Source { id: "own:1".into(), kind: Kind::Xtream, address: format!("{at}/get.php"), user: "me".into(), secret: "right".into(), ..Default::default() };
        let list = channels(&net, &x).await.unwrap().0;
        assert_eq!((list.len(), list[0].group_line().as_str(), list[0].ways[0].url.as_str()), (1, "رياضة", format!("http://{at}/live/me/right/12.ts").as_str()));
        assert_eq!(guide(&net, &x, &list[0]).await, [Programme { name: "مباراة".into(), from: 100, to: 200 }]);
        x.secret = "wrong".into();
        assert_eq!(channels(&net, &x).await, Err("رُفضت بيانات الدخول".into()));

        let s = Source { id: "own:2".into(), kind: Kind::Stalker, address: format!("http://{at}/c/"), user: "00:1a:79:00:00:01".into(), ..Default::default() };
        let list = channels(&net, &s).await.unwrap().0;
        assert_eq!((list[0].group_line().as_str(), list[0].logo.as_str()), ("أخبار", format!("http://{at}/misc/logos/320/9.png").as_str()));
        assert_eq!(address(&net, Some(&s), &list[0].ways[0]).await.unwrap().url, "http://real/9.ts?t=1");
    }
}
