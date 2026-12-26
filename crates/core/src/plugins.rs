//! «البلوقنز»: the scrapers of Nuvio. Each is a small program that looks for a work on some site; it runs here
//! shut away from everything but the network, for a minute at most.

use crate::cache::DiskCache;
use crate::net::Net;
use crate::streams::{describe, Stream};
use aes::cipher::{block_padding::{NoPadding, Pkcs7}, BlockDecryptMut, BlockEncryptMut, KeyInit, KeyIvInit, StreamCipher};
use hmac::Mac;
use rquickjs::{CatchResultExt, Context, Function, Runtime};
use scraper::{ElementRef, Html, Selector};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

const AROUND: &str = include_str!("scrapers.js");
const PATIENCE: Duration = Duration::from_secs(60);
const MEMORY: usize = 96 << 20;
/// Programs that run at the same time.
pub const TOGETHER: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scraper {
    pub id: String,
    pub name: String,
    pub about: String,
    pub version: String,
    pub file: String,
    pub films: bool,
    pub series: bool,
    pub on: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shop {
    /// The address of its list.
    pub url: String,
    pub name: String,
    pub about: String,
    pub scrapers: Vec<Scraper>,
}

/// The address of a list, however it was written.
pub fn address(said: &str) -> Option<String> {
    let s = said.trim();
    let s = s.strip_prefix("nuvio://").or_else(|| s.strip_prefix("stremio://")).map(|r| format!("https://{r}")).unwrap_or_else(|| s.to_string());
    let s = s.split('#').next()?.trim_end_matches('/').to_string();
    if !(s.starts_with("https://") || s.starts_with("http://")) || s.contains(char::is_whitespace) {
        return None;
    }
    // The page of a repository is not its files.
    let s = match s.strip_prefix("https://github.com/") {
        Some(r) => {
            let p: Vec<&str> = r.split('/').collect();
            match p[..] {
                [who, what] => format!("https://raw.githubusercontent.com/{who}/{what}/HEAD"),
                [who, what, "tree" | "blob", ref rest @ ..] => format!("https://raw.githubusercontent.com/{who}/{what}/{}", rest.join("/")),
                _ => return None,
            }
        }
        None => s,
    };
    Some(if s.split('?').next()?.ends_with(".json") { s } else { format!("{s}/manifest.json") })
}

pub fn read(url: &str, body: &str) -> Result<Shop, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| "الرابط لا يفتح قائمة بلوقنز".to_string())?;
    let word = |v: &Value, k: &str| crate::model::text(v, k).unwrap_or_default();
    let scrapers: Vec<Scraper> = v
        .get("scrapers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let (id, file) = (word(s, "id"), word(s, "filename"));
            if id.is_empty() || file.is_empty() {
                return None;
            }
            let places = |k: &str| -> Option<Vec<String>> { Some(s.get(k)?.as_array()?.iter().filter_map(|x| x.as_str().map(str::to_lowercase)).collect()) };
            if places("supportedPlatforms").is_some_and(|p| !p.is_empty() && !p.contains(&"android".to_string())) || places("disabledPlatforms").is_some_and(|p| p.contains(&"android".to_string())) {
                return None;
            }
            let kinds = places("supportedTypes").unwrap_or(vec!["movie".into(), "tv".into()]);
            let has = |k: &[&str]| kinds.iter().any(|x| k.contains(&x.as_str()));
            Some(Scraper { id, file, name: word(s, "name"), about: word(s, "description"), version: word(s, "version"), films: has(&["movie"]), series: has(&["tv", "series", "show", "other"]), on: s.get("enabled").and_then(Value::as_bool).unwrap_or(true) })
        })
        .collect();
    if scrapers.is_empty() {
        return Err("لا يوجد في هذا الرابط بلوقنز تعمل على أندرويد".into());
    }
    Ok(Shop { url: url.into(), name: Some(word(&v, "name")).filter(|n| !n.is_empty()).unwrap_or("بلوقنز".into()), about: word(&v, "description"), scrapers })
}

/// A newer list, with what the owner had switched on or off.
pub fn renewed(old: &Shop, mut new: Shop) -> Shop {
    for s in &mut new.scrapers {
        if let Some(o) = old.scrapers.iter().find(|o| o.id == s.id) {
            s.on = o.on;
        }
    }
    new
}

