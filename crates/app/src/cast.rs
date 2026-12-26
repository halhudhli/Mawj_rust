//! «البث للشاشة» from the player: the television plays, and the player's own buttons and time line
//! are its remote control. When it ends there, the film goes on here from the same place.

use crate::cinema::Shown;
use crate::{later, on_screen, tablet, App, Choice};
use mawj_core::cast::{self, Film, Order, Screen, State, Tongue};
use mawj_core::relay::{self, Kept, Relay};
use mawj_core::subtitles;
use mawj_player::Command;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

const PATIENCE: Duration = Duration::from_secs(12);
pub const STOP: i32 = -3;

#[derive(Default)]
pub struct Casting {
    screens: Vec<Screen>,
    looking: bool,
    /// Counts films sent and searches made, so late news of an old one is dropped.
    turn: u64,
    pub on: Option<On>,
    /// The next episode goes to the same television once it is open here.
    pub again: Option<Screen>,
}

pub struct On {
    screen: Screen,
    orders: UnboundedSender<Order>,
    state: State,
    begun: bool,
    /// After a move the television tells its old place for a moment.
    moved: Option<Instant>,
}

pub fn wire(ui: &crate::MainWindow) {
    ui.on_film_screens(|| later(|app| app.cast_look()));
}

impl App {
    fn cast_look(&mut self) {
        let c = &mut self.cinema.casting;
        let turn = c.turn + 1;
        c.turn = if c.on.is_some() { c.turn } else { turn };
        c.looking = true;
        c.screens = c.on.iter().map(|o| o.screen.clone()).collect();
        let net = self.net.clone();
        self.rt.spawn(async move {
            let mut found = cast::look(&net, PATIENCE);
            while let Some(s) = found.recv().await {
                on_screen(move |app| {
                    if !app.cinema.casting.screens.iter().any(|o| o.name == s.name && o.place.ip() == s.place.ip()) {
                        // A television that speaks both is listed once, by the better of the two.
                        let same = app.cinema.casting.screens.iter().position(|o| o.place.ip() == s.place.ip());
                        match same {
                            Some(i) if s.tongue == Tongue::Cast && app.cinema.casting.on.is_none() => app.cinema.casting.screens[i] = s,
                            Some(_) => {}
                            None => app.cinema.casting.screens.push(s),
                        }
                    }
                    app.show_screens();
                });
            }
            on_screen(|app| {
                app.cinema.casting.looking = false;
                app.show_screens();
            });
        });
        self.open_screens();
    }

    pub fn screens_list(&self) -> Vec<Choice> {
        let c = &self.cinema.casting;
        let mut out: Vec<Choice> = c.on.iter().map(|_| Choice { id: STOP, title: "إيقاف البث".into(), sub: "يكمل العرض على هذا الجهاز".into(), ..Default::default() }).collect();
        out.extend(c.screens.iter().enumerate().map(|(i, s)| Choice {
            id: i as i32,
            title: s.name.as_str().into(),
            sub: if s.tongue == Tongue::Cast { "Google Cast" } else { "DLNA" }.into(),
            on: c.on.as_ref().is_some_and(|o| o.screen == *s),
            ..Default::default()
        }));
        out
    }

