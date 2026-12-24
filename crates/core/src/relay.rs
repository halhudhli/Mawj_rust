//! A small server on the tablet. A television cannot send an add-on's headers, open a file kept here
//! or, often, a safe address at all; it asks this one instead, and gets the same film.

use crate::net::Net;
use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub type Opening = Pin<Box<dyn Future<Output = io::Result<Box<dyn AsyncRead + Send + Unpin>>> + Send>>;

/// Something of a known length that can be read from any place in it.
pub trait Pour: Send + Sync {
    fn length(&self) -> u64;
    fn from(&self, at: u64) -> Opening;
}

pub struct Kept {
    path: PathBuf,
    length: u64,
}

impl Kept {
    pub fn new(path: PathBuf) -> io::Result<Kept> {
        let length = std::fs::metadata(&path)?.len();
        Ok(Kept { path, length })
    }
}

impl Pour for Kept {
    fn length(&self) -> u64 {
        self.length
    }

    fn from(&self, at: u64) -> Opening {
        let path = self.path.clone();
        Box::pin(async move {
            let mut f = tokio::fs::File::open(path).await?;
            f.seek(io::SeekFrom::Start(at)).await?;
            Ok(Box::new(f) as Box<dyn AsyncRead + Send + Unpin>)
        })
    }
}

#[derive(Clone)]
enum Body {
    Far { url: String, headers: Vec<(String, String)> },
    Near(Arc<dyn Pour>),
    Words(Arc<Vec<u8>>),
}

#[derive(Clone)]
struct Item {
    body: Body,
    kind: String,
    /// The subtitle some televisions look for in the film's own answer.
    words: Option<String>,
}

pub struct Relay {
    port: u16,
    items: Arc<Mutex<HashMap<String, Item>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.task.abort();
        self.items.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

/// Films by the end of their name. Televisions choose how to read one by this. Many addresses have
/// no name, and then what the add-on wrote beside it often has.
pub fn film_kind(url: &str, beside: &str) -> &'static str {
    let named = beside.to_lowercase().split_whitespace().find_map(|w| {
        let w = w.trim_end_matches(|c: char| !c.is_alphanumeric());
        [".mkv", ".mp4", ".avi", ".webm", ".m2ts"].into_iter().find(|e| w.ends_with(e))
    });
    match by_name(url) {
        Some(k) => k,
        None => named.and_then(by_name).unwrap_or("video/mp4"),
    }
}

fn by_name(url: &str) -> Option<&'static str> {
    let path = url.split(['?', '#']).next().unwrap_or("").to_lowercase();
    let end = path.rsplit('.').next().unwrap_or("");
    Some(match end {
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "m3u8" => "application/x-mpegURL",
        "mpd" => "application/dash+xml",
        "ts" | "m2ts" => "video/mp2t",
        "avi" => "video/x-msvideo",
        "mp4" | "m4v" | "mov" => "video/mp4",
        _ => return None,
    })
}

impl Relay {
    /// `open` lets other devices on the network in; otherwise only this one is answered.
    pub async fn start(net: Net, open: bool) -> io::Result<Relay> {
        let host: IpAddr = if open { [0, 0, 0, 0].into() } else { [127, 0, 0, 1].into() };
        let listener = TcpListener::bind(SocketAddr::new(host, 0)).await?;
        let port = listener.local_addr()?.port();
        let items: Arc<Mutex<HashMap<String, Item>>> = Default::default();
        let shelf = items.clone();
        let task = tokio::spawn(async move {
            // Dropped together with the server, so nothing goes on after it.
            let mut guests = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    guest = listener.accept() => match guest {
                        Ok((s, _)) => {
                            let (shelf, net) = (shelf.clone(), net.clone());
                            guests.spawn(async move {
                                let _ = serve(s, &shelf, &net).await;
                            });
                        }
                        Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                    },
                    Some(_) = guests.join_next() => {}
                }
            }
        });
        Ok(Relay { port, items, task })
    }

    fn put(&self, item: Item, end: &str) -> String {
        let mut secret = [0u8; 12];
        let _ = getrandom::fill(&mut secret);
        let name = secret.iter().map(|b| format!("{b:02x}")).collect::<String>() + end;
        self.items.lock().unwrap_or_else(|e| e.into_inner()).insert(name.clone(), item);
        name
    }

    /// Each gives a name that only who is told it can guess.
    pub fn far(&self, url: &str, headers: &[(String, String)], kind: &str, words: Option<String>) -> String {
        self.put(Item { body: Body::Far { url: url.into(), headers: headers.to_vec() }, kind: kind.into(), words }, end_of(kind))
    }

    pub fn near(&self, film: Arc<dyn Pour>, kind: &str, words: Option<String>) -> String {
        self.put(Item { body: Body::Near(film), kind: kind.into(), words }, end_of(kind))
    }

    pub fn words(&self, text: String, kind: &str, end: &str) -> String {
        self.put(Item { body: Body::Words(Arc::new(text.into_bytes())), kind: kind.into(), words: None }, end)
    }

    pub fn address(&self, host: IpAddr, name: &str) -> String {
        format!("http://{}/{name}", SocketAddr::new(host, self.port))
    }
}