/// The program itself: kept, and asked for again when its version changes.
pub async fn program(net: &Net, disk: &DiskCache, shop: &Shop, s: &Scraper) -> Result<String, String> {
    let base = shop.url.rsplit_once('/').map_or(shop.url.as_str(), |b| b.0);
    let url = if s.file.starts_with("http") { s.file.clone() } else { format!("{base}/{}", s.file.trim_start_matches("./").trim_start_matches('/')) };
    let key = format!("scraper:{url}:{}", s.version);
    if let Some(b) = disk.get_newer(&key, Duration::from_secs(24 * 3600)).and_then(|b| String::from_utf8(b).ok()) {
        return Ok(b);
    }
    match net.text(&url).await {
        Ok(b) => {
            disk.put(&key, b.as_bytes());
            Ok(b)
        }
        Err(e) => disk.get(&key).and_then(|b| String::from_utf8(b).ok()).ok_or(e),
    }
}

/// What a program is asked for.
#[derive(Clone, Debug, Default)]
pub struct Wish {
    pub film: u64,
    pub series: bool,
    pub place: Option<(i32, i32)>,
    pub key: String,
}

// ---------------------------------------------------------------- the world of a program

enum Back {
    Fetched(u32, String),
    Slept(u32),
}

/// Runs one program to its answer. It takes a thread of its own while it runs.
pub async fn run(program: String, s: Scraper, w: Wish) -> Result<Vec<Stream>, String> {
    let hands = tokio::runtime::Handle::current();
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("scraper".into())
        // Some of them come packed in a way that goes very deep.
        .stack_size(8 << 20)
        .spawn(move || {
            let _ = tx.send(live(&hands, &program, &s.id, &w).map(|a| understand(&s, &a)));
        })
        .map_err(|e| e.to_string())?;
    rx.await.unwrap_or(Err("توقف قبل أن يجيب".into()))
}

