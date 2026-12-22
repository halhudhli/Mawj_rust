//! A stack of picture requests: the newest is served first, because it is what is on screen now.

use mawj_core::cache::DiskCache;
use mawj_core::net::Net;
use mawj_core::picture::{cover, Pixels};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

const WORKERS: usize = 8;
const DISK_LIMIT: u64 = 300 << 20;

pub struct Job {
    /// Tried in order until one gives a picture.
    pub urls: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub radius: f32,
    pub done: Box<dyn FnOnce(Option<Pixels>) + Send>,
}

pub struct Pictures {
    stack: Mutex<Vec<Job>>,
    bell: Notify,
    pub disk: DiskCache,
}

impl Pictures {
    pub fn start(rt: &tokio::runtime::Runtime, net: Net, disk: DiskCache) -> Arc<Pictures> {
        let me = Arc::new(Pictures { stack: Mutex::new(Vec::new()), bell: Notify::new(), disk });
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
        let disk = me.disk.clone();
        rt.spawn_blocking(move || disk.trim(DISK_LIMIT));
        me
    }

    pub fn ask(&self, job: Job) {
        self.stack.lock().unwrap_or_else(|e| e.into_inner()).push(job);
        self.bell.notify_one();
    }

    async fn serve(&self, net: &Net, job: Job) {
        let Job { urls, width, height, radius, done } = job;
        let mut picture = None;
        for url in urls {
            let (disk, key) = (self.disk.clone(), url.clone());
            let kept = tokio::task::spawn_blocking(move || {
                let found = cover(&disk.get(&key)?, width, height, radius).ok();
                if found.is_none() {
                    disk.remove(&key);
                }
                found
            });
            if let Ok(Some(p)) = kept.await {
                picture = Some(p);
                break;
            }
            let Ok(bytes) = net.get(&url, 15 << 20).await else { continue };
            let disk = self.disk.clone();
            let made = tokio::task::spawn_blocking(move || {
                let p = cover(&bytes, width, height, radius).ok()?;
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
