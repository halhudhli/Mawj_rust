//! «البث للشاشة»: finds the televisions on the home network and plays a film on one of them. Two
//! languages are spoken: Google Cast, and DLNA, which most televisions without it understand.

use crate::net::Net;
use serde_json::{json, Value};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::mpsc;

#[derive(Clone, Debug, PartialEq)]
pub enum Tongue {
    Cast,
    /// Where its orders are sent.
    Dlna(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: String,
    pub place: SocketAddr,
    pub tongue: Tongue,
}

#[derive(Clone, Debug, Default)]
pub struct Film {
    pub url: String,
    pub kind: String,
    pub title: String,
    pub picture: Option<String>,
    /// One address for each language: WebVTT for Cast, SubRip for DLNA.
    pub words: Option<String>,
    pub start: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    Pause(bool),
    Seek(f64),
    Stop,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub loaded: bool,
    pub paused: bool,
    pub busy: bool,
    pub ended: bool,
    pub position: f64,
    pub duration: f64,
    /// The television refused the film or is gone; the reason is for the log.
    pub lost: Option<String>,
}

// ---------------------------------------------------------------- who is there

const CAST_NAME: &str = "_googlecast._tcp.local";

/// Tells of each television once, as soon as it answers.
pub fn look(net: &Net, patience: Duration) -> mpsc::UnboundedReceiver<Screen> {
    let (tell, told) = mpsc::unbounded_channel();
    // A made-up television, to try this without one: «cast|dlna», address, name.
    if let Ok(line) = std::env::var("MAWJ_SCREENS") {
        for one in line.split(';') {
            let p: Vec<&str> = one.split('|').collect();
            if let [tongue, place, name, rest @ ..] = p.as_slice() {
                if let Ok(place) = place.parse() {
                    let tongue = if *tongue == "cast" { Tongue::Cast } else { Tongue::Dlna(rest.first().unwrap_or(&"").to_string()) };
                    let _ = tell.send(Screen { name: name.to_string(), place, tongue });
                }
            }
        }
        return told;
    }
    let casts = tell.clone();
    tokio::spawn(async move {
        let _ = tokio::time::timeout(patience, look_for_casts(&casts)).await;
    });
    let net = net.clone();
    tokio::spawn(async move {
        let _ = tokio::time::timeout(patience, look_for_dlna(&net, &tell)).await;
    });
    told
}

fn question() -> Vec<u8> {
    let mut q = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for part in CAST_NAME.split('.') {
        q.push(part.len() as u8);
        q.extend_from_slice(part.as_bytes());
    }
    // A pointer record, and a wish to be answered directly.
    q.extend_from_slice(&[0, 0, 12, 0x80, 1]);
    q
}

async fn look_for_casts(tell: &mpsc::UnboundedSender<Screen>) -> std::io::Result<()> {
    let s = UdpSocket::bind("0.0.0.0:0").await?;
    let mut seen: Vec<SocketAddr> = Vec::new();
    let mut b = vec![0u8; 9000];
    loop {
        s.send_to(&question(), "224.0.0.251:5353").await?;
        let round = Instant::now();
        while let Ok(got) = tokio::time::timeout(Duration::from_millis(1500).saturating_sub(round.elapsed()), s.recv_from(&mut b)).await {
            let (n, from) = got?;
            for screen in read_casts(&b[..n], from.ip()) {
                if !seen.contains(&screen.place) {
                    seen.push(screen.place);
                    let _ = tell.send(screen);
                }
            }
        }
    }
}

/// A name in a DNS answer, and where what follows it begins.
fn dns_name(b: &[u8], mut at: usize) -> Option<(String, usize)> {
    let (mut out, mut after, mut jumps) = (Vec::new(), None, 0);
    loop {
        let n = *b.get(at)? as usize;
        if n & 0xc0 == 0xc0 {
            after.get_or_insert(at + 2);
            at = (n & 0x3f) << 8 | *b.get(at + 1)? as usize;
            jumps += 1;
            if jumps > 20 {
                return None;
            }
        } else if n == 0 {
            return Some((out.join("."), after.unwrap_or(at + 1)));
        } else {
            out.push(String::from_utf8_lossy(b.get(at + 1..at + 1 + n)?).into_owned());
            at += n + 1;
        }
    }
}

fn read_casts(b: &[u8], from: IpAddr) -> Vec<Screen> {
    let read = || -> Option<Vec<Screen>> {
        let word = |at: usize| Some((*b.get(at)? as usize) << 8 | *b.get(at + 1)? as usize);
        let mut at = 12;
        for _ in 0..word(4)? {
            at = dns_name(b, at)?.1 + 4;
        }
        let (mut ports, mut names) = (Vec::new(), Vec::new());
        for _ in 0..word(6)? + word(8)? + word(10)? {
            let (name, next) = dns_name(b, at)?;
            let (kind, length, data) = (word(next)?, word(next + 8)?, next + 10);
            at = data + length;
            if !name.ends_with(CAST_NAME) {
                continue;
            }
            match kind {
                33 => ports.push((name, word(data + 4)? as u16)),
                16 => {
                    let mut i = data;
                    while i < at {
                        let n = *b.get(i)? as usize;
                        let pair = String::from_utf8_lossy(b.get(i + 1..i + 1 + n)?).into_owned();
                        if let Some(friendly) = pair.strip_prefix("fn=") {
                            names.push((name.clone(), friendly.to_string()));
                        }
                        i += n + 1;
                    }
                }
                _ => {}
            }
        }
        Some(
            ports
                .into_iter()
                .map(|(id, port)| {
                    let name = names.iter().find(|n| n.0 == id).map_or("Chromecast".to_string(), |n| n.1.clone());
                    Screen { name, place: SocketAddr::new(from, port), tongue: Tongue::Cast }
                })
                .collect(),
        )
    };
    read().unwrap_or_default()
}

async fn look_for_dlna(net: &Net, tell: &mpsc::UnboundedSender<Screen>) -> std::io::Result<()> {
    let s = UdpSocket::bind("0.0.0.0:0").await?;
    let ask = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: urn:schemas-upnp-org:service:AVTransport:1\r\n\r\n";
    let mut seen: Vec<String> = Vec::new();
    let mut b = vec![0u8; 4096];
    loop {
        s.send_to(ask.as_bytes(), "239.255.255.250:1900").await?;
        let round = Instant::now();
        while let Ok(got) = tokio::time::timeout(Duration::from_millis(2500).saturating_sub(round.elapsed()), s.recv_from(&mut b)).await {
            let n = got?.0;
            let words = String::from_utf8_lossy(&b[..n]).into_owned();
            let Some(place) = words.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.trim().eq_ignore_ascii_case("location")).map(|(_, v)| v.trim().to_string()) else { continue };
            if seen.contains(&place) {
                continue;
            }
            seen.push(place.clone());
            let (net, tell) = (net.clone(), tell.clone());
            tokio::spawn(async move {
                if let Ok(about) = net.text(&place).await {
                    if let Some(s) = read_dlna(&about, &place) {
                        let _ = tell.send(s);
                    }
                }
            });
        }
    }
}