fn live(hands: &tokio::runtime::Handle, program: &str, id: &str, w: &Wish) -> Result<Value, String> {
    let until = Instant::now() + PATIENCE;
    let rt = Runtime::new().map_err(|e| e.to_string())?;
    rt.set_memory_limit(MEMORY);
    rt.set_max_stack_size(4 << 20);
    rt.set_interrupt_handler(Some(Box::new(move || Instant::now() > until)));
    let ctx = Context::full(&rt).map_err(|e| e.to_string())?;
    let (tx, rx) = std::sync::mpsc::channel::<Back>();
    let answer: Rc<RefCell<Option<String>>> = Default::default();
    let pages: Rc<RefCell<Pages>> = Default::default();
    ctx.with(|c| -> rquickjs::Result<()> {
        let g = c.globals();
        macro_rules! give {
            ($name:literal, $f:expr) => {
                g.set($name, Function::new(c.clone(), $f)?)?
            };
        }
        let (h, t) = (hands.clone(), tx.clone());
        give!("__host_fetch", move |n: u32, url: String, how: String, headers: String, kind: String, body: String, follow: bool| {
            let t = t.clone();
            h.spawn(async move {
                let _ = t.send(Back::Fetched(n, fetch(&url, &how, &headers, &kind, &body, follow).await));
            });
        });
        let (h, t) = (hands.clone(), tx.clone());
        give!("__host_sleep", move |n: u32, ms: f64| {
            let t = t.clone();
            h.spawn(async move {
                tokio::time::sleep(Duration::from_millis(ms.clamp(0.0, 60_000.0) as u64)).await;
                let _ = t.send(Back::Slept(n));
            });
        });
        let a = answer.clone();
        give!("__capture_result", move |s: String| { a.borrow_mut().get_or_insert(s); });
        let me = id.to_string();
        give!("__get_scraper_id", move || me.clone());
        give!("__get_scraper_settings", || "{}".to_string());
        let key = w.key.clone();
        give!("__get_tmdb_api_key", move || key.clone());
        give!("__host_say", |s: String| log::debug!("scraper: {s}"));
        give!("__parse_url", |u: String| parse_url(&u));
        give!("__crypto_get_random_values_hex", |n: u32| {
            let mut b = vec![0u8; n.min(65_536) as usize];
            let _ = getrandom::fill(&mut b);
            hex(&b)
        });
        give!("__crypto_digest_hex_raw", |a: String, d: String| hex(&digest(&a, &unhex(&d))));
        give!("__crypto_hmac_hex_raw", |a: String, k: String, d: String| hex(&keyed(&a, &unhex(&k), &unhex(&d))));
        give!("__crypto_pbkdf2_hex", |p: String, s: String, turns: u32, bits: u32, a: String| hex(&stretched(&a, &unhex(&p), &unhex(&s), turns, bits as usize / 8)));
        give!("__crypto_aes_encrypt_hex", |m: String, k: String, iv: String, d: String| hex(&aes_of(true, &m, &unhex(&k), &unhex(&iv), unhex(&d)).unwrap_or_default()));
        give!("__crypto_aes_decrypt_hex", |m: String, k: String, iv: String, d: String| hex(&aes_of(false, &m, &unhex(&k), &unhex(&iv), unhex(&d)).unwrap_or_default()));
        give!("__crypto_utf8_to_hex", |s: String| hex(s.as_bytes()));
        give!("__crypto_hex_to_utf8", |s: String| String::from_utf8_lossy(&unhex(&s)).into_owned());
        let p = pages.clone();
        give!("__cheerio_load", move |html: String| p.borrow_mut().open(&html));
        let p = pages.clone();
        give!("__cheerio_select", move |d: String, s: String| p.borrow_mut().select(&d, None, &s));
        let p = pages.clone();
        give!("__cheerio_find", move |d: String, e: String, s: String| p.borrow_mut().select(&d, Some(&e), &s));
        let p = pages.clone();
        give!("__cheerio_text", move |_d: String, all: String| p.borrow().text(&all));
        let p = pages.clone();
        give!("__cheerio_html", move |d: String, e: String| p.borrow().html(&d, &e));
        let p = pages.clone();
        give!("__cheerio_inner_html", move |d: String, e: String| p.borrow().html(&d, &e));
        let p = pages.clone();
        give!("__cheerio_attr", move |_d: String, e: String, k: String| p.borrow().attr(&e, &k));
        let p = pages.clone();
        give!("__cheerio_next", move |_d: String, e: String| p.borrow_mut().beside(&e, true));
        let p = pages.clone();
        give!("__cheerio_prev", move |_d: String, e: String| p.borrow_mut().beside(&e, false));
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    let start = r#"
        var __asked = {}, __turn = 0;
        function __later(begin) { return new Promise(function(ok) { var n = ++__turn; __asked[n] = ok; begin(n); }); }
        globalThis.__native_fetch = function(u, m, h, k, b, f) { return __later(function(n) { __host_fetch(n, String(u), String(m), String(h), String(k), String(b), !!f); }); };
        globalThis.__plugin_sleep = function(ms) { return __later(function(n) { __host_sleep(n, Number(ms) || 0); }); };
        globalThis.__settle = function(n, v) { var ok = __asked[n]; delete __asked[n]; if (ok) ok(v); };
        var __said = function() { __host_say(Array.prototype.map.call(arguments, function(a) { try { return String(a && a.message || a); } catch (e) { return '?'; } }).join(' ').slice(0, 400)); };
        globalThis.console = { log: __said, error: __said, warn: __said, info: __said, debug: __said };
    "#;
    let call = json!([w.film.to_string(), if w.series { "tv" } else { "movie" }, w.place.map(|p| p.0), w.place.map(|p| p.1)]);
    let ask = format!(
        r#"(async function() {{
            try {{
                var a = {call}, get = module.exports.getStreams || globalThis.getStreams;
                if (!get) {{ __capture_result(JSON.stringify({{ error: 'getStreams' }})); return; }}
                var r = await get(a[0], a[1], a[2] === null ? undefined : a[2], a[3] === null ? undefined : a[3]);
                __capture_result(JSON.stringify(r || []));
            }} catch (e) {{ __capture_result(JSON.stringify({{ error: String(e && e.message || e) }})); }}
        }})();"#
    );
    let whole = format!("var module = {{ exports: {{}} }}; var exports = module.exports;\n(function() {{\n{program}\n}})();");
    ctx.with(|c| {
        for part in [start, AROUND, &whole, &ask] {
            c.eval::<(), _>(part).catch(&c).map_err(|e| e.to_string().chars().take(300).collect::<String>())?;
        }
        Ok::<(), String>(())
    })?;
    loop {
        while rt.is_job_pending() {
            // A job that fails says so by itself; the others go on.
            if rt.execute_pending_job().is_err() && Instant::now() > until {
                return Err("تجاوز الوقت المحدد".into());
            }
            if answer.borrow().is_some() {
                break;
            }
        }
        if let Some(a) = answer.borrow_mut().take() {
            let v: Value = serde_json::from_str(&a).map_err(|e| e.to_string())?;
            return match v.get("error").and_then(Value::as_str) {
                Some(e) => Err(e.chars().take(200).collect()),
                None => Ok(v),
            };
        }
        let left = until.saturating_duration_since(Instant::now());
        let (n, v) = match rx.recv_timeout(left) {
            Ok(Back::Fetched(n, v)) => (n, Some(v)),
            Ok(Back::Slept(n)) => (n, None),
            Err(_) => return Err("تجاوز الوقت المحدد".into()),
        };
        ctx.with(|c| -> rquickjs::Result<()> { c.globals().get::<_, Function>("__settle")?.call((n, v)) }).map_err(|e| e.to_string())?;
    }
}