fn end_of(kind: &str) -> &'static str {
    match kind {
        "video/x-matroska" => ".mkv",
        "video/webm" => ".webm",
        "application/x-mpegURL" => ".m3u8",
        "video/mp2t" => ".ts",
        "video/x-msvideo" => ".avi",
        _ => ".mp4",
    }
}

/// This tablet's own address as `other` sees it.
pub async fn own_address(other: SocketAddr) -> io::Result<IpAddr> {
    let s = tokio::net::UdpSocket::bind("0.0.0.0:0").await?;
    s.connect(other).await?;
    Ok(s.local_addr()?.ip())
}

/// «bytes=100-» and «bytes=100-199» within `length`; anything else is the whole.
fn range(said: &str, length: u64) -> Option<(u64, u64)> {
    let (from, to) = said.trim().strip_prefix("bytes=")?.split_once('-')?;
    if from.is_empty() {
        let last: u64 = to.parse().ok()?;
        return Some((length.saturating_sub(last), length.saturating_sub(1)));
    }
    let from: u64 = from.parse().ok()?;
    let to = to.parse().unwrap_or(u64::MAX).min(length.saturating_sub(1));
    Some((from, to))
}

async fn serve(mut s: TcpStream, shelf: &Mutex<HashMap<String, Item>>, net: &Net) -> io::Result<()> {
    let mut head = Vec::new();
    let mut part = [0u8; 2048];
    let read = async {
        while !head.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = s.read(&mut part).await?;
            if n == 0 || head.len() > 16_384 {
                return Err(io::Error::from(io::ErrorKind::InvalidData));
            }
            head.extend_from_slice(&part[..n]);
        }
        Ok(())
    };
    tokio::time::timeout(Duration::from_secs(15), read).await.map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
    let head = String::from_utf8_lossy(&head).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, path) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    let asked = lines.filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("range")).map(|(_, v)| v.trim().to_string());
    let name = path.trim_start_matches('/').split('?').next().unwrap_or("");
    let item = shelf.lock().unwrap_or_else(|e| e.into_inner()).get(name).cloned();
    let common = "Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: *\r\nAccess-Control-Expose-Headers: *\r\nConnection: close\r\n";
    if method == "OPTIONS" {
        return s.write_all(format!("HTTP/1.1 204 No Content\r\n{common}\r\n").as_bytes()).await;
    }
    let (Some(item), true) = (item, method == "GET" || method == "HEAD") else {
        return s.write_all(format!("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n{common}\r\n").as_bytes()).await;
    };
    let only_head = method == "HEAD";
    let mut about = format!("Content-Type: {}\r\nAccept-Ranges: bytes\r\n{common}", item.kind);
    about += "transferMode.dlna.org: Streaming\r\ncontentFeatures.dlna.org: DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000\r\n";
    if let Some(w) = &item.words {
        about += &format!("CaptionInfo.sec: {w}\r\n");
    }
    let film: Arc<dyn Pour> = match item.body {
        Body::Far { url, headers } => return pass(s, net, &url, &headers, asked, &about, only_head).await,
        Body::Near(f) => f,
        Body::Words(w) => {
            s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n{about}\r\n", w.len()).as_bytes()).await?;
            return if only_head { Ok(()) } else { s.write_all(&w).await };
        }
    };
    let length = film.length();
    let (from, to, line) = match asked.and_then(|r| range(&r, length)) {
        Some((from, to)) if from > to || from >= length => {
            return s.write_all(format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{length}\r\nContent-Length: 0\r\n{common}\r\n").as_bytes()).await;
        }
        Some((from, to)) => (from, to, format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{to}/{length}\r\n")),
        None => (0, length.saturating_sub(1), "HTTP/1.1 200 OK\r\n".to_string()),
    };
    let much = if length == 0 { 0 } else { to - from + 1 };
    s.write_all(format!("{line}Content-Length: {much}\r\n{about}\r\n").as_bytes()).await?;
    if only_head || much == 0 {
        return Ok(());
    }
    let mut film = film.from(from).await?.take(much);
    let mut part = vec![0u8; 128 << 10];
    loop {
        let n = film.read(&mut part).await?;
        if n == 0 {
            return Ok(());
        }
        s.write_all(&part[..n]).await?;
    }
}

async fn pass(mut s: TcpStream, net: &Net, url: &str, headers: &[(String, String)], asked: Option<String>, about: &str, only_head: bool) -> io::Result<()> {
    let mut r = net.long().get(url);
    for (k, v) in headers.iter().filter(|(k, _)| !k.eq_ignore_ascii_case("range")) {
        r = r.header(k, v);
    }
    r = r.header("accept-encoding", "identity").header("range", asked.clone().unwrap_or_else(|| "bytes=0-".into()));
    let mut a = match r.send().await {
        Ok(a) => a,
        Err(_) => return s.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await,
    };
    let mut status = a.status().as_u16();
    let say = |name: &str| a.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
    let (length, span) = (say("content-length"), say("content-range"));
    let mut head = String::new();
    if status == 206 && asked.is_none() {
        status = 200;
    } else if let Some(c) = span {
        head += &format!("Content-Range: {c}\r\n");
    }
    if let Some(l) = length {
        head += &format!("Content-Length: {l}\r\n");
    }
    let word = match status {
        200 => "OK",
        206 => "Partial Content",
        416 => "Range Not Satisfiable",
        _ => "Answer",
    };
    s.write_all(format!("HTTP/1.1 {status} {word}\r\n{head}{about}\r\n").as_bytes()).await?;
    if only_head {
        return Ok(());
    }
    while let Some(part) = a.chunk().await.map_err(io::Error::other)? {
        s.write_all(&part).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(range("bytes=0-", 100), Some((0, 99)));
        assert_eq!(range("bytes=10-19", 100), Some((10, 19)));
        assert_eq!(range("bytes=-20", 100), Some((80, 99)));
        assert_eq!(range("bytes=10-900", 100), Some((10, 99)));
        assert_eq!(range("lines=1-2", 100), None);
        assert_eq!(film_kind("https://a.b/Film.MKV?token=1", ""), "video/x-matroska");
        assert_eq!(film_kind("https://a.b/play/123", "Film.2024.1080p.mkv\n💾 2 GB"), "video/x-matroska");
        assert_eq!(film_kind("https://a.b/play/123", ""), "video/mp4");
    }

    #[tokio::test]
    async fn a_kept_film_through_two_doors() {
        let path = std::env::temp_dir().join(format!("mawj-relay-{}", std::process::id()));
        let all: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &all).unwrap();
        let net = Net::new().unwrap();
        let inner = Relay::start(net.clone(), false).await.unwrap();
        let first = inner.address([127, 0, 0, 1].into(), &inner.near(Arc::new(Kept::new(path.clone()).unwrap()), "video/mp4", None));
        // The second one passes on what the first gives, as with an add-on's address.
        let outer = Relay::start(net.clone(), false).await.unwrap();
        let second = outer.address([127, 0, 0, 1].into(), &outer.far(&first, &[("x-key".into(), "1".into())], "video/mp4", None));
        for url in [&first, &second] {
            let c = reqwest::Client::new();
            let a = c.get(url).send().await.unwrap();
            assert_eq!(a.status(), 200);
            assert_eq!(a.bytes().await.unwrap().to_vec(), all);
            let a = c.get(url).header("range", "bytes=1000-1999").send().await.unwrap();
            assert_eq!(a.status(), 206);
            assert_eq!(a.headers()["content-range"], "bytes 1000-1999/300000");
            assert_eq!(a.bytes().await.unwrap().to_vec(), all[1000..2000]);
            assert_eq!(c.head(url).send().await.unwrap().headers()["content-length"], "300000");
        }
        assert_eq!(reqwest::get(inner.address([127, 0, 0, 1].into(), "guess.mp4")).await.unwrap().status(), 404);
        std::fs::remove_file(path).unwrap();
    }
}
