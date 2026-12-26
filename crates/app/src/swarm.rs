//! Torrents in the app: asking once before the first, waiting for one, and telling how it goes.

use crate::{later, on_screen, tablet, App};
use mawj_core::debrid::{self, House};
use mawj_core::streams::size_label;
use mawj_core::swarm::{self, speed_label, Going, Swarm, Torrent, Trouble};
use mawj_player::Command;
use slint::{Timer, TimerMode};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[derive(Default)]
pub struct Swarms {
    /// The paid service that is opening the source now.
    house: Option<House>,
    engine: Arc<tokio::sync::Mutex<Option<(bool, Arc<Swarm>)>>>,
    /// The same, once it stands, for looking at how it goes.
    now: Option<Arc<Swarm>>,
    task: Option<tokio::task::JoinHandle<()>>,
    clock: Timer,
    /// The source that was pressed before torrents were allowed.
    wish: Option<i32>,
    going: Option<Going>,
    warned: bool,
}

pub fn wire(ui: &crate::MainWindow, app: &App) {
    ui.on_torrent_answer(|yes| later(move |app| app.torrent_answer(yes)));
    // What was left when the app was last closed.
    let dir = folder(&app.dir);
    app.rt.spawn_blocking(move || swarm::clear(&dir));
}

pub fn folder(dir: &Path) -> PathBuf {
    dir.join("torrents")
}

/// What it holds on the device, not how long its files say they are.
pub fn weight(dir: &Path) -> u64 {
    let Ok(all) = std::fs::read_dir(dir) else { return 0 };
    all.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => weight(&e.path()),
            #[cfg(unix)]
            Ok(m) => std::os::unix::fs::MetadataExt::blocks(&m) * 512,
            _ => 0,
        })
        .sum()
}

fn free(dir: &Path) -> Option<u64> {
    let path = std::ffi::CString::new(dir.to_str()?).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: a path that ends as it should and a place for the answer.
    (unsafe { libc::statvfs(path.as_ptr(), &mut s) } == 0).then(|| (s.f_bavail as u64).saturating_mul(s.f_frsize as u64))
}

fn says(t: &Trouble) -> String {
    match t {
        Trouble::Nobody => "لم يُعثر على من يشارك هذا التورنت. يُختار مصدر آخر.".into(),
        Trouble::NoFilm => "لا يوجد ملف فيديو في هذا التورنت".into(),
        Trouble::NoRoom(needs, has) => format!("يحتاج هذا المصدر إلى {}، والمتاح على الجهاز {}", size_label(*needs), size_label(*has)),
        Trouble::Other(_) => "تعذّر تشغيل هذا التورنت. يُختار مصدر آخر.".into(),
    }
}