fn clients() -> &'static [reqwest::Client; 2] {
    static ALL: std::sync::OnceLock<[reqwest::Client; 2]> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        [reqwest::redirect::Policy::none(), reqwest::redirect::Policy::limited(10)].map(|p| reqwest::Client::builder().redirect(p).connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(30)).build().unwrap_or_default())
    })
}

/// Nothing at home may be asked by a program from outside.
fn abroad(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else { return false };
    let host = u.host_str().unwrap_or_default().trim_matches(['[', ']']).to_lowercase();
    let own = match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(a)) => a.is_loopback() || a.is_private() || a.is_link_local() || a.is_unspecified(),
        Ok(std::net::IpAddr::V6(a)) => a.is_loopback() || a.is_unspecified() || (a.segments()[0] & 0xfe00) == 0xfc00 || (a.segments()[0] & 0xffc0) == 0xfe80,
        Err(_) => host == "localhost" || host.ends_with(".local") || host.ends_with(".localhost"),
    };
    matches!(u.scheme(), "http" | "https") && (!own || cfg!(test))
}

async fn fetch(url: &str, how: &str, headers: &str, kind: &str, body: &str, follow: bool) -> String {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let lost = |why: String| json!({ "ok": false, "status": 0, "statusText": why, "url": url, "body": "", "bodyBase64": "", "headers": {} }).to_string();
    if !abroad(url) {
        return lost("not allowed".into());
    }
    let Ok(how) = reqwest::Method::from_bytes(how.as_bytes()) else { return lost("method".into()) };
    let mut r = clients()[usize::from(follow)].request(how, url);
    let heads: Value = serde_json::from_str(headers).unwrap_or(Value::Null);
    let mut named = false;
    for (k, v) in heads.as_object().into_iter().flatten() {
        // These follow from the call itself.
        if ["host", "content-length", "accept-encoding", "connection"].contains(&k.to_lowercase().as_str()) {
            continue;
        }
        named |= k.eq_ignore_ascii_case("user-agent");
        r = r.header(k, v.as_str().unwrap_or_default());
    }
    if !named {
        r = r.header("user-agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0 Safari/537.36");
    }
    r = match kind {
        "text" => r.body(body.to_string()),
        "base64" => r.body(b64.decode(body).unwrap_or_default()),
        _ => r,
    };
    let mut a = match r.send().await {
        Ok(a) => a,
        Err(e) => return lost(e.without_url().to_string()),
    };
    let (status, at) = (a.status(), a.url().to_string());
    let mut heads = serde_json::Map::new();
    for (k, v) in a.headers() {
        let v = String::from_utf8_lossy(v.as_bytes()).into_owned();
        let old = heads.get(k.as_str()).and_then(Value::as_str).map(|o| format!("{o}, {v}"));
        heads.insert(k.to_string(), json!(old.unwrap_or(v)));
    }
    let mut out = Vec::new();
    while let Ok(Some(part)) = a.chunk().await {
        out.extend_from_slice(&part);
        if out.len() > 8 << 20 {
            break;
        }
    }
    json!({ "ok": status.is_success(), "status": status.as_u16(), "statusText": status.canonical_reason().unwrap_or(""), "url": at, "body": String::from_utf8_lossy(&out), "bodyBase64": b64.encode(&out), "headers": heads }).to_string()
}

fn parse_url(u: &str) -> String {
    let p = reqwest::Url::parse(u).ok();
    let part = |f: &dyn Fn(&reqwest::Url) -> String| p.as_ref().map(f).unwrap_or_default();
    let host = part(&|p| p.host_str().unwrap_or("").into());
    let port = part(&|p| p.port().map(|n| n.to_string()).unwrap_or_default());
    json!({
        "protocol": part(&|p| format!("{}:", p.scheme())), "host": if port.is_empty() { host.clone() } else { format!("{host}:{port}") }, "hostname": host, "port": port,
        "pathname": p.as_ref().map_or("/".into(), |p| p.path().to_string()), "search": part(&|p| p.query().map(|q| format!("?{q}")).unwrap_or_default()), "hash": part(&|p| p.fragment().map(|f| format!("#{f}")).unwrap_or_default()),
    })
    .to_string()
}

