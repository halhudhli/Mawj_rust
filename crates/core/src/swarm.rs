//! Torrents. A film is played while its pieces come from the others who have it; what plays it is
//! given an ordinary address on this device and knows nothing of the rest.

use crate::net::Net;
use crate::relay::{film_kind, Opening, Pour, Relay};
use librqbit::api::TorrentIdOrHash;
use librqbit::limits::LimitsConfig;
use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, ConnectionOptions, DhtSessionConfig, ManagedTorrent, Session, SessionOptions};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncSeekExt;

/// What an add-on says of a torrent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Torrent {
    pub hash: String,
    /// Which of its files, when the add-on knows.
    pub index: Option<usize>,
    pub file: String,
    pub trackers: Vec<String>,
}

/// Those who tell who else has a torrent. Only plain addresses: the library has no safe ones here.
const TRACKERS: [&str; 8] = [
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://tracker.theoks.net:6969/announce",
    "udp://tracker.qu.ax:6969/announce",
    "udp://tracker.bluefrog.pw:2710/announce",
    "udp://exodus.desync.com:6969/announce",
];

const NAMED_WITHIN: Duration = Duration::from_secs(75);
/// What others are given at most, so that watching always comes first.
const GIVEN: u32 = 512 << 10;
const FILMS: [&str; 10] = ["mkv", "mp4", "avi", "webm", "ts", "m2ts", "m4v", "mov", "wmv", "mpg"];

/// Forty letters of a hash, from itself or from a magnet address.
pub fn hash(said: &str) -> Option<String> {
    let s = said.trim().to_lowercase();
    let s = s.split_once("btih:").map_or(s.as_str(), |x| x.1.split('&').next().unwrap_or(""));
    (s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| s.to_string())
}

pub(crate) fn is_film(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| FILMS.contains(&e.to_lowercase().as_str()))
}

/// The file that was meant: the add-on's own number, then its name, then the longest film.
fn choose(files: &[(String, u64)], want: &Torrent) -> Option<usize> {
    let end = |n: &str| n.rsplit(['/', '\\']).next().unwrap_or(n).to_lowercase();
    if let Some(i) = want.index.filter(|i| files.get(*i).is_some_and(|f| is_film(&f.0))) {
        return Some(i);
    }
    let named = (!want.file.is_empty()).then(|| files.iter().position(|f| is_film(&f.0) && end(&f.0) == end(&want.file))).flatten();
    named.or_else(|| (0..files.len()).filter(|i| is_film(&files[*i].0)).max_by_key(|i| files[*i].1))
}

/// How it goes, for whoever waits.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Going {
    /// Connected to, out of all those heard of.
    pub live: usize,
    pub known: usize,
    /// Bytes a second.
    pub down: u64,
    pub up: u64,
    pub got: u64,
    pub size: u64,
}

pub fn speed_label(bytes: u64) -> String {
    if bytes >= 1_000_000 { format!("{:.1} م.ب/ث", bytes as f64 / 1e6) } else { format!("{} ك.ب/ث", bytes / 1000) }
}

#[derive(Debug, PartialEq)]
pub enum Trouble {
    /// Nobody answered with what is in it.
    Nobody,
    NoFilm,
    /// What it needs and what there is, in bytes.
    NoRoom(u64, u64),
    Other(String),
}

/// How much the device can still hold, asked after the last film has made way.
pub type Room<'a> = &'a (dyn Fn() -> Option<u64> + Send + Sync);

struct Film {
    handle: Arc<ManagedTorrent>,
    file: usize,
    size: u64,
}

impl Pour for Film {
    fn length(&self) -> u64 {
        self.size
    }

    fn from(&self, at: u64) -> Opening {
        let (handle, file) = (self.handle.clone(), self.file);
        Box::pin(async move {
            let mut s = handle.stream(file).await.map_err(std::io::Error::other)?;
            s.seek(std::io::SeekFrom::Start(at)).await?;
            Ok(Box::new(s) as Box<dyn tokio::io::AsyncRead + Send + Unpin>)
        })
    }
}

struct Open {
    hash: String,
    file: usize,
    size: u64,
    handle: Arc<ManagedTorrent>,
    address: String,
    _relay: Relay,
}

/// One torrent at a time. The last one stays on the device until another is opened or the app
/// starts anew, so that going back to it does not begin again.
pub struct Swarm {
    session: Arc<Session>,
    dir: PathBuf,
    open: tokio::sync::Mutex<Option<Open>>,
    /// The same, for those who cannot wait.
    now: std::sync::Mutex<Option<Arc<ManagedTorrent>>>,
}