/// What stands between `<name>` and `</name>`, whatever its prefix.
fn tag(xml: &str, name: &str) -> Option<String> {
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let end = rest.find('>')?;
        let head = rest[..end].split_whitespace().next().unwrap_or("");
        let full = head.trim_end_matches('/');
        if full.rsplit(':').next() == Some(name) && !full.starts_with('/') && !rest[..end].ends_with('/') {
            let inner = &rest[end + 1..];
            return Some(unescape(inner[..inner.find(&format!("</{full}"))?].trim()));
        }
        rest = &rest[end..];
    }
    None
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn read_dlna(about: &str, place: &str) -> Option<Screen> {
    let name = tag(about, "friendlyName")?;
    let service = about.split("<service>").skip(1).find(|s| s.contains("service:AVTransport:"))?;
    let base = reqwest::Url::parse(&tag(about, "URLBase").filter(|b| b.starts_with("http")).unwrap_or(place.to_string())).ok()?;
    let orders = base.join(&tag(service, "controlURL")?).ok()?;
    let place = SocketAddr::new(orders.host_str()?.parse().ok()?, orders.port_or_known_default()?);
    Some(Screen { name, place, tongue: Tongue::Dlna(orders.to_string()) })
}

// ---------------------------------------------------------------- playing there

/// Orders go in; how things stand comes out about once a second, until it is lost or stopped.
pub fn play(net: &Net, screen: Screen, film: Film, told: impl Fn(State) + Send + Sync + 'static) -> mpsc::UnboundedSender<Order> {
    let (send, orders) = mpsc::unbounded_channel();
    let net = net.clone();
    tokio::spawn(async move {
        let result = match &screen.tongue {
            Tongue::Cast => cast(&screen, &film, orders, &told).await,
            Tongue::Dlna(at) => dlna(&net, at, &film, orders, &told).await,
        };
        if let Err(e) = result {
            told(State { lost: Some(e), ..Default::default() });
        }
    });
    send
}