// ---------------------------------------------------------------- secrets

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    s.as_bytes().chunks_exact(2).filter_map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok()).collect()
}

/// «SHA-256», «sha256» and «SHA256» are one.
fn sort_of(a: &str) -> String {
    a.to_uppercase().replace(['-', '_'], "")
}

fn digest(a: &str, d: &[u8]) -> Vec<u8> {
    use sha2::Digest;
    match sort_of(a).as_str() {
        "MD5" => md5::Md5::digest(d).to_vec(),
        "SHA1" => sha1::Sha1::digest(d).to_vec(),
        "SHA384" => sha2::Sha384::digest(d).to_vec(),
        "SHA512" => sha2::Sha512::digest(d).to_vec(),
        _ => sha2::Sha256::digest(d).to_vec(),
    }
}

fn keyed(a: &str, k: &[u8], d: &[u8]) -> Vec<u8> {
    fn of<M: Mac + hmac::digest::KeyInit>(k: &[u8], d: &[u8]) -> Vec<u8> {
        <M as Mac>::new_from_slice(k).map(|m| m.chain_update(d).finalize().into_bytes().to_vec()).unwrap_or_default()
    }
    match sort_of(a).as_str() {
        "MD5" => of::<hmac::Hmac<md5::Md5>>(k, d),
        "SHA1" => of::<hmac::Hmac<sha1::Sha1>>(k, d),
        "SHA384" => of::<hmac::Hmac<sha2::Sha384>>(k, d),
        "SHA512" => of::<hmac::Hmac<sha2::Sha512>>(k, d),
        _ => of::<hmac::Hmac<sha2::Sha256>>(k, d),
    }
}

fn stretched(a: &str, p: &[u8], s: &[u8], turns: u32, size: usize) -> Vec<u8> {
    let mut out = vec![0u8; size.min(1024)];
    let turns = turns.clamp(1, 2_000_000);
    match sort_of(a).as_str() {
        "MD5" => pbkdf2::pbkdf2_hmac::<md5::Md5>(p, s, turns, &mut out),
        "SHA1" => pbkdf2::pbkdf2_hmac::<sha1::Sha1>(p, s, turns, &mut out),
        "SHA384" => pbkdf2::pbkdf2_hmac::<sha2::Sha384>(p, s, turns, &mut out),
        "SHA512" => pbkdf2::pbkdf2_hmac::<sha2::Sha512>(p, s, turns, &mut out),
        _ => pbkdf2::pbkdf2_hmac::<sha2::Sha256>(p, s, turns, &mut out),
    }
    out
}

fn aes_of(lock: bool, mode: &str, k: &[u8], iv: &[u8], d: Vec<u8>) -> Option<Vec<u8>> {
    macro_rules! with {
        ($c:ty, $g:ty) => {
            with_aes::<$c, $g>(lock, mode, k, iv, d)
        };
    }
    match k.len() {
        16 => with!(aes::Aes128, aes_gcm::AesGcm<aes::Aes128, aes::cipher::consts::U12>),
        24 => with!(aes::Aes192, aes_gcm::AesGcm<aes::Aes192, aes::cipher::consts::U12>),
        32 => with!(aes::Aes256, aes_gcm::AesGcm<aes::Aes256, aes::cipher::consts::U12>),
        _ => None,
    }
}

