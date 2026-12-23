//! Loads the rows of a page and hands each one over the moment it arrives.

use crate::addon::{self, Manifest, RowRequest};
use crate::cache::{write_whole, DiskCache};
use crate::model::{Section, Title};
use crate::net::Net;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Semaphore};

const ROWS_AT_ONCE: usize = 12;
/// So many rows are asked of one server at a time; more, and some servers answer «too many requests».
const ROWS_PER_SERVER: usize = 5;
/// A server that says nothing for this long is not asked again.
const PATIENCE: Duration = Duration::from_secs(45);
/// A row that did not come is asked for again after each of these.
const AGAIN_AFTER: &[u64] = &[2, 6, 15];
const GRACE: Duration = Duration::from_millis(900);
pub const HERO_LIMIT: usize = 8;

/// What one add-on said about itself: its place in the list, the answer, and how long it took.
pub struct Told {
    pub place: usize,
    pub result: Result<Manifest, String>,
    pub took: Duration,
}

/// Asks every add-on for its manifest and hands each one over as it comes. The kept copy is given
/// at once, and the fresh one follows only when it differs, so no add-on keeps another waiting.
pub fn manifests(net: &Net, disk: &DiskCache, urls: &[String]) -> mpsc::UnboundedReceiver<Told> {
    let (tx, rx) = mpsc::unbounded_channel();
    for (place, url) in urls.iter().cloned().enumerate() {
        let (net, disk, tx) = (net.clone(), disk.clone(), tx.clone());
        tokio::spawn(async move {
            let began = Instant::now();
            let kept = disk.get(&url).and_then(|b| String::from_utf8(b).ok()).and_then(|b| addon::parse_manifest(&url, &b).ok());
            if let Some(m) = &kept {
                let _ = tx.send(Told { place, result: Ok(m.clone()), took: Duration::ZERO });
            }
            let fresh = match net.text(&url).await {
                Ok(body) => addon::parse_manifest(&url, &body).inspect(|_| disk.put(&url, body.as_bytes())),
                Err(e) => Err(e),
            };
            if kept.is_none() || matches!(&fresh, Ok(m) if Some(m) != kept.as_ref()) {
                let _ = tx.send(Told { place, result: fresh, took: began.elapsed() });
            }
        });
    }
    rx
}

/// The first add-ons worth showing: everyone who answers within a moment of the first, so that the
/// rows start in their right order; the rest are left in the queue. True when nobody is left.
pub async fn first_told(rx: &mut mpsc::UnboundedReceiver<Told>, count: usize) -> (Vec<Told>, bool) {
    let mut out: Vec<Told> = Vec::new();
    let mut until: Option<Instant> = None;
    while out.len() < count {
        let next = match until {
            None => rx.recv().await,
            Some(t) => match tokio::time::timeout(t.saturating_duration_since(Instant::now()), rx.recv()).await {
                Ok(n) => n,
                Err(_) => return (out, false),
            },
        };
        let Some(told) = next else { return (out, true) };
        if told.result.is_ok() && until.is_none() {
            until = Some(Instant::now() + GRACE);
        }
        out.push(told);
    }
    (out, false)
}

/// Starts every row and returns a queue of (its place, the row or the reason it failed).
pub fn stream_rows(net: &Net, rows: Vec<RowRequest>) -> mpsc::UnboundedReceiver<(usize, Result<Section, String>)> {
    let (tx, rx) = mpsc::unbounded_channel();
    let gate = Arc::new(Semaphore::new(ROWS_AT_ONCE));
    let mut servers: std::collections::HashMap<String, Arc<Semaphore>> = Default::default();
    for (i, row) in rows.into_iter().enumerate() {
        let host = row.url.split('/').nth(2).unwrap_or_default().to_string();
        let own = servers.entry(host).or_insert_with(|| Arc::new(Semaphore::new(ROWS_PER_SERVER))).clone();
        let (net, tx, gate) = (net.clone(), tx.clone(), gate.clone());
        tokio::spawn(async move {
            let mut waits = AGAIN_AFTER.iter();
            let began = Instant::now();
            let answer = loop {
                let got = {
                    let _here = own.acquire().await;
                    let _turn = gate.acquire().await;
                    net.text(&row.url).await
                };
                // «Not found» stays so; a busy or silent server may think better of it.
                let hopeless = matches!(&got, Err(e) if e.starts_with("HTTP 4") && e != "HTTP 429" && e != "HTTP 408") || began.elapsed() > PATIENCE;
                match (got, waits.next()) {
                    (Err(_), Some(s)) if !hopeless => tokio::time::sleep(Duration::from_secs(*s)).await,
                    (got, _) => break got,
                }
            };
            let result = match answer {
                Ok(body) => addon::parse_page(&body, addon::ROW_LIMIT)
                    .map(|items| Section { key: row.key, title: row.title, kind: row.kind, items }),
                Err(e) => Err(e),
            };
            let _ = tx.send((i, result));
        });
    }
    rx
}