/// Cast receivers sign their own certificates, so there is nothing to compare one with. Only the
/// film's address on the home network is told over this line.
#[derive(Debug)]
struct Anyone(Arc<tokio_rustls::rustls::crypto::CryptoProvider>);

mod trust {
    use super::Anyone;
    use tokio_rustls::rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use tokio_rustls::rustls::{DigitallySignedStruct, Error, SignatureScheme};

    impl ServerCertVerifier for Anyone {
        fn verify_server_cert(&self, _: &CertificateDer, _: &[CertificateDer], _: &ServerName, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, Error> {
            Ok(ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
            tokio_rustls::rustls::crypto::verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms)
        }
        fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
            tokio_rustls::rustls::crypto::verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms)
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.0.signature_verification_algorithms.supported_schemes()
        }
    }
}

const NS_LINK: &str = "urn:x-cast:com.google.cast.tp.connection";
const NS_BEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const NS_HOME: &str = "urn:x-cast:com.google.cast.receiver";
const NS_FILM: &str = "urn:x-cast:com.google.cast.media";
/// Google's own player for films, on every receiver.
const PLAYER: &str = "CC1AD845";

fn number(mut n: u64, out: &mut Vec<u8>) {
    while n > 127 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

fn letter(to: &str, about: &str, words: &Value) -> Vec<u8> {
    // Fields 1 and 5 say: the first version, and text.
    let mut m = vec![8, 0];
    for (field, text) in [(2u8, "mawj"), (3, to), (4, about)] {
        m.push(field << 3 | 2);
        number(text.len() as u64, &mut m);
        m.extend_from_slice(text.as_bytes());
    }
    m.extend_from_slice(&[5 << 3, 0, 6 << 3 | 2]);
    let words = words.to_string();
    number(words.len() as u64, &mut m);
    m.extend_from_slice(words.as_bytes());
    let mut out = (m.len() as u32).to_be_bytes().to_vec();
    out.append(&mut m);
    out
}

/// Who wrote, what about, and the words.
fn open_letter(b: &[u8]) -> Option<(String, String, Value)> {
    fn count(b: &[u8], at: &mut usize) -> Option<u64> {
        let (mut n, mut shift) = (0u64, 0);
        loop {
            let c = *b.get(*at)?;
            *at += 1;
            n |= ((c & 127) as u64) << shift;
            if c < 128 {
                return Some(n);
            }
            shift += 7;
            if shift > 56 {
                return None;
            }
        }
    }
    let (mut at, mut from, mut about, mut words) = (0, String::new(), String::new(), Value::Null);
    while at < b.len() {
        let key = count(b, &mut at)?;
        match key & 7 {
            0 => {
                count(b, &mut at)?;
            }
            2 => {
                let n = count(b, &mut at)? as usize;
                let part = b.get(at..at.checked_add(n)?)?;
                at += n;
                match key >> 3 {
                    2 => from = String::from_utf8_lossy(part).into_owned(),
                    4 => about = String::from_utf8_lossy(part).into_owned(),
                    6 => words = serde_json::from_slice(part).unwrap_or(Value::Null),
                    _ => {}
                }
            }
            _ => return None,
        }
    }
    Some((from, about, words))
}

async fn cast(screen: &Screen, film: &Film, mut orders: mpsc::UnboundedReceiver<Order>, told: &(impl Fn(State) + Send + Sync)) -> Result<(), String> {
    use tokio_rustls::rustls;
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Anyone(provider)))
        .with_no_client_auth();
    let tcp = tokio::time::timeout(Duration::from_secs(8), TcpStream::connect(screen.place)).await.map_err(|_| "no answer")?.map_err(|e| e.to_string())?;
    let name = rustls::pki_types::ServerName::IpAddress(screen.place.ip().into());
    let line = tokio::time::timeout(Duration::from_secs(8), tokio_rustls::TlsConnector::from(Arc::new(config)).connect(name, tcp)).await.map_err(|_| "no answer")?.map_err(|e| e.to_string())?;
    let (mut from, mut to) = tokio::io::split(line);
    // Letters are read on their own task: a half-read one must never be given up for an order.
    let (put, mut post) = mpsc::unbounded_channel();
    let reader = tokio::spawn(async move {
        loop {
            let mut size = [0u8; 4];
            if from.read_exact(&mut size).await.is_err() {
                return;
            }
            let n = u32::from_be_bytes(size) as usize;
            let mut b = vec![0u8; n];
            if n > 1 << 20 || from.read_exact(&mut b).await.is_err() {
                return;
            }
            if let Some(l) = open_letter(&b) {
                if put.send(l).is_err() {
                    return;
                }
            }
        }
    });
    struct Ends(tokio::task::JoinHandle<()>);
    impl Drop for Ends {
        fn drop(&mut self) {
            self.0.abort();
        }
    }
    let _ends = Ends(reader);

    let mut id = 0u64;
    macro_rules! say {
        ($to:expr, $about:expr, $words:expr) => {{
            to.write_all(&letter($to, $about, &$words)).await.map_err(|e| e.to_string())?
        }};
    }
    macro_rules! ask {
        ($to:expr, $about:expr, $words:tt) => {{
            id += 1;
            let mut w = json!($words);
            w["requestId"] = json!(id);
            say!($to, $about, w);
        }};
    }
    say!("receiver-0", NS_LINK, json!({"type": "CONNECT"}));
    ask!("receiver-0", NS_HOME, {"type": "LAUNCH", "appId": PLAYER});
    let (mut room, mut session, mut playing) = (String::new(), String::new(), None::<i64>);
    let mut now = State { busy: true, position: film.start, ..Default::default() };
    let (mut heard, begun) = (Instant::now(), Instant::now());
    let mut beat = tokio::time::interval(Duration::from_secs(1));
    let mut count = 0u32;
    loop {
        tokio::select! {
            letter = post.recv() => {
                let Some((_, about, w)) = letter else { return Err("the line was cut".into()) };
                heard = Instant::now();
                match (about.as_str(), w["type"].as_str().unwrap_or("")) {
                    (NS_BEAT, "PING") => say!("receiver-0", NS_BEAT, json!({"type": "PONG"})),
                    (NS_HOME, "LAUNCH_ERROR") => return Err(format!("launch: {}", w["reason"])),
                    (NS_HOME, "RECEIVER_STATUS") => {
                        let app = w["status"]["applications"].as_array().and_then(|a| a.iter().find(|a| a["appId"] == PLAYER));
                        match app {
                            Some(a) if room.is_empty() => {
                                room = a["transportId"].as_str().unwrap_or("").to_string();
                                session = a["sessionId"].as_str().unwrap_or("").to_string();
                                say!(&room, NS_LINK, json!({"type": "CONNECT"}));
                                let mut media = json!({
                                    "contentId": film.url, "contentType": film.kind, "streamType": "BUFFERED",
                                    "metadata": {"metadataType": 0, "title": film.title, "images": film.picture.iter().map(|p| json!({"url": p})).collect::<Vec<_>>()},
                                });
                                if let Some(words) = &film.words {
                                    media["tracks"] = json!([{"trackId": 1, "type": "TEXT", "subtype": "SUBTITLES", "trackContentId": words, "trackContentType": "text/vtt", "language": "ar", "name": "الترجمة"}]);
                                    media["textTrackStyle"] = json!({"backgroundColor": "#00000000", "foregroundColor": "#FFFFFFFF", "edgeType": "OUTLINE", "edgeColor": "#000000FF", "fontScale": 1.1});
                                }
                                let on: Vec<i32> = film.words.iter().map(|_| 1).collect();
                                ask!(&room, NS_FILM, {"type": "LOAD", "sessionId": session, "media": media, "autoplay": true, "currentTime": film.start, "activeTrackIds": on});
                            }
                            // Someone else took the television, or it was turned off.
                            None if !room.is_empty() => return Err("closed there".into()),
                            _ => {}
                        }
                    }
                    (NS_FILM, "LOAD_FAILED" | "LOAD_CANCELLED" | "INVALID_REQUEST") if !now.loaded => return Err(format!("load: {}", w["type"])),
                    (NS_FILM, "MEDIA_STATUS") => {
                        let Some(s) = w["status"].as_array().and_then(|s| s.first()) else { continue };
                        playing = s["mediaSessionId"].as_i64().or(playing);
                        let state = s["playerState"].as_str().unwrap_or("");
                        now.position = s["currentTime"].as_f64().unwrap_or(now.position);
                        now.duration = s["media"]["duration"].as_f64().unwrap_or(now.duration);
                        now.loaded |= matches!(state, "PLAYING" | "PAUSED");
                        now.paused = state == "PAUSED";
                        now.busy = matches!(state, "BUFFERING" | "LOADING") || !now.loaded;
                        now.ended = false;
                        if state == "IDLE" {
                            match s["idleReason"].as_str().unwrap_or("") {
                                "FINISHED" => (now.ended, now.busy, now.position) = (true, false, now.duration),
                                "ERROR" => return Err("the film does not play there".into()),
                                "CANCELLED" | "INTERRUPTED" => return Err("closed there".into()),
                                _ => {}
                            }
                        }
                        told(now.clone());
                    }
                    (NS_LINK, "CLOSE") => return Err("closed there".into()),
                    _ => {}
                }
            }
            order = orders.recv() => {
                match (order, playing) {
                    (None | Some(Order::Stop), _) => {
                        if !session.is_empty() {
                            ask!("receiver-0", NS_HOME, {"type": "STOP", "sessionId": session});
                        }
                        let _ = to.flush().await;
                        return Ok(());
                    }
                    (Some(Order::Pause(p)), Some(m)) => ask!(&room, NS_FILM, {"type": if p { "PAUSE" } else { "PLAY" }, "mediaSessionId": m}),
                    (Some(Order::Seek(t)), Some(m)) => ask!(&room, NS_FILM, {"type": "SEEK", "mediaSessionId": m, "currentTime": t}),
                    _ => {}
                }
            }
            _ = beat.tick() => {
                count += 1;
                if heard.elapsed() > Duration::from_secs(20) {
                    return Err("no answer any more".into());
                }
                if !now.loaded && begun.elapsed() > Duration::from_secs(45) {
                    return Err("the film did not begin there".into());
                }
                if count % 5 == 0 {
                    say!("receiver-0", NS_BEAT, json!({"type": "PING"}));
                }
                if !room.is_empty() {
                    ask!(&room, NS_FILM, {"type": "GET_STATUS"});
                }
            }
        }
        to.flush().await.map_err(|e| e.to_string())?;
    }
}

