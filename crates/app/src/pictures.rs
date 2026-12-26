//! A stack of picture requests: the newest is served first, because it is what is on screen now.

use mawj_core::cache::DiskCache;
use mawj_core::net::Net;
use mawj_core::picture::{contain, cover, snug, Pixels};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

const WORKERS: usize = 16;
/// A server that kept us waiting this many times is left alone for a while.
const PATIENCE: u32 = 3;
const REST: Duration = Duration::from_secs(60);
fn shape(bytes: &[u8], width: u32, height: u32, radius: f32, whole: bool) -> Result<Pixels, String> {
    if whole && radius < 0.0 {
        return snug(bytes, width, height);
    }
    if whole { contain(bytes, width, height) } else { cover(bytes, width, height, radius) }
}

pub struct Job {
    /// Tried in order until one gives a picture.
    pub urls: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub radius: f32,
    /// A logo: kept whole instead of filling its place. With a radius below nothing it is given no
    /// more width than it needs.
    pub whole: bool,
    pub done: Box<dyn FnOnce(Option<Pixels>) + Send>,
}

pub struct Pictures {
    stack: Mutex<Vec<Job>>,
    bell: Notify,
    slow: Mutex<HashMap<String, (u32, Instant)>>,
    pub disk: DiskCache,
}

impl Pictures {
    pub fn start(rt: &tokio::runtime::Runtime, net: Net, disk: DiskCache) -> Arc<Pictures> {
        let me = Arc::new(Pictures { stack: Mutex::new(Vec::new()), bell: Notify::new(), slow: Default::default(), disk });
        for _ in 0..WORKERS {
            let (me, net) = (me.clone(), net.clone());
            rt.spawn(async move {
                loop {
                    let job = me.stack.lock().unwrap_or_else(|e| e.into_inner()).pop();
                    match job {
                        Some(job) => me.serve(&net, job).await,
                        None => me.bell.notified().await,
                    }
                }
            });
        }
        me
    }

    pub fn ask(&self, job: Job) {
        self.stack.lock().unwrap_or_else(|e| e.into_inner()).push(job);
        self.bell.notify_one();
    }

    fn resting(&self, host: &str) -> bool {
        let slow = self.slow.lock().unwrap_or_else(|e| e.into_inner());
        slow.get(host).is_some_and(|(n, at)| *n >= PATIENCE && at.elapsed() < REST)
    }

    fn remember(&self, host: String, late: bool) {
        let mut slow = self.slow.lock().unwrap_or_else(|e| e.into_inner());
        if late {
            let s = slow.entry(host).or_insert((0, Instant::now()));
            *s = (s.0 + 1, Instant::now());
        } else {
            slow.remove(&host);
        }
    }

    async fn serve(&self, net: &Net, job: Job) {
        let Job { urls, width, height, radius, whole, done } = job;
        let mut picture = None;
        for url in urls {
            // One of the tablet's own.
            if let Some(path) = url.strip_prefix("file:").map(String::from) {
                let made = tokio::task::spawn_blocking(move || shape(&std::fs::read(path).ok()?, width, height, radius, whole).ok());
                if let Ok(Some(p)) = made.await {
                    picture = Some(p);
                    break;
                }
                continue;
            }
            let (disk, key) = (self.disk.clone(), url.clone());
            let kept = tokio::task::spawn_blocking(move || {
                let found = shape(&disk.get(&key)?, width, height, radius, whole).ok();
                if found.is_none() {
                    disk.remove(&key);
                }
                found
            });
            if let Ok(Some(p)) = kept.await {
                picture = Some(p);
                break;
            }
            let host = url.split('/').nth(2).unwrap_or("").to_string();
            if self.resting(&host) {
                continue;
            }
            let got = net.picture(&url).await;
            self.remember(host, matches!(got, Err((_, true))));
            let Ok(bytes) = got else { continue };
            let disk = self.disk.clone();
            let made = tokio::task::spawn_blocking(move || {
                let p = shape(&bytes, width, height, radius, whole).ok()?;
                disk.put(&url, &bytes);
                Some(p)
            });
            if let Ok(Some(p)) = made.await {
                picture = Some(p);
                break;
            }
        }
        done(picture);
    }
}