fn with_aes<C, G>(lock: bool, mode: &str, k: &[u8], iv: &[u8], mut d: Vec<u8>) -> Option<Vec<u8>>
where
    C: aes::cipher::BlockCipher + aes::cipher::BlockEncrypt + aes::cipher::BlockDecrypt + KeyInit + aes::cipher::BlockSizeUser<BlockSize = aes::cipher::consts::U16> + Clone + aes::cipher::BlockEncryptMut + aes::cipher::BlockDecryptMut,
    G: KeyInit + aes_gcm::aead::Aead<NonceSize = aes::cipher::consts::U12>,
{
    let mode = mode.to_uppercase();
    let bare = mode.contains("NOPADDING");
    if mode.contains("GCM") {
        let g = <G as KeyInit>::new_from_slice(k).ok()?;
        let nonce = aes_gcm::aead::generic_array::GenericArray::from_slice(iv.get(..12).filter(|_| iv.len() == 12)?);
        return if lock { g.encrypt(nonce, d.as_slice()) } else { g.decrypt(nonce, d.as_slice()) }.ok();
    }
    if mode.contains("CTR") {
        ctr::Ctr128BE::<C>::new_from_slices(k, iv).ok()?.apply_keystream(&mut d);
        return Some(d);
    }
    if mode.contains("ECB") {
        return match (lock, bare) {
            (true, false) => Some(ecb::Encryptor::<C>::new_from_slice(k).ok()?.encrypt_padded_vec_mut::<Pkcs7>(&d)),
            (true, true) => Some(ecb::Encryptor::<C>::new_from_slice(k).ok()?.encrypt_padded_vec_mut::<NoPadding>(&d)),
            (false, false) => ecb::Decryptor::<C>::new_from_slice(k).ok()?.decrypt_padded_vec_mut::<Pkcs7>(&d).ok(),
            (false, true) => ecb::Decryptor::<C>::new_from_slice(k).ok()?.decrypt_padded_vec_mut::<NoPadding>(&d).ok(),
        };
    }
    match (lock, bare) {
        (true, false) => Some(cbc::Encryptor::<C>::new_from_slices(k, iv).ok()?.encrypt_padded_vec_mut::<Pkcs7>(&d)),
        (true, true) => (d.len() % 16 == 0).then(|| cbc::Encryptor::<C>::new_from_slices(k, iv).ok().map(|c| c.encrypt_padded_vec_mut::<NoPadding>(&d)))?,
        (false, false) => cbc::Decryptor::<C>::new_from_slices(k, iv).ok()?.decrypt_padded_vec_mut::<Pkcs7>(&d).ok(),
        (false, true) => cbc::Decryptor::<C>::new_from_slices(k, iv).ok()?.decrypt_padded_vec_mut::<NoPadding>(&d).ok(),
    }
}

// ---------------------------------------------------------------- pages

/// The pages a program has opened, and the parts of them it has picked.
#[derive(Default)]
struct Pages {
    open: Vec<(String, Html)>,
    parts: HashMap<String, (usize, ego_tree::NodeId)>,
    number: usize,
    /// Pages that were put away before these.
    gone: usize,
}

/// A selector with the few words of jQuery that the standard has not: what comes before one, the word, what comes after.
fn split(s: &str) -> Option<(String, &'static str, String, String)> {
    const WORDS: [&str; 5] = [":contains(", ":first", ":last", ":eq(", ":icontains("];
    let (at, w) = WORDS.iter().filter_map(|w| {
        let at = s.find(w)?;
        // «:first-child» is of the standard.
        (!s[at + w.len()..].starts_with('-')).then_some((at, *w))
    }).min()?;
    let rest = &s[at + w.len()..];
    let (inner, after) = if w.ends_with('(') { rest.split_once(')')? } else { ("", rest) };
    Some((s[..at].into(), w, inner.trim().trim_matches(['"', '\'']).into(), after.into()))
}

fn pick<'a>(root: ElementRef<'a>, s: &str) -> Vec<ElementRef<'a>> {
    // Each of several choices is taken by itself when one of them has such a word.
    if split(s).is_some() && s.contains(',') && !s[..s.find(',').unwrap_or(0)].contains('(') {
        return s.split(',').flat_map(|s| pick(root, s.trim())).collect();
    }
    if let Some((before, w, inner, after)) = split(s) {
        let base = pick(root, if before.trim().is_empty() { "*" } else { before.trim() });
        let low = inner.to_lowercase();
        let kept: Vec<ElementRef> = match w {
            ":first" => base.into_iter().take(1).collect(),
            ":last" => base.last().copied().into_iter().collect(),
            ":eq(" => inner.parse().ok().and_then(|n: usize| base.get(n).copied()).into_iter().collect(),
            _ => base.into_iter().filter(|e| e.text().collect::<String>().to_lowercase().contains(&low)).collect(),
        };
        let after = after.trim();
        return if after.is_empty() { kept } else { kept.into_iter().flat_map(|e| pick(e, after.trim_start_matches('>').trim())).collect() };
    }
    Selector::parse(s).map(|x| root.select(&x).collect()).unwrap_or_default()
}

impl Pages {
    fn open(&mut self, html: &str) -> String {
        self.number += 1;
        let id = format!("p{}", self.number);
        self.open.push((id.clone(), Html::parse_document(html)));
        if self.open.len() > 8 {
            self.open.remove(0);
            self.gone += 1;
            let gone = self.gone;
            self.parts.retain(|_, p| p.0 >= gone);
        }
        id
    }

    fn page(&self, d: &str) -> Option<(usize, &Html)> {
        self.open.iter().enumerate().find(|(_, p)| p.0 == d).map(|(i, p)| (i + self.gone, &p.1))
    }