impl App {
    /// True when the owner has to be asked first.
    pub fn torrent_asks(&mut self, source: Option<i32>) -> bool {
        if self.settings.torrents {
            return false;
        }
        self.swarms.wish = source;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_torrent_ask(true);
        }
        true
    }

    fn torrent_answer(&mut self, yes: bool) {
        let wish = self.swarms.wish.take();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_torrent_ask(false);
        }
        if !yes {
            return;
        }
        self.settings.torrents = true;
        self.save_settings();
        self.show_settings();
        match wish {
            Some(id) => self.play_source(id),
            None => self.toast("يعمل التورنت الآن"),
        }
    }

    /// The owner's service gives an address in place of the torrent.
    pub fn debrid_play(&mut self, number: u64, (house, key): (House, String), t: Torrent, place: Option<(i32, i32)>, start: f64) {
        self.torrent_rest();
        self.film_send(Command::Pause(true));
        self.swarms.house = Some(house);
        self.show_news();
        let net = self.net.clone();
        self.swarms.task = Some(self.rt.spawn(async move {
            let got = debrid::open(&net, house, &key, &t, place).await;
            on_screen(move |app| {
                app.swarms.house = None;
                if app.cinema.number != number || app.cinema.playing.is_none() {
                    return;
                }
                match got {
                    Ok(url) => {
                        // From here on it is an address like any other.
                        if let Some(s) = &mut app.cinema.playing {
                            (s.torrent, s.url) = (None, Some(url.clone()));
                        }
                        app.film_send(Command::Load { number, url, headers: Vec::new(), start, audio: String::new() });
                    }
                    Err(debrid::Trouble::NotReady) if app.settings.torrents => {
                        app.toast(&format!("غير محفوظ في {}، ويُشغَّل من المشاركين", house.name()));
                        app.torrent_play(number, t, start);
                    }
                    Err(e) => {
                        log::warn!("{}: {e:?}", house.name());
                        app.cinema.news.busy = false;
                        app.cinema.news.error = Some(e.says(house));
                        app.show_news();
                    }
                }
            });
        }));
    }

    pub fn debrid_wait(&self) -> Option<String> {
        self.swarms.house.map(|h| format!("يُجهَّز المصدر في {}…", h.name()))
    }

    /// How far a film of a machine at home was watched is kept there too.
    pub fn server_told(&self) {
        let Some(url) = self.cinema.playing.as_ref().and_then(|s| s.url.clone()) else { return };
        let Some(s) = self.ties().servers.into_iter().find(|s| s.owns(&url)) else { return };
        let (net, at, ended) = (self.net.clone(), self.cinema.news.position, self.cinema.news.ended);
        self.rt.spawn(async move { s.told(&net, &url, at, ended).await });
    }

    /// Opens the torrent, then plays from the address it is given.
    pub fn torrent_play(&mut self, number: u64, t: Torrent, start: f64) {
        self.torrent_rest();
        self.film_send(Command::Pause(true));
        if !self.swarms.warned && tablet::metered() {
            self.swarms.warned = true;
            self.toast("الاتصال الحالي محدود البيانات، والتورنت يستهلك حجماً كبيراً");
        }
        let (net, dir, share, shelf) = (self.net.clone(), folder(&self.dir), self.settings.share_torrents, self.swarms.engine.clone());
        self.swarms.going = None;
        self.swarms.task = Some(self.rt.spawn(async move {
            let engine = {
                let mut shelf = shelf.lock().await;
                if let Some((_, old)) = shelf.take_if(|e| e.0 != share) {
                    old.stop().await;
                }
                match shelf.as_ref() {
                    Some(e) => Ok(e.1.clone()),
                    None => Swarm::start(dir.clone(), share).await.map(|s| {
                        let s = Arc::new(s);
                        *shelf = Some((share, s.clone()));
                        s
                    }),
                }
            };
            let got = match engine {
                Err(e) => Err(Trouble::Other(e)),
                Ok(s) => {
                    let known = s.clone();
                    on_screen(move |app| app.swarms.now = Some(known));
                    s.open(&net, &t, &|| free(&dir)).await
                }
            };
            on_screen(move |app| app.torrent_came(number, got, start));
        }));
        self.swarms.clock.start(TimerMode::Repeated, Duration::from_secs(1), || {
            crate::with_app(|app| app.torrent_tick());
        });
    }

    fn torrent_came(&mut self, number: u64, got: Result<(String, u64), Trouble>, start: f64) {
        if self.cinema.number != number || !self.torrent_on() {
            return;
        }
        match got {
            Ok((url, size)) => {
                let Some(s) = &mut self.cinema.playing else { return };
                s.url = Some(url.clone());
                s.size = Some(size);
                self.film_send(Command::Load { number, url, headers: Vec::new(), start, audio: String::new() });
            }
            Err(e) => {
                log::warn!("torrent: {e:?}");
                self.swarms.clock.stop();
                self.cinema.news.busy = false;
                self.cinema.news.error = Some(says(&e));
                self.show_news();
            }
        }
    }

    pub fn torrent_on(&self) -> bool {
        self.cinema.playing.as_ref().is_some_and(|s| s.torrent.is_some())
    }

    fn torrent_tick(&mut self) {
        let Some(engine) = self.swarms.now.clone().filter(|_| self.torrent_on()) else { return };
        self.swarms.going = engine.going();
        let n = &self.cinema.news;
        if let Some(g) = &self.swarms.going {
            // A television reads it by itself, from where this device does not see.
            engine.pace(swarm::pace_for(g, n.position, n.duration, n.busy || !n.loaded || self.cast_on()));
        }
        if n.busy || !n.loaded || self.ui.upgrade().is_some_and(|ui| ui.get_film_panel() != 0) {
            self.show_news();
        }
    }

    /// Beside «جارٍ التحميل», and alone before the film opens.
    pub fn torrent_wait(&self) -> Option<String> {
        if !self.torrent_on() {
            return None;
        }
        Some(match &self.swarms.going {
            None => "يُبحث عن المشاركين في التورنت…".into(),
            Some(g) if g.live == 0 => "يُتصل بالمشاركين…".into(),
            Some(g) => format!("المشاركون {}  ·  {}", g.live, speed_label(g.down)),
        })
    }

    pub fn torrent_details(&self) -> String {
        let Some(g) = self.swarms.going.filter(|_| self.torrent_on()) else { return String::new() };
        format!("المشاركون {}  ·  يصل {}  ·  يُرسل {}  ·  وصل {}%", g.live, speed_label(g.down), speed_label(g.up), g.got * 100 / g.size.max(1))
    }

    /// Nothing comes and nothing goes once the film is left.
    pub fn torrent_rest(&mut self) {
        self.swarms.clock.stop();
        self.swarms.going = None;
        self.swarms.house = None;
        if let Some(t) = self.swarms.task.take() {
            t.abort();
        }
        if let Some(engine) = self.swarms.now.clone() {
            self.rt.spawn(async move { engine.rest().await });
        }
    }

    /// With the other files that can be fetched again.
    pub fn torrent_clear(&mut self) {
        if self.torrent_on() {
            return;
        }
        self.torrent_rest();
        self.swarms.now = None;
        let (shelf, dir) = (self.swarms.engine.clone(), folder(&self.dir));
        self.rt.spawn(async move {
            if let Some((_, engine)) = shelf.lock().await.take() {
                engine.stop().await;
            }
            swarm::clear(&dir);
        });
    }
}