fn clock(t: f64) -> String {
    let t = t.max(0.0) as u64;
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}

fn seconds(s: &str) -> Option<f64> {
    let p: Vec<f64> = s.trim().split(':').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    (p.len() == 3).then(|| p[0] * 3600.0 + p[1] * 60.0 + p[2])
}

fn about_film(f: &Film) -> String {
    let (kind, words) = (&f.kind, f.words.as_ref());
    let title = escape(&f.title);
    let url = escape(&f.url);
    let near = words.map(|w| {
        let w = escape(w);
        format!(r#"<sec:CaptionInfo sec:type="srt">{w}</sec:CaptionInfo><sec:CaptionInfoEx sec:type="srt">{w}</sec:CaptionInfoEx><res protocolInfo="http-get:*:text/srt:*">{w}</res>"#)
    });
    let near = near.unwrap_or_default();
    format!(
        r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/" xmlns:sec="http://www.sec.co.kr/"><item id="0" parentID="-1" restricted="1"><dc:title>{title}</dc:title><upnp:class>object.item.videoItem.movie</upnp:class><res protocolInfo="http-get:*:{kind}:DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000">{url}</res>{near}</item></DIDL-Lite>"#
    )
}

async fn soap(net: &Net, at: &str, what: &str, more: &str) -> Result<String, String> {
    const S: &str = "urn:schemas-upnp-org:service:AVTransport:1";
    let body = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body><u:{what} xmlns:u="{S}"><InstanceID>0</InstanceID>{more}</u:{what}></s:Body></s:Envelope>"#
    );
    let r = net
        .long()
        .post(at)
        .timeout(Duration::from_secs(12))
        .header("content-type", "text/xml; charset=\"utf-8\"")
        .header("soapaction", format!("\"{S}#{what}\""))
        .body(body)
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    let good = r.status().is_success();
    let text = r.text().await.map_err(|e| e.without_url().to_string())?;
    if good { Ok(text) } else { Err(format!("{what}: {}", tag(&text, "errorDescription").unwrap_or_default())) }
}