    fn part(&self, e: &str) -> Option<ElementRef<'_>> {
        let (page, node) = self.parts.get(e)?;
        ElementRef::wrap(self.open.get(page.checked_sub(self.gone)?)?.1.tree.get(*node)?)
    }

    fn keep(&mut self, page: usize, node: ego_tree::NodeId) -> String {
        let id = format!("e{page}_{node:?}").replace([' ', '(', ')'], "");
        self.parts.insert(id.clone(), (page, node));
        id
    }

    fn select(&mut self, d: &str, within: Option<&str>, s: &str) -> String {
        let found: Vec<ego_tree::NodeId> = match (within, self.page(d)) {
            (Some(e), _) => self.part(e).map(|e| pick(e, s).iter().map(|x| x.id()).collect()).unwrap_or_default(),
            (None, Some((_, h))) => pick(h.root_element(), s).iter().map(|x| x.id()).collect(),
            _ => Vec::new(),
        };
        let Some(page) = self.page(d).map(|p| p.0) else { return "[]".into() };
        let mut seen = std::collections::HashSet::new();
        let ids: Vec<String> = found.into_iter().filter(|n| seen.insert(*n)).map(|n| self.keep(page, n)).collect();
        serde_json::to_string(&ids).unwrap_or("[]".into())
    }

    fn text(&self, all: &str) -> String {
        all.split(',').filter_map(|e| self.part(e)).map(|e| e.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(" ")
    }

    fn html(&self, d: &str, e: &str) -> String {
        if e.is_empty() { self.page(d).map(|p| p.1.html()).unwrap_or_default() } else { self.part(e).map(|e| e.inner_html()).unwrap_or_default() }
    }

    fn attr(&self, e: &str, k: &str) -> String {
        self.part(e).and_then(|e| e.value().attr(k)).filter(|v| !v.is_empty()).unwrap_or("__UNDEFINED__").to_string()
    }

    fn beside(&mut self, e: &str, after: bool) -> String {
        let next = self.part(e).and_then(|x| if after { x.next_siblings().find(|n| n.value().is_element()).map(|n| n.id()) } else { x.prev_siblings().find(|n| n.value().is_element()).map(|n| n.id()) });
        match (next, self.parts.get(e).map(|p| p.0)) {
            (Some(n), Some(page)) => self.keep(page, n),
            _ => "__NONE__".into(),
        }
    }
}

// ---------------------------------------------------------------- the answer