/// The pictures at the top: titles with a wide picture, one from each row in turn so that films
/// and series alternate.
pub fn hero(sections: &[Section]) -> Vec<Title> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let depth = sections.iter().map(|s| s.items.len()).max().unwrap_or(0);
    for i in 0..depth {
        for t in sections.iter().filter_map(|s| s.items.get(i)) {
            if t.background.is_some() && seen.insert(t.key()) {
                out.push(t.clone());
                if out.len() == HERO_LIMIT {
                    return out;
                }
            }
        }
    }
    out
}

pub fn load_snapshot(dir: &Path) -> Vec<Section> {
    std::fs::read(dir.join("home.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_snapshot(dir: &Path, sections: &[Section]) {
    if let Ok(b) = serde_json::to_vec(sections) {
        let _ = write_whole(&dir.join("home.json"), &b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(kind: &str, ids: &[&str]) -> Section {
        Section {
            key: kind.into(),
            title: kind.into(),
            kind: kind.into(),
            items: ids
                .iter()
                .map(|i| Title {
                    id: i.to_string(),
                    kind: kind.into(),
                    name: i.to_string(),
                    background: (*i != "none").then(|| "u".into()),
                    genres: vec!["Comedy".into()],
                    ..Default::default()
                })
                .collect(),
        }
    }

    #[test]
    fn hero_alternates_and_needs_a_picture() {
        let s = [section("movie", &["1", "2", "none"]), section("series", &["3"])];
        let ids: Vec<_> = hero(&s).into_iter().map(|t| t.id).collect();
        assert_eq!(ids, ["1", "3", "2"]);
        assert_eq!(crate::mood::matches(&s, 2, 2).len(), 2);
        assert!(crate::mood::matches(&s, 0, 9).is_empty());
    }

    /// One add-on that never answers must not hold back the one that did.
    #[tokio::test]
    async fn a_silent_addon_keeps_nobody_waiting() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = l.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = s.read(&mut buf).await.unwrap();
                    if String::from_utf8_lossy(&buf[..n]).contains("/silent") {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                    }
                    let body = r#"{"id":"a","name":"A","types":["movie"],"resources":["catalog"],"catalogs":[{"type":"movie","id":"top","name":"Top"}]}"#;
                    let _ = s.write_all(format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
                });
            }
        });
        let dir = std::env::temp_dir().join(format!("mawj-silent-{}", std::process::id()));
        let urls = [format!("http://{at}/silent/manifest.json"), format!("http://{at}/good/manifest.json")];
        let began = Instant::now();
        let mut rx = manifests(&Net::new().unwrap(), &DiskCache::new(dir.clone()), &urls);
        let (told, _) = first_told(&mut rx, 2).await;
        assert!(began.elapsed() < Duration::from_secs(3));
        assert_eq!(told.iter().map(|t| (t.place, t.result.is_ok())).collect::<Vec<_>>(), [(1, true)]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A small local server: rows arrive as they are ready, and a failing row stops nothing.
    #[tokio::test]
    async fn rows_arrive_one_by_one_and_a_failure_is_contained() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        static BUSY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = l.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = s.read(&mut buf).await.unwrap();
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let (code, body) = if req.contains("/slow") {
                        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                        ("200 OK", r#"{"metas":[{"id":"s","type":"movie","name":"S"}]}"#)
                    } else if req.contains("/busy") && BUSY.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 3 {
                        ("429 Too Many Requests", "")
                    } else if req.contains("/bad") {
                        ("404 Not Found", "")
                    } else {
                        ("200 OK", r#"{"metas":[{"id":"f","type":"movie","name":"F"}]}"#)
                    };
                    let a = format!("HTTP/1.1 {code}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                    let _ = s.write_all(a.as_bytes()).await;
                });
            }
        });
        let rows = ["slow", "bad", "fast", "busy"]
            .iter()
            .map(|p| RowRequest { key: p.to_string(), title: p.to_string(), kind: "movie".into(), url: format!("http://{at}/{p}"), from: String::new() })
            .collect();
        let mut rx = stream_rows(&Net::new().unwrap(), rows);
        let mut order = Vec::new();
        while let Some((i, r)) = rx.recv().await {
            order.push((i, r.is_ok()));
        }
        assert_eq!(order.len(), 4);
        // The busy one said «too many» three times and still came in the end.
        assert_eq!(order.last(), Some(&(3, true)));
        assert!(order.contains(&(1, false)) && order.contains(&(2, true)));
    }
}