    pub fn screens_empty(&self) -> &'static str {
        if self.cinema.casting.looking { "جارٍ البحث عن الشاشات…" } else { "لم تُعثر على شاشة. يلزم أن تكون الشاشة مضاءة وعلى الشبكة نفسها." }
    }

    pub fn pick_screen(&mut self, id: i32) {
        if id == STOP {
            return self.cast_end(None);
        }
        let Some(s) = self.cinema.casting.screens.get(id.max(0) as usize).cloned() else { return };
        if self.cinema.casting.on.as_ref().is_some_and(|o| o.screen == s) {
            return;
        }
        self.cast_drop();
        self.cast_to(s);
    }

    /// The film from where it is now, with the Arabic subtitle when there is one.
    pub fn cast_to(&mut self, screen: Screen) {
        let (Some(s), Some(r)) = (self.cinema.playing.clone(), self.cinema.request.clone()) else { return };
        let Some(url) = s.url else { return };
        let kind = relay::film_kind(&url, &format!("{}\n{}", s.name, s.about));
        let kept = url.starts_with('/').then(|| PathBuf::from(&url));
        let pieces = kind == "application/x-mpegURL" || kind == "application/dash+xml";
        // A film in pieces names them by their own place, which only its own server knows.
        if pieces && (screen.tongue != Tongue::Cast || !s.headers.is_empty()) {
            return self.toast("لا يمكن بث هذا المصدر، ويستمر التشغيل على هذا الجهاز");
        }
        let c = &self.cinema;
        let words = match c.shown {
            Shown::Added(i) => c.found.get(i).cloned(),
            Shown::Inside(_) => c.found.iter().find(|f| f.language == "ar").cloned(),
            Shown::Nothing => None,
        };
        let start = c.news.position;
        let title = match r.place {
            Some((s, e)) => format!("{} — م{s} ح{e}", r.title.name),
            None => r.title.name.clone(),
        };
        let (picture, delay) = (r.title.poster.clone(), c.delay);
        self.film_send(Command::Pause(true));
        self.save_place();
        let casting = &mut self.cinema.casting;
        casting.turn += 1;
        let turn = casting.turn;
        let (send, mut orders) = tokio::sync::mpsc::unbounded_channel();
        let state = State { busy: true, position: start, duration: self.cinema.news.duration, ..Default::default() };
        casting.on = Some(On { screen: screen.clone(), orders: send, state, begun: false, moved: None });
        let (net, dir) = (self.net.clone(), self.cache.join("subtitles"));
        self.rt.spawn(async move {
            let lost = move |e: String| {
                log::warn!("cast: {e}");
                on_screen(move |app| app.cast_came(turn, State { lost: Some(e), ..Default::default() }))
            };
            let ready = async {
                let host = relay::own_address(screen.place).await.map_err(|e| e.to_string())?;
                let relay = Relay::start(net.clone(), true).await.map_err(|e| e.to_string())?;
                let mut told = None;
                if let Some(f) = words {
                    if let Ok(path) = subtitles::fetch(&net, &dir, &f, "").await {
                        told = std::fs::read_to_string(path).ok().and_then(|t| cast::words_for_screens(&t, delay));
                    }
                }
                let cast = screen.tongue == Tongue::Cast;
                let words = told.map(|(vtt, srt)| {
                    let name = if cast { relay.words(vtt, "text/vtt; charset=utf-8", ".vtt") } else { relay.words(srt, "text/srt; charset=utf-8", ".srt") };
                    relay.address(host, &name)
                });
                let url = match kept {
                    Some(path) => relay.address(host, &relay.near(Arc::new(Kept::new(path).map_err(|e| e.to_string())?), kind, words.clone())),
                    // Google's receivers open a plain address themselves, and go on when the tablet sleeps.
                    None if cast && s.headers.is_empty() && s.torrent.is_none() => url,
                    None => relay.address(host, &relay.far(&url, &s.headers, kind, words.clone())),
                };
                Ok::<_, String>((relay, Film { url, kind: kind.into(), title, picture, words, start }))
            };
            let (_relay, film) = match ready.await {
                Ok(r) => r,
                Err(e) => return lost(e),
            };
            let (done, mut over) = tokio::sync::mpsc::unbounded_channel();
            let there = cast::play(&net, screen, film, move |s| {
                let end = s.lost.is_some() || s.ended;
                on_screen(move |app| app.cast_came(turn, s));
                if end {
                    let _ = done.send(());
                }
            });
            // The relay lives as long as this does.
            loop {
                tokio::select! {
                    o = orders.recv() => {
                        let _ = there.send(o.unwrap_or(Order::Stop));
                        if o.is_none() || o == Some(Order::Stop) {
                            tokio::time::sleep(Duration::from_secs(2)).await;
                            return;
                        }
                    }
                    _ = over.recv() => return,
                }
            }
        });
        self.cast_show();
    }

    /// Orders that belong to the television while it plays.
    pub fn cast_takes(&self, c: &Command) -> bool {
        let Some(on) = &self.cinema.casting.on else { return false };
        let order = match c {
            Command::Pause(p) => Order::Pause(*p),
            Command::Seek(t) => Order::Seek(*t),
            _ => return false,
        };
        let _ = on.orders.send(order);
        true
    }

    pub fn cast_on(&self) -> bool {
        self.cinema.casting.on.is_some()
    }

    pub fn cast_moved(&mut self) {
        if let Some(on) = &mut self.cinema.casting.on {
            on.moved = Some(Instant::now());
        }
    }

    fn cast_came(&mut self, turn: u64, s: State) {
        if self.cinema.casting.turn != turn {
            return;
        }
        let Some(on) = &mut self.cinema.casting.on else { return };
        if s.lost.is_some() {
            let said = if on.begun { "انتهى البث، ويستمر التشغيل على هذا الجهاز" } else { "تعذّر على الشاشة تشغيل المصدر، ويستمر التشغيل على هذا الجهاز" };
            return self.cast_end(Some(said));
        }
        on.begun |= s.loaded;
        on.state = s;
        if on.moved.is_some_and(|t| t.elapsed() < Duration::from_millis(2500)) {
            on.state.position = self.cinema.news.position;
        }
        self.cast_show();
        self.tools_tick();
        if self.cinema.casting.on.as_ref().is_some_and(|o| o.state.ended) {
            // It ended there: here it stands at its end too, and the next episode goes the same way.
            self.save_place();
            self.cinema.casting.again = self.cast_drop();
            self.film_send(Command::Seek(self.cinema.news.duration));
            self.show_news();
        } else {
            self.save_now_and_then();
        }
    }

    /// The television's state in the player's own words.
    fn cast_show(&mut self) {
        if let Some(on) = &self.cinema.casting.on {
            let n = &mut self.cinema.news;
            n.position = on.state.position;
            if on.state.duration > 1.0 {
                n.duration = on.state.duration;
            }
            (n.paused, n.busy, n.ended) = (on.state.paused, on.state.busy, on.state.ended);
            n.buffered = 0.0;
            n.percent = 0;
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_film_screen(self.cinema.casting.on.as_ref().map(|o| o.screen.name.as_str()).unwrap_or_default().into());
        }
        self.show_news();
    }

    /// Stops it there without going on here.
    pub fn cast_drop(&mut self) -> Option<Screen> {
        let on = self.cinema.casting.on.take()?;
        self.cinema.casting.turn += 1;
        let _ = on.orders.send(Order::Stop);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_film_screen("".into());
        }
        Some(on.screen)
    }

    fn cast_end(&mut self, said: Option<&str>) {
        self.save_place();
        if self.cast_drop().is_none() {
            return;
        }
        let at = self.cinema.news.position;
        (self.cinema.news.paused, self.cinema.news.busy) = (false, false);
        self.film_send(Command::Seek(at));
        self.film_send(Command::Pause(false));
        self.show_news();
        if let Some(s) = said {
            self.toast(s);
        }
    }

    // ------------------------------------------------------------ a subtitle from the tablet

    pub fn subtitle_from_file(&mut self) {
        let was_playing = !self.cinema.news.paused;
        let number = self.cinema.number;
        self.film_send(Command::Pause(true));
        // The system's file window must not turn the film into a floating one.
        tablet::float(false, false);
        self.pick_then("file", move |app, file| {
            tablet::float(false, app.settings.float_on_leave);
            if app.cinema.number != number || app.cinema.player.is_none() {
                return;
            }
            if was_playing {
                app.film_send(Command::Pause(false));
            }
            let Some(file) = file else { return };
            let got = std::fs::read(&file).map_err(|e| e.to_string()).and_then(|b| subtitles::from_file(&b, &app.cache.join("subtitles")));
            match got {
                Ok(f) => app.take_subtitle(f),
                Err(e) => app.toast(if e.contains("ترجمة") { &e } else { "تعذّر فتح هذا الملف" }),
            }
        });
    }

    pub fn take_subtitle(&mut self, f: subtitles::Found) {
        let c = &mut self.cinema;
        let at = c.found.iter().position(|o| o.url == f.url).unwrap_or_else(|| {
            c.found.push(f.clone());
            c.found.len() - 1
        });
        c.language = f.language;
        self.pick_subtitle(crate::cinema::ADDED + at as i32, true);
        self.toast("أُضيفت الترجمة من الملف");
    }

    fn show_screens(&self) {
        self.show_list_if(crate::tools::List::Screens);
    }

    fn open_screens(&mut self) {
        self.open_list(crate::tools::List::Screens);
    }
}
