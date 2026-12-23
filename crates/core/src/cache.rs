//! Files on disk. A file is written beside its place and then moved in, so a closed app never
//! leaves half a file behind.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

static SEQ: AtomicU64 = AtomicU64::new(0);

pub fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("part{}", SEQ.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// A stable name for an address (FNV-1a, two passes, so 128 bits).
pub fn name_for(key: &str) -> String {
    let pass = |seed: u64| key.bytes().fold(seed, |h, b| (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3));
    format!("{:016x}{:016x}", pass(0xcbf2_9ce4_8422_2325), pass(0x9e37_79b9_7f4a_7c15))
}

#[derive(Clone)]
pub struct DiskCache {
    dir: PathBuf,
}

impl DiskCache {
    pub fn new(dir: PathBuf) -> DiskCache {
        DiskCache { dir }
    }

    pub fn get(&self, key: &str) -> Option<Vec<u8>> {
        std::fs::read(self.dir.join(name_for(key))).ok()
    }

    /// Only when it was written less than `age` ago.
    pub fn get_newer(&self, key: &str, age: Duration) -> Option<Vec<u8>> {
        let written = std::fs::metadata(self.dir.join(name_for(key))).ok()?.modified().ok()?;
        let old = SystemTime::now().duration_since(written).unwrap_or_default();
        if old <= age { self.get(key) } else { None }
    }

    pub fn put(&self, key: &str, bytes: &[u8]) {
        let _ = write_whole(&self.dir.join(name_for(key)), bytes);
    }

    pub fn remove(&self, key: &str) {
        let _ = std::fs::remove_file(self.dir.join(name_for(key)));
    }

    /// Keeps the folder under `max` bytes by deleting the oldest files first.
    pub fn trim(&self, max: u64) {
        let Ok(list) = std::fs::read_dir(&self.dir) else { return };
        let mut files: Vec<(SystemTime, u64, PathBuf)> = list
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                Some((m.modified().ok()?, m.len(), e.path()))
            })
            .collect();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        files.sort();
        for (_, len, path) in files {
            if total <= max {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                total -= len;
            }
        }
    }

    pub fn size(&self) -> u64 {
        std::fs::read_dir(&self.dir).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
    }

    pub fn clear(&self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The world's certificate authorities as one file, for the player's own network code.
pub fn write_certificates(path: &Path) -> std::io::Result<()> {
    use base64::Engine;
    let mut out = String::new();
    for c in webpki_root_certs::TLS_SERVER_ROOT_CERTS {
        out += "-----BEGIN CERTIFICATE-----\n";
        let line = base64::engine::general_purpose::STANDARD.encode(c.as_ref());
        for part in line.as_bytes().chunks(64) {
            out += std::str::from_utf8(part).unwrap_or_default();
            out.push('\n');
        }
        out += "-----END CERTIFICATE-----\n";
    }
    write_whole(path, out.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_and_trims() {
        let dir = std::env::temp_dir().join(format!("mawj-cache-{}", std::process::id()));
        let c = DiskCache::new(dir.clone());
        c.put("a", &[1; 100]);
        std::thread::sleep(std::time::Duration::from_millis(20));
        c.put("b", &[2; 100]);
        assert_eq!(c.get("a").unwrap().len(), 100);
        c.trim(150);
        assert!(c.get("a").is_none());
        assert!(c.get("b").is_some());
        c.clear();
        assert!(!dir.exists());
        assert_ne!(name_for("a"), name_for("b"));
    }
}