async fn dlna(net: &Net, at: &str, film: &Film, mut orders: mpsc::UnboundedReceiver<Order>, told: &(impl Fn(State) + Send + Sync)) -> Result<(), String> {
    let _ = soap(net, at, "Stop", "").await;
    let more = format!("<CurrentURI>{}</CurrentURI><CurrentURIMetaData>{}</CurrentURIMetaData>", escape(&film.url), escape(&about_film(film)));
    soap(net, at, "SetAVTransportURI", &more).await?;
    soap(net, at, "Play", "<Speed>1</Speed>").await?;
    let mut now = State { busy: true, position: film.start, ..Default::default() };
    let mut start = (film.start > 5.0).then_some(film.start);
    let (mut silent, begun) = (0, Instant::now());
    let mut beat = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            order = orders.recv() => match order {
                None | Some(Order::Stop) => {
                    let _ = soap(net, at, "Stop", "").await;
                    return Ok(());
                }
                // One refusal is not the end: some televisions cannot go to a place in some films.
                Some(Order::Pause(p)) => {
                    let _ = if p { soap(net, at, "Pause", "").await } else { soap(net, at, "Play", "<Speed>1</Speed>").await };
                }
                Some(Order::Seek(t)) => {
                    let _ = soap(net, at, "Seek", &format!("<Unit>REL_TIME</Unit><Target>{}</Target>", clock(t))).await;
                }
            },
            _ = beat.tick() => {
                let state = match soap(net, at, "GetTransportInfo", "").await {
                    Ok(x) => tag(&x, "CurrentTransportState").unwrap_or_default(),
                    Err(e) => {
                        silent += 1;
                        if silent > 5 {
                            return Err(e);
                        }
                        continue;
                    }
                };
                silent = 0;
                if let Ok(x) = soap(net, at, "GetPositionInfo", "").await {
                    if let Some(t) = tag(&x, "RelTime").and_then(|t| seconds(&t)) {
                        now.position = t;
                    }
                    if let Some(t) = tag(&x, "TrackDuration").and_then(|t| seconds(&t)).filter(|t| *t > 0.0) {
                        now.duration = t;
                    }
                }
                now.paused = state == "PAUSED_PLAYBACK";
                now.busy = state == "TRANSITIONING" || !now.loaded && state != "PLAYING";
                match state.as_str() {
                    "PLAYING" => {
                        now.loaded = true;
                        if let Some(t) = start.take() {
                            let _ = soap(net, at, "Seek", &format!("<Unit>REL_TIME</Unit><Target>{}</Target>", clock(t))).await;
                            now.position = t;
                        }
                    }
                    "STOPPED" | "NO_MEDIA_PRESENT" if now.loaded => {
                        if now.ended || now.duration > 0.0 && now.position < now.duration - 20.0 {
                            return Err("closed there".into());
                        }
                        (now.ended, now.busy) = (true, false);
                    }
                    _ if !now.loaded && begun.elapsed() > Duration::from_secs(45) => return Err("the film did not begin there".into()),
                    _ => {}
                }
                told(now.clone());
                if now.ended {
                    return Ok(());
                }
            }
        }
    }
}