/// Whatever an earlier run left.
pub fn clear(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

impl Swarm {
    pub async fn start(dir: PathBuf, share: bool) -> Result<Swarm, String> {
        Swarm::with(dir, share, true).await
    }

    async fn with(dir: PathBuf, share: bool, wide: bool) -> Result<Swarm, String> {
        clear(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let old = std::net::UdpSocket::bind("[::]:0").is_err();
        let make = |dht: bool| SessionOptions {
            ipv4_only: old,
            dht: dht.then(|| DhtSessionConfig { bootstrap_addrs: None, port: None, persistence: None }),
            // Nobody is let in: the device only goes out to others.
            listen: None,
            connect: Some(ConnectionOptions::default()),
            persistence: None,
            ratelimits: LimitsConfig { upload_bps: NonZeroU32::new(GIVEN), download_bps: None },
            disable_upload: !share,
            disable_local_service_discovery: true,
            peer_limit: Some(80),
            client_name_and_version: Some("Mawj".into()),
            ..Default::default()
        };
        // Some networks give no way to ask everybody; the trackers are still there.
        let mut last = String::new();
        for dht in [true, false].into_iter().filter(|d| wide || !d) {
            match Session::new_with_opts(dir.clone(), make(dht)).await {
                Ok(session) => return Ok(Swarm { session, dir, open: Default::default(), now: Default::default() }),
                Err(e) => last = format!("{e:#}"),
            }
            log::warn!("torrents did not begin (open table {dht}): {last}");
        }
        Err(last)
    }

    /// Finds out what is in the torrent, begins the film of it and gives the address it plays from.
    pub async fn open(&self, net: &Net, want: &Torrent, room: Room<'_>) -> Result<(String, u64), Trouble> {
        self.begin(net, want, room, None).await
    }

    async fn begin(&self, net: &Net, want: &Torrent, room: Room<'_>, peers: Option<Vec<std::net::SocketAddr>>) -> Result<(String, u64), Trouble> {
        let mut open = self.open.lock().await;
        let other = |e: anyhow::Error| Trouble::Other(format!("{e:#}"));
        // The same film again goes on from what is here.
        if let Some(o) = open.as_ref().filter(|o| o.hash == want.hash && (want.index == Some(o.file) || want.index.is_none() && want.file.is_empty())) {
            if o.handle.is_paused() {
                self.session.unpause(&o.handle).await.map_err(other)?;
            }
            self.session.ratelimits.set_download_bps(None);
            return Ok((o.address.clone(), o.size));
        }
        *open = None;
        *self.now.lock().unwrap_or_else(|e| e.into_inner()) = None;
        // Every one, so that what was left half way does not go on unseen.
        for h in self.all() {
            let folder = h.output_folder().to_path_buf();
            let _ = self.session.delete(TorrentIdOrHash::Id(h.id()), true).await;
            if folder.starts_with(&self.dir) && folder != self.dir {
                clear(&folder);
            }
        }
        self.session.ratelimits.set_download_bps(None);
        let mut trackers: Vec<String> = want.trackers.iter().filter(|t| t.starts_with("udp://") || t.starts_with("http://")).cloned().collect();
        trackers.extend(TRACKERS.iter().map(|t| t.to_string()).filter(|t| !want.trackers.contains(t)));
        if peers.is_some() {
            trackers.clear();
        }
        let ask = self.session.add_torrent(
            AddTorrent::from_url(format!("magnet:?xt=urn:btih:{}{}", want.hash, trackers.iter().map(|t| format!("&tr={}", escaped(t))).collect::<String>())),
            Some(AddTorrentOptions { list_only: true, initial_peers: peers, disable_trackers: trackers.is_empty(), ..Default::default() }),
        );
        let list = match tokio::time::timeout(NAMED_WITHIN, ask).await {
            Err(_) => return Err(Trouble::Nobody),
            Ok(Err(e)) => return Err(other(e)),
            Ok(Ok(AddTorrentResponse::ListOnly(l))) => l,
            Ok(Ok(_)) => return Err(Trouble::Other("an answer of another kind".into())),
        };
        let files: Vec<(String, u64)> = list.info.iter_file_details().map(|f| (f.filename.to_string(), f.len)).collect();
        let file = choose(&files, want).ok_or(Trouble::NoFilm)?;
        let size = files[file].1;
        if let Some(room) = room().filter(|r| *r < size + (200 << 20)) {
            return Err(Trouble::NoRoom(size, room));
        }
        log::info!("torrent: file {} of {}, {} bytes, {} others so far", file + 1, files.len(), size, list.seen_peers.len());
        let handle = self
            .session
            .add_torrent(
                AddTorrent::from_bytes(list.torrent_bytes),
                Some(AddTorrentOptions {
                    only_files: Some(vec![file]),
                    overwrite: true,
                    output_folder: Some(self.dir.join(&want.hash).display().to_string()),
                    initial_peers: Some(list.seen_peers),
                    disable_trackers: trackers.is_empty(),
                    trackers: Some(trackers),
                    ..Default::default()
                }),
            )
            .await
            .map_err(other)?
            .into_handle()
            .ok_or_else(|| Trouble::Other("nothing was begun".into()))?;
        handle.wait_until_initialized().await.map_err(other)?;
        let relay = Relay::start(net.clone(), false).await.map_err(|e| Trouble::Other(e.to_string()))?;
        let name = relay.near(Arc::new(Film { handle: handle.clone(), file, size }), film_kind(&files[file].0, ""), None);
        let address = relay.address([127, 0, 0, 1].into(), &name);
        *self.now.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle.clone());
        *open = Some(Open { hash: want.hash.clone(), file, size, handle, address: address.clone(), _relay: relay });
        Ok((address, size))
    }

    /// Nothing comes and nothing goes while nobody watches.
    pub async fn rest(&self) {
        let _open = self.open.lock().await;
        for h in self.all().into_iter().filter(|h| !h.is_paused()) {
            if let Err(e) = self.session.pause(&h).await {
                log::warn!("the torrent did not rest: {e:#}");
            }
        }
    }

    fn all(&self) -> Vec<Arc<ManagedTorrent>> {
        self.session.with_torrents(|all| all.map(|t| t.1.clone()).collect())
    }

    pub fn going(&self) -> Option<Going> {
        let h = self.now.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
        let s = h.stats();
        let mut g = Going { got: s.progress_bytes, size: s.total_bytes, ..Default::default() };
        if let Some(l) = &s.live {
            let p = &l.snapshot.peer_stats;
            (g.live, g.known) = (p.live as usize, p.seen as usize);
            let speed = |mib: f64| (mib * 1_048_576.0) as u64;
            (g.down, g.up) = (speed(l.download_speed.mbps), speed(l.upload_speed.mbps));
        }
        Some(g)
    }

    /// Bytes a second at most, or as fast as it can.
    pub fn pace(&self, most: Option<u32>) {
        self.session.ratelimits.set_download_bps(most.and_then(NonZeroU32::new));
    }

    pub async fn stop(&self) {
        *self.now.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.open.lock().await = None;
        self.session.stop().await;
        clear(&self.dir);
    }
}

/// How fast the rest may come. What is already here and not yet seen decides: with minutes of the
/// film at hand it only has to keep up, so that leaving in the middle has not cost all of it.
pub fn pace_for(g: &Going, position: f64, duration: f64, waiting: bool) -> Option<u32> {
    if waiting || duration < 60.0 || g.size == 0 {
        return None;
    }
    let second = g.size as f64 / duration;
    let ahead = g.got as f64 - position * second;
    let enough = (second * 480.0).max(250e6);
    (ahead > enough).then(|| (second * 1.5).clamp(400e3, 40e6) as u32)
}

fn escaped(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_and_files() {
        let h = "08ADA5A7A6183AAE1E09D831DF6748D566095A10";
        assert_eq!(hash(h).as_deref(), Some("08ada5a7a6183aae1e09d831df6748d566095a10"));
        assert_eq!(hash(&format!("magnet:?xt=urn:btih:{h}&dn=x")), hash(h));
        assert_eq!(hash("abc"), None);
        let files = [("a/Show.S01E01.mkv".to_string(), 50), ("a/Show.S01E02.mkv".into(), 60), ("a/sample.txt".into(), 900)];
        let t = |index, file: &str| Torrent { index, file: file.into(), ..Default::default() };
        assert_eq!(choose(&files, &t(Some(0), "")), Some(0));
        assert_eq!(choose(&files, &t(Some(2), "show.s01e01.mkv")), Some(0));
        assert_eq!(choose(&files, &t(None, "")), Some(1));
        assert_eq!(choose(&files[2..], &t(None, "")), None);
    }

    #[test]
    fn paces() {
        let g = Going { got: 1_000_000_000, size: 4_000_000_000, ..Default::default() };
        assert_eq!(pace_for(&g, 0.0, 7200.0, false), Some(833_333));
        assert_eq!(pace_for(&g, 0.0, 7200.0, true), None);
        assert_eq!(pace_for(&g, 1800.0, 7200.0, false), None);
    }

    /// One session gives, the other plays from it through the ordinary address.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn plays_from_another() {
        let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let all: Vec<u8> = (0..3_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        std::fs::write(from.path().join("Film.mkv"), &all).unwrap();
        std::fs::write(from.path().join("Read me.txt"), b"hello").unwrap();
        let giver = Session::new_with_opts(
            from.path().into(),
            SessionOptions {
                dht: None,
                ipv4_only: true,
                persistence: None,
                disable_local_service_discovery: true,
                listen: Some(librqbit::ListenerOptions { listen_addr: (std::net::Ipv4Addr::LOCALHOST, 16_731).into(), ..Default::default() }),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let made = librqbit::create_torrent(from.path(), librqbit::CreateTorrentOptions { piece_length: Some(65_536), ..Default::default() }, &librqbit::spawn_utils::BlockingSpawner::new(2)).await.unwrap();
        let hash = made.info_hash().as_string();
        giver
            .add_torrent(AddTorrent::from_bytes(made.as_bytes().unwrap()), Some(AddTorrentOptions { overwrite: true, output_folder: Some(from.path().display().to_string()), ..Default::default() }))
            .await
            .unwrap()
            .into_handle()
            .unwrap()
            .wait_until_completed()
            .await
            .unwrap();
        let net = Net::new().unwrap();
        let swarm = Swarm::with(to.path().join("t"), false, false).await.unwrap();
        let want = Torrent { hash: hash.clone(), ..Default::default() };
        let peers = Some(vec![(std::net::Ipv4Addr::LOCALHOST, 16_731).into()]);
        assert_eq!(swarm.begin(&net, &want, &|| Some(1000), peers.clone()).await, Err(Trouble::NoRoom(3_000_000, 1000)));
        // Left at once: nothing more comes until it is taken up again.
        swarm.pace(Some(200_000));
        let (url, size) = swarm.begin(&net, &want, &|| None, peers.clone()).await.unwrap();
        swarm.pace(Some(200_000));
        tokio::time::sleep(Duration::from_millis(700)).await;
        swarm.rest().await;
        let left = swarm.going().unwrap();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let later = swarm.going().unwrap();
        assert!(left.got < 3_000_000 && later.got == left.got && later.live == 0, "{left:?} {later:?}");
        assert_eq!(swarm.begin(&net, &want, &|| None, peers.clone()).await.unwrap().0, url);
        assert!(url.ends_with(".mkv") && size == 3_000_000);
        let c = reqwest::Client::new();
        // From near the end first, as a player does.
        let part = c.get(&url).header("range", "bytes=2900000-2999999").send().await.unwrap().bytes().await.unwrap();
        assert_eq!(part.to_vec(), all[2_900_000..]);
        assert_eq!(c.get(&url).send().await.unwrap().bytes().await.unwrap().to_vec(), all);
        let g = swarm.going().unwrap();
        // Only the film was fetched, and not what lay beside it.
        assert!(g.got >= 3_000_000 && g.up == 0, "{g:?}");
        swarm.rest().await;
        assert_eq!(swarm.begin(&net, &want, &|| None, peers).await.unwrap().0, url);
        swarm.stop().await;
        assert!(!to.path().join("t").exists());
    }

    /// Against the open network, with a film that is free for everyone (Sintel, Blender Foundation).
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore]
    async fn real_torrent() {
        let dir = tempfile::tempdir().unwrap();
        let swarm = Swarm::start(dir.path().join("t"), false).await.unwrap();
        let begun = std::time::Instant::now();
        match swarm.open(&Net::new().unwrap(), &Torrent { hash: "08ada5a7a6183aae1e09d831df6748d566095a10".into(), ..Default::default() }, &|| None).await {
            Err(e) => println!("BAD torrent {e:?} after {:?}", begun.elapsed()),
            Ok((url, size)) => {
                println!("OK named in {:?}, {size} bytes", begun.elapsed());
                for at in ["bytes=0-2000000", "bytes=100000000-101000000"] {
                    let r = tokio::time::timeout(Duration::from_secs(60), async { reqwest::Client::new().get(&url).header("range", at).send().await.unwrap().bytes().await.unwrap().len() }).await;
                    println!("OK {at}: {r:?} at {:?}, {:?}", begun.elapsed(), swarm.going());
                }
            }
        }
    }
}