fn understand(s: &Scraper, v: &Value) -> Vec<Stream> {
    let word = |v: &Value, k: &str| crate::model::text(v, k).filter(|t| !t.contains("[object"));
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| {
            let url = word(x, "url").or_else(|| x.get("url").and_then(|u| word(u, "url")));
            let torrent = word(x, "infoHash").or_else(|| url.clone().filter(|u| u.starts_with("magnet:"))).and_then(|h| crate::swarm::hash(&h)).map(|hash| crate::swarm::Torrent { hash, ..Default::default() });
            let url = url.filter(|u| u.starts_with("http"));
            if url.is_none() && torrent.is_none() {
                return None;
            }
            let parts: Vec<String> = ["name", "title", "quality", "size", "language"].iter().filter_map(|k| word(x, k)).collect();
            let mut out = describe(&s.name, &parts.join("\n"));
            out.name = word(x, "name").unwrap_or(s.name.clone());
            let about = word(x, "title").unwrap_or_default();
            out.about = if about.is_empty() { parts.join(" ") } else { about };
            out.arabic = word(x, "language").is_some_and(|l| l.to_lowercase().starts_with("ar"));
            let heads = |v: &Value| -> Vec<(String, String)> { v.get("headers").and_then(Value::as_object).into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).filter(|(k, v)| !k.eq_ignore_ascii_case("range") && !v.contains(['\r', '\n'])).collect() };
            out.headers = heads(x);
            out.subtitles = x.get("subtitles").and_then(Value::as_array).into_iter().flatten().filter_map(|t| Some((word(t, "url")?, word(t, "language").unwrap_or("und".into())))).collect();
            out.arabic |= out.subtitles.iter().any(|t| crate::subtitles::language(&t.1) == "ar");
            (out.url, out.torrent) = (url, torrent);
            out.group = Some(format!("scraper:{}:{}", s.id, out.quality));
            Some(out)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_scrapers() {
        assert_eq!(address("https://github.com/a/b").as_deref(), Some("https://raw.githubusercontent.com/a/b/HEAD/manifest.json"));
        assert_eq!(address("https://github.com/a/b/tree/main/x").as_deref(), Some("https://raw.githubusercontent.com/a/b/main/x/manifest.json"));
        assert_eq!((address("https://x.y/m.json").as_deref(), address("words")), (Some("https://x.y/m.json"), None));
        let s = read("https://x/manifest.json", r#"{"name":"S","version":"1","scrapers":[{"id":"a","name":"A","version":"1","filename":"a.js","supportedTypes":["tv"]},{"id":"b","name":"B","version":"1","filename":"b.js","disabledPlatforms":["android"]}]}"#).unwrap();
        assert_eq!((s.scrapers.len(), s.scrapers[0].films, s.scrapers[0].series, s.scrapers[0].on), (1, false, true, true));
        let mut old = s.clone();
        old.scrapers[0].on = false;
        assert!(!renewed(&old, s).scrapers[0].on);
        assert!(read("u", r#"{"name":"S","scrapers":[]}"#).is_err());
    }

    /// A whole program: two pages asked for at once, read by their marks, a wait, and a little secrecy.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_program_finds_a_film() {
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
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    let body = if req.contains("/page") { "<ul><li class=x>No</li><li class=x><a href='/f/1080'>The Film 1080p</a></li></ul><p>after</p>" } else { "{\"n\":7}" };
                    let _ = s.write_all(format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nX-Own: yes\r\nconnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
                });
            }
        });
        let program = format!(
            r#"
            const cheerio = require('cheerio-without-node-native'); const CryptoJS = require('crypto-js');
            async function getStreams(id, type, s, e) {{
                const [a, b] = await Promise.all([fetch('http://{at}/page'), fetch('http://{at}/data', {{ method: 'POST', body: 'x' }})]);
                const $ = cheerio.load(await a.text()); const n = (await b.json()).n;
                await new Promise(r => setTimeout(r, 50));
                const link = $('li:contains("Film") a'); let count = 0; $('li.x').each((i, x) => {{ count++; }});
                const locked = CryptoJS.AES.encrypt('sea', 'pass').toString();
                const word = CryptoJS.AES.decrypt(locked, 'pass').toString(CryptoJS.enc.Utf8);
                const u = new URL(link.attr('href'), 'http://{at}/x/y');
                return [{{ name: 'A', title: [link.text(), id, type, s, e, n, count, word, CryptoJS.MD5('a').toString(), a.headers.get('x-own'), $('ul').next().text()].join('|'), url: u.toString(), quality: '1080p', headers: {{ Referer: 'http://r' }}, subtitles: [{{ url: 'http://s', language: 'Arabic' }}] }}, {{ title: 'bad' }}];
            }}
            module.exports = {{ getStreams }};"#
        );
        let s = Scraper { id: "a".into(), name: "اسم".into(), ..Default::default() };
        let began = Instant::now();
        let got = run(program, s.clone(), Wish { film: 13, series: true, place: Some((1, 2)), key: "k".into() }).await.unwrap();
        assert!(began.elapsed() < Duration::from_millis(1500), "one after the other");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].about, "The Film 1080p|13|tv|1|2|7|2|sea|0cc175b9c0f1b6a831c399e269772661|yes|after");
        assert_eq!((got[0].quality, got[0].arabic, got[0].url.clone()), (1080, true, Some(format!("http://{at}/f/1080"))));
        assert_eq!(got[0].headers, [("Referer".to_string(), "http://r".to_string())]);
        let bad = run("module.exports = { getStreams: async () => { throw new Error('no') } }".into(), s, Wish::default()).await;
        assert_eq!(bad, Err("no".into()));
    }

    #[test]
    fn secrets() {
        let k = unhex("000102030405060708090a0b0c0d0e0f");
        for mode in ["AES-CBC", "AES-ECB", "AES-CTR"] {
            let locked = aes_of(true, mode, &k, &k, b"the sea".to_vec()).unwrap();
            assert_eq!(aes_of(false, mode, &k, &k, locked).unwrap(), b"the sea");
        }
        let locked = aes_of(true, "AES-GCM", &k, &k[..12], b"the sea".to_vec()).unwrap();
        assert_eq!((locked.len(), aes_of(false, "AES-GCM", &k, &k[..12], locked).unwrap()), (23, b"the sea".to_vec()));
        assert_eq!(hex(&keyed("SHA-256", b"key", b"The quick brown fox jumps over the lazy dog")), "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8");
        assert_eq!(hex(&stretched("SHA1", b"password", b"salt", 2, 20)), "ea6c014dc72d6f8ccd1ed92ace1d41f0d8de8957");
    }
}