/// «Dialogue: 0,0:00:01.00,0:00:02.50,Default,,0,0,0,,{\\an8}words\Nmore» without its dress.
fn studio_line(l: &str) -> Option<(f64, f64, String)> {
    let p: Vec<&str> = l.strip_prefix("Dialogue:")?.splitn(10, ',').collect();
    let (from, to, raw) = (seconds(p.get(1)?)?, seconds(p.get(2)?)?, p.get(9)?);
    let (mut words, mut inside) = (String::new(), false);
    for c in raw.chars() {
        match c {
            '{' => inside = true,
            '}' => inside = false,
            _ if !inside => words.push(c),
            _ => {}
        }
    }
    let words = words.replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " ").trim().to_string();
    (!words.is_empty()).then_some((from, to, words))
}

/// A subtitle for a television: WebVTT, and SubRip. The layouts of a studio file are left out, and
/// `delay` is what was set by hand.
pub fn words_for_screens(text: &str, delay: f64) -> Option<(String, String)> {
    let mut lines: Vec<(f64, f64, String)> = if text.contains("[Script Info]") {
        text.lines().filter_map(studio_line).collect()
    } else {
        let cues = crate::mate::cues(text);
        cues.into_iter().filter_map(|c| c.time.split_once("-->").and_then(|(a, b)| Some((seconds(&a.replace(',', "."))?, seconds(&b.replace(',', "."))?, c.words)))).collect()
    };
    if lines.is_empty() {
        return None;
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let stamp = |t: f64, dot: char| {
        let ms = ((t + delay).max(0.0) * 1000.0).round() as u64;
        format!("{:02}:{:02}:{:02}{dot}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
    };
    let (mut vtt, mut srt) = ("WEBVTT\n\n".to_string(), String::new());
    for (i, (from, to, words)) in lines.iter().enumerate() {
        vtt += &format!("{} --> {}\n{}\n\n", stamp(*from, '.'), stamp(*to, '.'), words);
        srt += &format!("{}\r\n{} --> {}\r\n{}\r\n\r\n", i + 1, stamp(*from, ','), stamp(*to, ','), words.replace('\n', "\r\n"));
    }
    Some((vtt, srt))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_there_and_back() {
        let long = "س".repeat(300);
        let l = letter("receiver-0", NS_HOME, &json!({"type": "X", "t": long}));
        assert_eq!(u32::from_be_bytes(l[..4].try_into().unwrap()) as usize, l.len() - 4);
        let (from, about, words) = open_letter(&l[4..]).unwrap();
        assert_eq!((from.as_str(), about.as_str()), ("mawj", NS_HOME));
        assert_eq!(words["t"], long);
        assert!(open_letter(&l[4..60]).is_none());
    }

    #[test]
    fn a_chromecast_answers() {
        // Header: one pointer answer, and a service and a text record beside it, with shortened names.
        let mut b = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 2];
        let base = b.len();
        for p in CAST_NAME.split('.') {
            b.push(p.len() as u8);
            b.extend_from_slice(p.as_bytes());
        }
        b.extend_from_slice(&[0, 0, 12, 0, 1, 0, 0, 0, 120, 0, 7]);
        let own = b.len();
        b.extend_from_slice(&[4, b't', b'v', b'-', b'1', 0xc0, base as u8]);
        b.extend_from_slice(&[0xc0, own as u8, 0, 33, 0x80, 1, 0, 0, 0, 120, 0, 8, 0, 0, 0, 0, 0x1f, 0x49, 0xc0, own as u8]);
        let text = "fn=غرفة الجلوس".as_bytes();
        b.extend_from_slice(&[0xc0, own as u8, 0, 16, 0x80, 1, 0, 0, 0, 120, 0, text.len() as u8 + 1, text.len() as u8]);
        b.extend_from_slice(text);
        let got = read_casts(&b, [192, 168, 1, 9].into());
        assert_eq!(got, [Screen { name: "غرفة الجلوس".into(), place: "192.168.1.9:8009".parse().unwrap(), tongue: Tongue::Cast }]);
        for n in 0..b.len() {
            let _ = read_casts(&b[..n], [1, 1, 1, 1].into());
        }
    }

    #[test]
    fn a_dlna_television() {
        let about = r#"<?xml version="1.0"?><root xmlns="urn:schemas-upnp-org:device-1-0"><device><friendlyName>[TV] Samsung &amp; Co</friendlyName><serviceList>
            <service><serviceType>urn:schemas-upnp-org:service:RenderingControl:1</serviceType><controlURL>/upnp/control/RenderingControl1</controlURL></service>
            <service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType><controlURL>/upnp/control/AVTransport1</controlURL></service></serviceList></device></root>"#;
        let s = read_dlna(about, "http://192.168.1.20:9197/dmr").unwrap();
        assert_eq!(s.name, "[TV] Samsung & Co");
        assert_eq!(s.tongue, Tongue::Dlna("http://192.168.1.20:9197/upnp/control/AVTransport1".into()));
        assert_eq!(tag("<a:B x='1'><RelTime>0:01:05</RelTime></a:B>", "RelTime").and_then(|t| seconds(&t)), Some(65.0));
        assert_eq!(seconds("NOT_IMPLEMENTED"), None);
    }

    #[test]
    fn words_moved_in_time() {
        let (vtt, srt) = words_for_screens("1\n00:00:01,000 --> 00:00:02,500\nمرحباً\n\n", 1.5).unwrap();
        assert!(vtt.starts_with("WEBVTT\n\n00:00:02.500 --> 00:00:04.000\nمرحباً"));
        assert!(srt.contains("00:00:02,500 --> 00:00:04,000\r\nمرحباً"));
        assert!(words_for_screens("nothing", 0.0).is_none());
        let studio = "[Script Info]\n[Events]\nDialogue: 0,0:00:01.00,0:00:02.50,Default,,0,0,0,,{\\an8}أهلاً، يا صديقي\\Nكيف الحال؟\n";
        assert!(words_for_screens(studio, 0.0).unwrap().0.contains("00:00:01.000 --> 00:00:02.500\nأهلاً، يا صديقي\nكيف الحال؟"));
    }
}
