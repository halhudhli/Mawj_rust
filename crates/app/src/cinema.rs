//! From «مشاهدة» to the end of the film: finding sources, playing one, its subtitles and sound,
//! where it was left, and the episode after it.

use crate::{later, on_screen, tablet, App, Badge, Chip, Choice, Source};
use mawj_core::details;
use mawj_core::{debrid, plugins};
use mawj_core::model::Title;
use mawj_core::streams::{self, Stream};
use mawj_core::subtitles::{self, Found};
use mawj_core::watching::{self, Progress};
use mawj_player::gl::Shared;
use mawj_player::{Aspect, Command, Frame, Options, Player, Snapshot, Style, TrackKind};
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SPEEDS: &[f64] = &[0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
const SAVE_EVERY: Duration = Duration::from_secs(60);
/// A dot between parts, with marks that keep Arabic order even when the parts are Latin.
const DOT: &str = "\u{200F}  ·  \u{200F}";
const NEXT_AT: f64 = 0.99;
/// The places of the add-ons among the answers: a kept copy and the machines at home come before
/// them, and scrapers after.
const ADDONS_FROM: usize = 100;
const SCRAPERS_FROM: usize = 10_000;
const FONT: &str = "IBM Plex Sans Arabic";
const COLORS: &[u32] = &[0xffff_ffff, 0xfff1_dda6, 0xffff_e94a, 0xff8f_e3ff, 0xffa8_f0b0];
/// Subtitles from add-ons are numbered from here; smaller numbers are the file's own tracks.
pub const ADDED: i32 = 100_000;

/// One film or episode to be played.
#[derive(Clone, Debug, Default)]
pub struct Request {
    pub title: Title,
    pub place: Option<(i32, i32)>,
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Nothing,
    Inside(i64),
    Added(usize),
}

pub struct Cinema {
    pub request: Option<Request>,
    /// Counts searches, so a late answer for another title is dropped.
    search: u64,
    asked: usize,
    answered: usize,
    failed: usize,
    streams: Vec<(usize, i32, Stream)>,
    /// Which badges of the owner's list each source has earned.
    pub marks: std::collections::HashMap<i32, Vec<usize>>,
    next_id: i32,
    filter: i32,
    /// Set while the next episode is being prepared: the release to stay with, if any.
    pub auto: Option<Option<String>>,
    /// «المصدر الذكي» will pick for this search, unless the owner is quicker.
    smart: bool,
    /// Torrents a paid service was already asked about.
    looked: std::collections::HashSet<String>,
    list: Rc<VecModel<Source>>,

    screen: Option<Shared>,
    pub player: Option<Player>,
    /// Counts players, so a picture of a closed one is never shown.
    life: u64,
    pub number: u64,
    logged: u64,
    pub playing: Option<Stream>,
    pub news: Snapshot,
    pub news_at: Instant,
    pub found: Vec<Found>,
    finding: bool,
    pub shown: Shown,
    by_hand: bool,
    audio: Option<i64>,
    pub language: String,
    pub delay: f64,
    pub aspect: Aspect,
    speed: f64,
    skip_from: Option<(f64, Instant)>,
    saved: Instant,
    pub next: Option<Request>,
    pub tools: crate::tools::Tools,
    /// Loudness beyond the tablet's own maximum, from 0 to 1.
    pub boost: f32,
    left: bool,
    /// Opened from the downloads: leaving it goes back to where it was opened.
    pub kept: bool,
    next_hidden: bool,
    pub reel: crate::reel::Reel,
    pub casting: crate::cast::Casting,
    /// By two fingers: 1 is the picture as it is.
    zoom: f64,
}

impl Cinema {
    pub fn speed(&self) -> f64 {
        self.speed
    }

    pub fn set_speed(&mut self, s: f64) {
        self.speed = s;
    }

    /// They came with an answer whose sources are about to be numbered.
    fn marked(&mut self, marks: Vec<Vec<usize>>) {
        let from = self.next_id;
        self.marks.extend(marks.into_iter().enumerate().filter(|m| !m.1.is_empty()).map(|(i, m)| (from + 1 + i as i32, m)));
    }
}

impl Default for Cinema {
    fn default() -> Self {
        Cinema {
            request: None,
            search: 0,
            asked: 0,
            answered: 0,
            failed: 0,
            streams: Vec::new(),
            next_id: 0,
            marks: Default::default(),
            filter: 0,
            auto: None,
            smart: false,
            looked: Default::default(),
            list: Default::default(),
            screen: None,
            player: None,
            life: 0,
            number: 0,
            logged: 0,
            playing: None,
            news: Snapshot::default(),
            news_at: Instant::now(),
            found: Vec::new(),
            finding: false,
            shown: Shown::Nothing,
            by_hand: false,
            audio: None,
            language: String::new(),
            delay: 0.0,
            aspect: Aspect::Fit,
            speed: 1.0,
            skip_from: None,
            saved: Instant::now(),
            next: None,
            tools: Default::default(),
            boost: 0.0,
            left: false,
            kept: false,
            next_hidden: false,
            reel: Default::default(),
            casting: Default::default(),
            zoom: 1.0,
        }
    }
}

pub fn wire(ui: &crate::MainWindow, c: &Cinema) {
    ui.set_sources(c.list.clone().into());
    ui.set_film_speeds(ModelRc::new(VecModel::from(SPEEDS.iter().map(|s| speed_label(*s).into()).collect::<Vec<SharedString>>())));
    ui.on_sources_back(|| later(|app| app.leave_sources()));
    ui.on_play_source(|id| later(move |app| app.play_source(id)));
    ui.on_pick_filter(|f| later(move |app| app.pick_filter(f)));
    ui.on_search_again(|| later(|app| app.search_again()));
    ui.on_resized(|| {
        later(|app| {
            app.fit_film();
            app.world_apply();
        })
    });
    ui.on_film_back(|| later(|app| app.leave_film()));
    ui.on_film_toggle(|| later(|app| app.film_toggle()));
    ui.on_film_skip_by(|s| later(move |app| app.film_skip(s as f64)));
    ui.on_film_seek(|t| later(move |app| app.film_seek(t as f64)));
    ui.on_film_label_for(|t| time_label(t as f64).into());
    ui.on_film_pick_speed(|i| later(move |app| app.film_speed(SPEEDS.get(i as usize).copied().unwrap_or(1.0))));
    ui.on_film_hold(|on| later(move |app| app.film_hold(on)));
    ui.on_film_next_aspect(|| later(|app| app.film_aspect()));
    ui.on_film_next(|| later(|app| app.film_next()));
    ui.on_film_flip_left(|| {
        later(|app| {
            app.cinema.left = !app.cinema.left;
            app.show_news();
        })
    });
    ui.on_film_dismiss_next(|| later(|app| app.film_hide_next()));
    ui.on_film_sources(|| later(|app| app.leave_film()));
    ui.on_film_pick_language(|i| later(move |app| app.pick_language(i)));
    ui.on_film_pick_subtitle(|i| later(move |app| app.pick_subtitle(i, true)));
    ui.on_film_find_subtitles(|| later(|app| app.find_subtitles()));
    ui.on_film_pick_audio(|i| later(move |app| app.pick_audio(i as i64)));
    ui.on_film_subtitle(|what, by| later(move |app| app.change_look(what, by)));
    ui.on_film_closer(|z| later(move |app| app.film_closer(z as f64)));
    ui.on_film_retry(|| later(|app| app.film_again()));
}

fn speed_label(s: f64) -> String {
    format!("{s}×")
}

pub fn time_label(t: f64) -> String {
    let t = t.max(0.0) as u64;
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{:02}:{:02}", t / 60, t % 60) }
}

fn source(id: i32, s: &Stream, badges: ModelRc<Badge>) -> Source {
    let mut tags = s.tags.clone();
    if s.arabic {
        tags.push("ترجمة عربية".into());
    }
    let first = |t: &str| t.lines().next().unwrap_or("").trim().to_string();
    let about = if s.about.is_empty() { first(&s.name) } else { first(&s.about) };
    let head = if tags.is_empty() { about.clone() } else { tags.join(DOT) };
    let mut from = vec![s.addon.clone()];
    if s.torrent.is_some() {
        from.push(s.seeds.map_or("تورنت".into(), |n| format!("تورنت، المشاركون {n}")));
    }
    if s.cached {
        from.push(if s.at_home() { "في المنزل" } else { "جاهز في الخدمة" }.into());
    }
    if !tags.is_empty() && !about.is_empty() {
        from.push(about);
    }
    Source {
        id,
        quality: s.quality_label().into(),
        badges,
        tags: format!("\u{200F}{head}").into(),
        from: format!("\u{200F}{}", from.join(DOT)).into(),
        size: s.size.map(streams::size_label).unwrap_or_default().into(),
        ready: s.cached,
        arabic: s.arabic,
    }
}

fn passes(filter: i32, s: &Stream) -> bool {
    match filter {
        1 => s.quality == 2160,
        2 => s.quality == 1080,
        3 => s.quality == 720,
        4 => s.arabic,
        5 => s.cached,
        6 => s.torrent.is_none(),
        7 => s.torrent.is_some(),
        _ => true,
    }
}

fn place_line(place: Option<(i32, i32)>) -> String {
    place.map(|(s, e)| format!("الموسم {s}  ·  الحلقة {e}")).unwrap_or_default()
}

// ---------------------------------------------------------------- the sources

impl App {
    pub fn open_sources(&mut self, r: Request) {
        self.cinema.auto = None;
        self.cinema.request = Some(r);
        self.search_again();
        self.cinema.smart = self.rules().on;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_layer(4);
        }
        self.show_sources();
        if self.cinema.smart {
            // The quick ones need not wait for the slowest, once there was time enough.
            for wait in [6, 14] {
                let turn = self.cinema.search;
                slint::Timer::single_shot(Duration::from_secs(wait), move || {
                    crate::with_app(|app| {
                        if app.cinema.search == turn {
                            app.smart_pick(true);
                        }
                    })
                });
            }
            self.smart_pick(false);
        }
    }

    /// Plays the source that answers the owner's rules best.
    fn smart_pick(&mut self, enough: bool) {
        let c = &self.cinema;
        if !c.smart || !(enough || c.answered >= c.asked) {
            return;
        }
        let kept = c.streams.iter().map(|s| &s.2).find(|s| s.url.as_deref().is_some_and(|u| u.starts_with('/')));
        let torrents = self.settings.torrents || self.debrid().is_some();
        let Some(s) = kept.or_else(|| streams::smart(c.streams.iter().map(|s| &s.2), &self.rules(), torrents)).cloned() else { return };
        self.cinema.kept = false;
        self.play(s);
    }

    fn search_again(&mut self) {
        let Some(r) = self.cinema.request.clone() else { return };
        let c = &mut self.cinema;
        c.search += 1;
        c.smart = false;
        c.looked.clear();
        c.streams.clear();
        c.marks.clear();
        c.filter = 0;
        c.answered = 0;
        c.failed = 0;
        let turn = c.search;
        let (names, mut told) = {
            let _in = self.rt.enter();
            streams::ask(&self.net, &self.manifests, &r.title.kind, &r.id)
        };
        let (tell, mut answers) = tokio::sync::mpsc::unbounded_channel();
        let others = self.ask_others(&r, &tell);
        self.rt.spawn(async move {
            while let Some(a) = told.recv().await {
                // Those at home stand before all of them.
                let _ = tell.send(streams::Answer { place: a.place + ADDONS_FROM, ..a });
            }
        });
        self.cinema.asked = names.len() + others;
        if let Some(s) = self.kept_copy(&r.id) {
            self.cinema.next_id += 1;
            self.cinema.streams.push((0, self.cinema.next_id, s));
        }
        self.show_sources();
        let badges = self.badges.active.clone();
        self.rt.spawn(async move {
            while let Some(a) = answers.recv().await {
                // Many rules on many sources take a moment, which the page must not feel.
                let own = badges.clone();
                let Ok((a, marks)) = tokio::task::spawn_blocking(move || {
                    let marks = a.result.as_ref().map_or(Vec::new(), |l| own.of(l));
                    (a, marks)
                })
                .await
                else {
                    continue;
                };
                on_screen(move |app| {
                    if app.cinema.search == turn {
                        app.cinema.marked(marks);
                        app.sources_arrived(a);
                    }
                });
            }
        });
    }

    /// The machines at home and the scrapers; how many of them will answer.
    fn ask_others(&self, r: &Request, tell: &tokio::sync::mpsc::UnboundedSender<streams::Answer>) -> usize {
        let t = self.ties();
        let series = r.title.kind != "movie";
        if r.title.kind == "tv" || r.title.kind == "channel" {
            return 0;
        }
        let scrapers: Vec<_> = t.shops.iter().flat_map(|shop| shop.scrapers.iter().filter(|s| s.on && if series { s.series } else { s.films }).map(|s| (shop.clone(), s.clone()))).collect();
        let films = crate::title::films(false);
        let count = t.servers.len() + scrapers.len();
        if count == 0 {
            return 0;
        }
        let (net, disk, tell, r) = (self.net.clone(), self.pages_disk.clone(), tell.clone(), r.clone());
        let known = self.known_details(&r.title.id).map(|d| (d.imdb.clone(), d.film));
        // A library at home is in the language of the works, and the pages here may not be.
        let mut names = vec![self.known_details(&r.title.id).map(|d| d.title.name.clone()).unwrap_or_default(), r.title.name.clone()];
        self.rt.spawn(async move {
            let (mut imdb, mut film) = known.unwrap_or_default();
            if r.title.id.starts_with("tt") {
                imdb = Some(r.title.id.clone());
            }
            film = film.or(mawj_core::films::own_number(&r.title.id));
            if let (None, Some(f), Some(id)) = (film, &films, &imdb) {
                film = f.number(&net, id, series).await.ok().map(|n| n.0);
            }
            if let (false, Some(f), Some(n)) = (t.servers.is_empty(), &films, film) {
                if let Ok(w) = f.work(&net, &disk, &format!("tmdb:{n}"), series).await {
                    names.insert(0, w.name);
                }
            }
            for (i, s) in t.servers.into_iter().enumerate() {
                let (net, tell, names, imdb, place) = (net.clone(), tell.clone(), names.clone(), imdb.clone(), r.place);
                tokio::spawn(async move {
                    let got = tokio::time::timeout(Duration::from_secs(20), s.sources(&net, series, &names, imdb.as_deref(), film, place)).await;
                    let _ = tell.send(streams::Answer { place: 1 + i, result: got.unwrap_or_else(|_| Err("too slow".into())) });
                });
            }
            let gate = Arc::new(tokio::sync::Semaphore::new(plugins::TOGETHER));
            for (i, (shop, s)) in scrapers.into_iter().enumerate() {
                let (net, disk, tell, gate, place) = (net.clone(), disk.clone(), tell.clone(), gate.clone(), r.place);
                let key = films.as_ref().map(|f| f.key.clone()).unwrap_or_default();
                tokio::spawn(async move {
                    let result = async {
                        let film = film.ok_or("no known number")?;
                        let _turn = gate.acquire().await;
                        let program = plugins::program(&net, &disk, &shop, &s).await?;
                        plugins::run(program, s, plugins::Wish { film, series, place, key }).await
                    }
                    .await;
                    if let Err(e) = &result {
                        log::info!("scraper: {e}");
                    }
                    let _ = tell.send(streams::Answer { place: SCRAPERS_FROM + i, result });
                });
            }
        });
        count
    }

    /// Asks the owner's service which of the torrents it holds already.
    fn debrid_look(&mut self) {
        let Some((house, key)) = self.debrid() else { return };
        let c = &mut self.cinema;
        let new: Vec<String> = c.streams.iter().filter_map(|s| s.2.torrent.as_ref().map(|t| t.hash.to_lowercase())).filter(|h| c.looked.insert(h.clone())).collect();
        if new.is_empty() {
            return;
        }
        let (net, turn) = (self.net.clone(), c.search);
        self.rt.spawn(async move {
            for part in new.chunks(90) {
                let Some(held) = debrid::held(&net, house, &key, part).await else { return };
                on_screen(move |app| {
                    if app.cinema.search != turn || held.is_empty() {
                        return;
                    }
                    for s in &mut app.cinema.streams {
                        if s.2.torrent.as_ref().is_some_and(|t| held.contains(&t.hash.to_lowercase())) {
                            s.2.cached = true;
                        }
                    }
                    app.show_sources();
                });
            }
        });
    }

    fn sources_arrived(&mut self, a: streams::Answer) {
        let c = &mut self.cinema;
        c.answered += 1;
        match a.result {
            Ok(list) => {
                for mut s in list {
                    // An add-on's word that a torrent is ready somewhere says nothing of the owner's own service.
                    s.cached &= s.torrent.is_none();
                    c.next_id += 1;
                    c.streams.push((a.place, c.next_id, s));
                }
                // The order of the account's add-ons, whatever the order of their answers.
                c.streams.sort_by_key(|s| (s.0, s.1));
            }
            Err(_) => c.failed += 1,
        }
        self.debrid_look();
        self.show_sources();
        self.go_on_by_itself(false);
        self.smart_pick(false);
    }

    pub fn show_sources(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let c = &self.cinema;
        let Some(r) = &c.request else { return };
        let ready = || c.streams.iter().filter(|s| s.2.plays());
        let count = ready().count();
        let hidden = c.streams.len() - count;
        let loading = c.answered < c.asked;
        ui.set_sources_over(place_line(r.place).into());
        ui.set_sources_heading(if r.name.is_empty() { r.title.name.clone() } else { format!("{} — {}", r.title.name, r.name) }.into());
        ui.set_sources_loading(loading);
        let mut status: Vec<String> = Vec::new();
        if c.asked == 0 {
            status.push("لا توجد إضافة تعطي مصادر لهذا العمل. تُضاف الإضافات من حساب نوفيو.".into());
        } else {
            if loading {
                status.push(format!("وصل رد {} من {} إضافات", c.answered, c.asked));
            }
            if c.smart {
                status.push("المصدر الذكي يختار الأنسب، ويمكن اختيار مصدر الآن".into());
            }
            if count > 0 || !loading {
                status.push(if count == 0 { "لم يُعثر على مصادر قابلة للتشغيل".into() } else { format!("المصادر: {count}") });
            }
            let torrents = ready().filter(|s| s.2.torrent.is_some()).count();
            if torrents > 0 {
                status.push(format!("منها تورنت: {torrents}"));
            }
            if hidden > 0 {
                status.push(format!("مصادر لا تعمل في هذه النسخة: {hidden}"));
            }
            if c.failed > 0 {
                status.push(format!("إضافات لم ترد: {}", c.failed));
            }
        }
        ui.set_sources_status(status.join(DOT).into());
        let names = ["الكل", "4K", "1080p", "720p", "ترجمة عربية", "جاهز في الخدمة", "مباشر", "تورنت"];
        let both = ready().any(|s| s.2.torrent.is_some()) && ready().any(|s| s.2.torrent.is_none());
        let chips: Vec<Chip> = (0..names.len() as i32)
            .rev()
            .filter(|f| *f == 0 && count > 0 || *f > 0 && (*f < 6 || both) && ready().any(|s| passes(*f, &s.2)))
            .map(|f| Chip { id: f, label: names[f as usize].into() })
            .collect();
        ui.set_source_filters(ModelRc::new(VecModel::from(chips)));
        ui.set_source_filter(c.filter);
        // What plays at once comes before what has to be gathered.
        let mut list: Vec<_> = ready().filter(|s| passes(c.filter, &s.2)).collect();
        list.sort_by_key(|s| s.2.torrent.is_some() && !s.2.cached);
        let list: Vec<(i32, Stream)> = list.into_iter().map(|s| (s.1, s.2.clone())).collect();
        let mine = ready().map(|s| &s.2).find(|s| s.url.as_deref().is_some_and(|u| u.starts_with('/')));
        let best = mine.or_else(|| streams::best(ready().map(|s| &s.2), None, self.settings.torrents || self.debrid().is_some()));
        ui.set_has_best(best.is_some());
        if let Some(b) = best {
            let id = ready().find(|s| std::ptr::eq(&s.2, b)).map_or(0, |s| s.1);
            let mut line = vec![b.quality_label()];
            line.extend(b.tags.iter().take(3).cloned());
            line.extend(b.size.map(streams::size_label));
            let why = if mine.is_some() { "يعمل دون اتصال" } else if b.at_home() { "أعلى جودة في خادم المنزل" } else if b.cached { "أعلى جودة جاهزة في الخدمة" } else if b.torrent.is_some() { "الأنسب من التورنت" } else { "أعلى جودة بين المصادر" };
            ui.set_best_id(id);
            ui.set_best_title(format!("\u{200F}{}", line.join(DOT)).into());
            ui.set_best_about(format!("{why}، من {}{}", b.addon, if b.arabic { "، ومعه ترجمة عربية" } else { "" }).into());
        }
        let lines: Vec<Source> = list.iter().map(|(id, s)| source(*id, s, self.badges_of(*id, s))).collect();
        crate::shelf::settle(&self.cinema.list, lines);
    }

    fn pick_filter(&mut self, f: i32) {
        self.cinema.filter = f;
        self.show_sources();
    }

    fn leave_sources(&mut self) {
        self.cinema.search += 1;
        self.cinema.smart = false;
        self.refresh_title();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_layer(if self.on_title() { 1 } else { 0 });
        }
    }

    pub fn stream(&self, id: i32) -> Option<Stream> {
        self.cinema.streams.iter().find(|s| s.1 == id).map(|s| s.2.clone())
    }

    pub fn play_source(&mut self, id: i32) {
        let Some(s) = self.stream(id) else { return };
        if s.torrent.is_some() && self.debrid().is_none() && self.torrent_asks(Some(id)) {
            return;
        }
        self.cinema.kept = false;
        self.play(s);
    }

    /// A downloaded film, with no search for sources.
    pub fn play_kept(&mut self, r: Request, s: Stream) {
        self.cinema.search += 1;
        self.cinema.streams.clear();
        (self.cinema.asked, self.cinema.answered, self.cinema.failed) = (0, 0, 0);
        self.cinema.auto = None;
        self.cinema.request = Some(r);
        self.cinema.kept = true;
        self.play(s);
    }

    /// Picks a source for the next episode: the same release at once, otherwise the best of all
    /// when everyone has answered or has had enough time.
    fn go_on_by_itself(&mut self, out_of_time: bool) {
        let Some(group) = self.cinema.auto.clone() else { return };
        let c = &self.cinema;
        let (all, torrents, rules) = (|| c.streams.iter().map(|s| &s.2), self.settings.torrents || self.debrid().is_some(), self.rules());
        let same = group.is_some().then(|| all().find(|s| (s.url.is_some() || torrents && s.torrent.is_some()) && s.group == group)).flatten();
        let pick = match same {
            Some(s) => Some(s.clone()),
            None if out_of_time || c.answered >= c.asked => if rules.on { streams::smart(all(), &rules, torrents) } else { streams::best(all(), None, torrents) }.cloned(),
            None => return,
        };
        match pick {
            Some(s) => {
                self.cinema.auto = None;
                self.play(s);
            }
            None if c.answered >= c.asked => {
                self.cinema.auto = None;
                self.close_player();
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_layer(4);
                }
            }
            None => {}
        }
    }
}

// ---------------------------------------------------------------- the film

impl App {
    pub fn film_send(&self, c: Command) {
        if self.cast_takes(&c) {
            return;
        }
        if let Some(p) = &self.cinema.player {
            p.send(c);
        }
    }

    fn play(&mut self, s: Stream) {
        let (Some(r), Some(ui)) = (self.cinema.request.clone(), self.ui.upgrade()) else { return };
        if !s.plays() {
            return;
        }
        self.cinema.smart = false;
        self.links_left();
        if self.cinema.player.is_none() {
            if let Err(e) = self.open_player() {
                self.toast(&format!("تعذّر فتح المشغّل: {e}"));
                return;
            }
        }
        let screen = self.cast_drop();
        self.cinema.casting.again = screen.or(self.cinema.casting.again.take());
        self.reel_renew();
        let c = &mut self.cinema;
        c.number += 1;
        c.news = Snapshot { number: c.number, busy: true, ..Default::default() };
        c.found = s
            .subtitles
            .iter()
            .map(|(url, lang)| Found { url: url.clone(), language: subtitles::language(lang), from: s.addon.clone() })
            .collect();
        c.shown = Shown::Nothing;
        c.by_hand = false;
        c.audio = None;
        c.delay = 0.0;
        c.skip_from = None;
        c.next_hidden = false;
        c.saved = Instant::now();
        c.language = "ar".into();
        c.playing = Some(s.clone());
        let number = c.number;
        let start = self
            .me
            .progress
            .iter()
            .filter(|p| p.content_id == r.title.id && p.season.zip(p.episode) == r.place && !p.done())
            .map(|p| p.position as f64 / 1000.0)
            .next()
            .unwrap_or(0.0);
        let start = self.cinema.tools.start_at.take().unwrap_or(start);
        self.cinema.next = self.episode_after(&r);
        ui.set_film_over(place_line(r.place).into());
        ui.set_film_name(r.title.name.as_str().into());
        ui.set_film_episode(r.name.as_str().into());
        ui.set_film_has_next(self.cinema.next.is_some());
        ui.set_film_next_title(self.cinema.next.as_ref().map(|n| format!("ح{}  {}", n.place.map_or(0, |p| p.1), n.name)).unwrap_or_default().into());
        ui.set_film_next_card(false);
        ui.set_film_panel(0);
        ui.set_film_error("".into());
        ui.set_film_ready(false);
        ui.set_layer(5);
        tablet::watching(true);
        self.show_news();
        match (s.torrent, s.url) {
            (Some(t), _) => match self.debrid() {
                Some(d) => self.debrid_play(number, d, t, r.place, start),
                None => self.torrent_play(number, t, start),
            },
            (None, Some(url)) => {
                self.torrent_rest();
                self.film_send(Command::Load { number, url, headers: s.headers, start, audio: String::new() });
            }
            _ => {}
        }
        self.film_send(Command::Speed(self.cinema.speed));
        self.film_send(Command::Aspect(self.cinema.aspect));
        self.film_closer(1.0);
        self.send_look();
        self.renew_tools(&r);
        self.ship_new_film();
        self.find_subtitles();
        self.film_was_away();
    }

    pub fn open_player(&mut self) -> Result<(), String> {
        let fonts = self.dir.join("fonts");
        let certificates = self.dir.join("certificates.pem");
        let font = fonts.join("PlexArabic-Regular.ttf");
        if !font.exists() {
            mawj_core::cache::write_whole(&font, include_bytes!("../ui/fonts/PlexArabic-Regular.ttf")).map_err(|e| e.to_string())?;
        }
        if !certificates.exists() {
            mawj_core::cache::write_certificates(&certificates).map_err(|e| e.to_string())?;
        }
        self.cinema.life += 1;
        let life = self.cinema.life;
        // Only the newest picture matters: while one waits for the interface, others replace it.
        let slot: Arc<Mutex<Option<Frame>>> = Default::default();
        let player = Player::open(
            Options { fonts: Some(fonts), certificates: Some(certificates), hardware: self.settings.hardware, cache_bytes: 150 << 20 },
            Arc::new(move |s| on_screen(move |app| app.film_news(life, s))),
            Arc::new(move |f| {
                let waiting = slot.lock().unwrap_or_else(|e| e.into_inner()).replace(f).is_some();
                if !waiting {
                    let slot = slot.clone();
                    on_screen(move |app| {
                        let f = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
                        if let (Some(f), true) = (f, app.cinema.life == life && app.cinema.player.is_some()) {
                            app.film_picture(f);
                        }
                    });
                }
            }),
        )?;
        self.cinema.player = Some(player);
        self.fit_film();
        self.film_send(Command::Attach(self.cinema.screen));
        Ok(())
    }

    /// The interface's drawing context: gone while the app is off the screen, new when it is back.
    pub fn screen_changed(&mut self, screen: Option<Shared>) {
        self.cinema.screen = screen;
        if self.cinema.player.is_none() {
            return;
        }
        if screen.is_none() {
            self.save_place();
            if let Some(ui) = self.ui.upgrade() {
                ui.set_film_ready(false);
                ui.set_film(Image::default());
            }
        }
        match (&self.cinema.player, screen) {
            (Some(p), None) => p.detach(),
            _ => self.film_send(Command::Attach(screen)),
        }
        if screen.is_some() {
            self.live_back();
        }
    }

    pub fn fit_film(&self) {
        if let Some(ui) = self.ui.upgrade() {
            let s = ui.window().size();
            // Beside its list a channel is drawn no larger than its frame.
            let (w, h) = (self.pixels(ui.get_live_film_width()), self.pixels(ui.get_live_film_height()));
            if self.live_on() && ui.get_layer() != 5 && w > 0 && h > 0 {
                return self.film_send(Command::Resize(w, h));
            }
            self.film_send(Command::Resize(s.width, s.height));
        }
    }

    fn film_picture(&self, f: Frame) {
        let (Some(ui), Some(id)) = (self.ui.upgrade(), std::num::NonZeroU32::new(f.texture)) else { return };
        // SAFETY: the texture is shared with the interface's context and outlives this picture.
        let image = unsafe { slint::BorrowedOpenGLTextureBuilder::new_gl_2d_rgba_texture(id, (f.width, f.height).into()).build() };
        ui.set_film(image);
        ui.set_film_ready(true);
    }

    pub fn close_player(&mut self) {
        self.save_place();
        self.links_left();
        self.cast_drop();
        self.cinema.casting.again = None;
        self.reel_renew();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_film_ready(false);
            ui.set_film(Image::default());
        }
        self.cinema.life += 1;
        self.cinema.player = None;
        self.cinema.playing = None;
        self.ship_film();
        self.torrent_rest();
        tablet::watching(false);
        tablet::frame_rate(0.0);
        tablet::set_brightness(-1.0);
        tablet::float(false, false);
        self.build_going();
    }

    pub fn leave_film(&mut self) {
        if self.live_on() {
            return self.live_shrink();
        }
        self.cinema.auto = None;
        self.close_player();
        if self.cinema.kept {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_layer(if self.on_title() { 1 } else { 0 });
            }
            return self.refresh_title();
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_layer(4);
        }
        self.show_sources();
    }

    /// The back key: first what is open over the film, then the film.
    pub fn film_back_key(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        if self.mate_is_over() { self.mate_close() } else if ui.get_film_panel() != 0 { ui.set_film_panel(0) } else { self.leave_film() }
    }

    pub fn sources_back_key(&mut self) {
        self.leave_sources();
    }

    fn film_news(&mut self, life: u64, s: Snapshot) {
        if self.cinema.life != life || s.number != self.cinema.number || self.cinema.auto.is_some() {
            return;
        }
        if self.cast_on() {
            return;
        }
        let first = s.loaded && !self.cinema.news.loaded;
        let paused = s.paused && !self.cinema.news.paused && s.loaded;
        let tracks_changed = s.tracks != self.cinema.news.tracks;
        let broke = s.error.is_some() && self.cinema.news.error.is_none();
        // How many pictures it has in a second may be known only a moment after it opens.
        let paced = s.loaded && s.rate != self.cinema.news.rate;
        self.cinema.news = s;
        self.cinema.news_at = Instant::now();
        if self.cinema.news.height > 0 && !self.cinema.news.decoder.is_empty() && self.cinema.logged != self.cinema.number {
            self.cinema.logged = self.cinema.number;
            let n = &self.cinema.news;
            log::info!("film {}x{} video={} audio={} decoder={}", n.width, n.height, n.video, n.audio, n.decoder);
        }
        if self.live_on() {
            if broke {
                self.live_broke();
            }
            if first {
                self.live_plays();
            }
        }
        if first || paced {
            self.send_motion();
        }
        if first {
            self.keep_choices();
            if let Some(s) = self.cinema.casting.again.take() {
                self.cast_to(s);
            }
        }
        if first || tracks_changed {
            self.choose_arabic();
            self.show_tracks();
        }
        if paused || self.cinema.saved.elapsed() >= SAVE_EVERY {
            self.save_place();
        }
        self.show_news();
        self.tools_tick();
        self.links_film();
        self.ship_film();
        self.kids_tick();
    }

    pub fn show_news(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (c, n) = (&self.cinema, &self.cinema.news);
        ui.set_film_playing(n.loaded && !n.paused && !n.ended);
        ui.set_film_busy(n.busy);
        let gathering = self.debrid_wait().or_else(|| self.torrent_wait());
        ui.set_film_wait(
            if n.loaded && n.percent > 0 && n.percent < 100 {
                format!("جارٍ التحميل {}%{}", n.percent, gathering.map(|g| format!("  ·  {g}")).unwrap_or_default())
            } else if n.loaded {
                String::new()
            } else {
                gathering.unwrap_or_else(|| "جارٍ فتح المصدر…".into())
            }
            .into(),
        );
        ui.set_film_error(n.error.clone().unwrap_or_default().into());
        ui.set_film_position(n.position as f32);
        // A channel has no end to show or to go to.
        let live = self.live_on();
        ui.set_film_duration(if live { 0.0 } else { n.duration as f32 });
        ui.set_film_buffered(n.buffered as f32);
        ui.set_film_position_label(if live { "مباشر".into() } else { time_label(n.position).into() });
        ui.set_film_end_label(if live { String::new() } else if c.left { format!("-{}", time_label((n.duration - n.position).max(0.0))) } else { time_label(n.duration) }.into());
        ui.set_film_ends_at(if n.duration > 1.0 && !live { format!("ينتهي {}", tablet::clock((n.duration - n.position) / c.speed.max(0.1))) } else { String::new() }.into());
        ui.set_film_chapters(ModelRc::new(VecModel::from(n.chapters.iter().filter(|c| c.time > 1.0).map(|c| c.time as f32).collect::<Vec<_>>())));
        ui.set_film_speed_label(speed_label(c.speed).into());
        ui.set_film_speed_index(SPEEDS.iter().position(|s| *s == c.speed).unwrap_or(3) as i32);
        ui.set_film_aspect(match c.aspect {
            Aspect::Fit => "ملاءمة",
            Aspect::Fill => "ملء",
            Aspect::Zoom => "تكبير",
        }.into());
        let near_end = n.duration > 60.0 && (n.ended || n.position / n.duration >= NEXT_AT || self.credits_at().is_some_and(|t| n.position >= t));
        ui.set_film_next_card(c.next.is_some() && near_end && !c.next_hidden);
        let decoder = if n.decoder.is_empty() || n.decoder == "no" { "برمجي".to_string() } else { n.decoder.clone() };
        let s = c.playing.as_ref();
        let lines = [
            ("الإضافة", s.map(|s| s.addon.clone()).unwrap_or_default()),
            ("المصدر", s.map(|s| s.name.replace('\n', " · ")).unwrap_or_default()),
            ("الحجم", s.and_then(|s| s.size).map(streams::size_label).unwrap_or_default()),
            ("التورنت", self.torrent_details()),
            ("الصورة", if n.height > 0 { format!("{}×{}  ·  {}", n.width, n.height, n.video) } else { String::new() }),
            ("الصوت", n.audio.clone()),
            ("فك الترميز", decoder),
        ];
        ui.set_film_details(lines.iter().filter(|l| !l.1.is_empty()).map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n").into());
    }

    fn film_toggle(&mut self) {
        if self.ship_bars() {
            return;
        }
        let n = &mut self.cinema.news;
        let pause = !(n.paused || n.ended);
        n.paused = pause;
        self.film_send(Command::Pause(pause));
        if pause {
            self.save_place();
        }
        self.show_news();
        self.ship_tell();
        self.links_film();
    }

    /// Quick taps add up from where the last one was heading, not from where the film still is.
    fn film_skip(&mut self, by: f64) {
        let from = match self.cinema.skip_from {
            Some((to, at)) if at.elapsed() < Duration::from_millis(1200) => to,
            _ => self.cinema.news.position,
        };
        if self.live_on() {
            // Back into what was kept, and forward again no further than now.
            let edge = (self.cinema.news.buffered - 1.0).max(0.0);
            return self.film_seek((from + by).min(edge));
        }
        self.film_seek(from + by);
    }

    pub fn film_seek(&mut self, to: f64) {
        if self.ship_bars() {
            return;
        }
        self.film_moved(to);
        self.ship_tell();
    }

    /// Moves here alone; the others aboard are not told.
    pub fn film_moved(&mut self, to: f64) {
        let n = &mut self.cinema.news;
        let to = to.clamp(0.0, if n.duration > 1.0 { n.duration } else { f64::MAX });
        n.position = to;
        self.cinema.skip_from = Some((to, Instant::now()));
        self.cast_moved();
        self.film_send(Command::Seek(to));
        self.show_news();
    }

    fn film_speed(&mut self, s: f64) {
        if self.ship_bars() {
            return;
        }
        self.cinema.speed = s;
        self.film_send(Command::Speed(s));
        self.show_news();
        self.ship_tell();
    }

    fn film_hold(&self, on: bool) {
        if self.is_aboard() {
            return;
        }
        self.film_send(Command::Speed(if on { 2.0 } else { self.cinema.speed }));
    }

    fn film_aspect(&mut self) {
        self.cinema.aspect = match self.cinema.aspect {
            Aspect::Fit => Aspect::Fill,
            Aspect::Fill => Aspect::Zoom,
            Aspect::Zoom => Aspect::Fit,
        };
        self.film_closer(1.0);
        self.film_send(Command::Aspect(self.cinema.aspect));
        self.show_news();
    }

    fn film_closer(&mut self, z: f64) {
        if self.cinema.zoom != z {
            self.cinema.zoom = z;
            self.film_send(Command::Closer(z));
        }
        if let Some(ui) = self.ui.upgrade() {
            if ui.get_film_zoom() != z as f32 {
                ui.set_film_zoom(z as f32);
            }
        }
    }

    pub fn save_now_and_then(&mut self) {
        if self.cinema.saved.elapsed() >= SAVE_EVERY {
            self.save_place();
        }
    }

    pub fn film_again(&mut self) {
        if self.live_on() {
            return self.live_again();
        }
        self.save_place();
        if let Some(s) = self.cinema.playing.clone() {
            self.play(s);
        }
    }

    // ------------------------------------------------------------ the place it was left

    pub fn save_place(&mut self) {
        let Some(r) = self.cinema.request.clone() else { return };
        let n = &self.cinema.news;
        if !n.loaded || n.duration < 1.0 || n.position < 5.0 {
            return;
        }
        self.cinema.saved = Instant::now();
        // «الوضع الخاص»: nothing is written down, here or elsewhere.
        if self.private_on() {
            return;
        }
        let p = Progress {
            content_id: r.title.id.clone(),
            content_type: r.title.kind.clone(),
            video_id: r.id.clone(),
            season: r.place.map(|p| p.0),
            episode: r.place.map(|p| p.1),
            position: (if n.ended { n.duration } else { n.position } * 1000.0) as i64,
            duration: (n.duration * 1000.0) as i64,
            last_watched: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0),
        };
        watching::record(&mut self.me.progress, p.clone());
        self.save_me();
        self.server_told();
        if let (true, true, Some(me)) = (self.settings.sync_progress, self.account.signed_in_now(), self.me.profile.as_ref()) {
            let (account, profile) = (self.account.clone(), me.profile_index);
            self.rt.spawn(async move {
                let _ = account.save_progress(profile, &p).await;
            });
        }
    }

    // ------------------------------------------------------------ the next episode

    fn episode_after(&self, r: &Request) -> Option<Request> {
        let (s, e) = r.place?;
        let d = self.known_details(&r.title.id)?;
        let n = d.after(s, e, &details::today())?;
        Some(Request { title: r.title.clone(), place: Some((n.season, n.number)), id: n.id.clone(), name: n.title.clone() })
    }

    fn film_next(&mut self) {
        if self.live_on() {
            return self.live_zap(1);
        }
        if let Some(next) = self.cinema.next.clone() {
            self.film_go(next);
        }
    }

    /// Another episode of the same series, from the same release when there is one.
    pub fn film_go(&mut self, next: Request) {
        let n = &self.cinema.news;
        if n.duration > 60.0 && n.position / n.duration > 0.9 {
            self.cinema.news.ended = true;
        }
        self.save_place();
        let group = self.cinema.playing.as_ref().and_then(|s| s.group.clone());
        self.film_send(Command::Pause(true));
        if let Some(s) = self.kept_copy(&next.id) {
            self.cinema.request = Some(next);
            return self.play(s);
        }
        self.cinema.kept = false;
        self.cinema.auto = Some(group);
        self.cinema.request = Some(next);
        self.search_again();
        let turn = self.cinema.search;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_film_next_card(false);
            ui.set_film_busy(true);
            ui.set_film_wait("جارٍ تجهيز الحلقة التالية…".into());
        }
        slint::Timer::single_shot(Duration::from_secs(10), move || {
            crate::with_app(|app| {
                if app.cinema.search == turn {
                    app.go_on_by_itself(true);
                }
            })
        });
        self.go_on_by_itself(false);
    }

    fn film_hide_next(&mut self) {
        self.cinema.next_hidden = true;
        self.show_news();
    }

    // ------------------------------------------------------------ subtitles and sound

    pub fn find_subtitles(&mut self) {
        let Some(r) = self.cinema.request.clone() else { return };
        if self.cinema.finding {
            return;
        }
        self.cinema.finding = true;
        self.show_tracks();
        let (net, addons, number) = (self.net.clone(), self.manifests.clone(), self.cinema.number);
        self.rt.spawn(async move {
            let found = subtitles::find(&net, &addons, &r.title.kind, &r.id).await;
            on_screen(move |app| {
                app.cinema.finding = false;
                if app.cinema.number != number {
                    // The source changed meanwhile; what was found may belong to another episode.
                    app.find_subtitles();
                    return;
                }
                for f in found {
                    if !app.cinema.found.iter().any(|o| o.url == f.url) {
                        app.cinema.found.push(f);
                    }
                }
                app.choose_arabic();
                app.show_tracks();
            });
        });
    }

    /// A source opened a second time knows nothing of what was picked on the first.
    fn keep_choices(&mut self) {
        if let Some(a) = self.cinema.audio {
            self.film_send(Command::Audio(a));
        }
        match self.cinema.shown {
            Shown::Added(i) => self.pick_subtitle(ADDED + i as i32, false),
            Shown::Inside(id) => self.film_send(Command::Subtitle(Some(id))),
            Shown::Nothing => {}
        }
        self.film_send(Command::Delay(self.cinema.delay));
    }

    fn pick_audio(&mut self, id: i64) {
        self.cinema.audio = Some(id);
        self.film_send(Command::Audio(id));
    }

    /// The file's own Arabic first, then an add-on's; never against a choice made by hand.
    fn choose_arabic(&mut self) {
        let c = &self.cinema;
        if !self.settings.arabic_subtitles || c.by_hand || !c.news.loaded || c.shown != Shown::Nothing {
            return;
        }
        let inside = c.news.tracks.iter().find(|t| t.kind == TrackKind::Subtitle && !t.external && !t.forced && subtitles::language(&t.language) == "ar");
        if let Some(t) = inside {
            self.pick_subtitle(t.id as i32, false);
        } else if let Some(i) = c.found.iter().position(|f| f.language == "ar") {
            self.pick_subtitle(ADDED + i as i32, false);
        }
    }

    fn pick_language(&mut self, i: i32) {
        if i < 0 {
            self.cinema.by_hand = true;
            self.cinema.shown = Shown::Nothing;
            self.cinema.language.clear();
            self.film_send(Command::Subtitle(None));
        } else if let Some((l, _)) = self.languages().get(i as usize) {
            self.cinema.language = l.clone();
        }
        self.show_tracks();
    }

    pub fn pick_subtitle(&mut self, id: i32, by_hand: bool) {
        self.cinema.by_hand |= by_hand;
        if id < ADDED {
            self.cinema.shown = Shown::Inside(id as i64);
            self.film_send(Command::Subtitle(Some(id as i64)));
            self.show_tracks();
            return;
        }
        let at = (id - ADDED) as usize;
        let Some(f) = self.cinema.found.get(at).cloned() else { return };
        self.cinema.shown = Shown::Added(at);
        self.show_tracks();
        let encoding = subtitles::ENCODINGS.get(self.cinema.tools.encoding).map_or("", |e| e.0);
        let (net, dir, number) = (self.net.clone(), self.cache.join("subtitles"), self.cinema.number);
        self.rt.spawn(async move {
            let got = subtitles::fetch(&net, &dir, &f, encoding).await;
            on_screen(move |app| {
                if app.cinema.number != number || app.cinema.shown != Shown::Added(at) {
                    return;
                }
                match got {
                    Ok(path) => app.film_send(Command::AddSubtitle { number, path, title: f.from, language: f.language }),
                    Err(_) => {
                        // A dead link is no reason to stay without subtitles: the next one is tried.
                        app.cinema.shown = Shown::Nothing;
                        let next = app.cinema.found.iter().enumerate().skip(at + 1).find(|(_, o)| o.language == f.language).map(|(i, _)| i);
                        match next {
                            Some(i) if !app.cinema.by_hand => app.pick_subtitle(ADDED + i as i32, false),
                            _ => {
                                app.toast("تعذّر جلب هذه الترجمة");
                                app.show_tracks();
                            }
                        }
                    }
                }
            });
        });
    }

    /// Languages with how many subtitles each has: Arabic first, then the richest.
    fn languages(&self) -> Vec<(String, usize)> {
        let c = &self.cinema;
        let mut out: Vec<(String, usize)> = Vec::new();
        let inside = c.news.tracks.iter().filter(|t| t.kind == TrackKind::Subtitle && !t.external).map(|t| subtitles::language(&t.language));
        for l in inside.chain(c.found.iter().map(|f| f.language.clone())) {
            match out.iter_mut().find(|o| o.0 == l) {
                Some(o) => o.1 += 1,
                None => out.push((l, 1)),
            }
        }
        out.sort_by_key(|(l, n)| (l != "ar", std::cmp::Reverse(*n)));
        out
    }

    fn show_tracks(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let c = &self.cinema;
        let mut languages = vec![Choice { id: -1, title: "بدون".into(), on: c.shown == Shown::Nothing && c.language.is_empty(), ..Default::default() }];
        languages.extend(self.languages().iter().enumerate().map(|(i, (l, n))| Choice {
            id: i as i32,
            title: subtitles::language_name(l).into(),
            mark: n.to_string().into(),
            on: *l == c.language,
            ..Default::default()
        }));
        let mut options: Vec<Choice> = Vec::new();
        for t in c.news.tracks.iter().filter(|t| t.kind == TrackKind::Subtitle && !t.external && subtitles::language(&t.language) == c.language) {
            let name = if t.title.is_empty() { subtitles::language_name(&c.language) } else { t.title.clone() };
            options.push(Choice {
                id: t.id as i32,
                title: name.into(),
                sub: if t.forced { "مدمج  ·  إجبارية" } else { "مدمج" }.into(),
                on: c.shown == Shown::Inside(t.id),
                ..Default::default()
            });
        }
        for (i, f) in c.found.iter().enumerate().filter(|(_, f)| f.language == c.language) {
            options.push(Choice {
                id: ADDED + i as i32,
                title: format!("{} {}", subtitles::language_name(&f.language), options.len() + 1).into(),
                sub: f.from.as_str().into(),
                on: c.shown == Shown::Added(i),
                ..Default::default()
            });
        }
        let audios: Vec<Choice> = c
            .news
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Audio)
            .map(|t| {
                let l = subtitles::language_name(&subtitles::language(&t.language));
                let channels = match t.channels {
                    8 => "7.1",
                    6 => "5.1",
                    2 => "ستيريو",
                    1 => "أحادي",
                    _ => "",
                };
                let sub: Vec<&str> = [if t.title.is_empty() { "" } else { l.as_str() }, t.codec.as_str(), channels].into_iter().filter(|s| !s.is_empty()).collect();
                Choice { id: t.id as i32, title: if t.title.is_empty() { l.clone() } else { t.title.clone() }.into(), sub: sub.join(DOT).into(), on: t.selected, ..Default::default() }
            })
            .collect();
        ui.set_film_languages(ModelRc::new(VecModel::from(languages)));
        ui.set_film_subtitle_empty(if c.finding { "جارٍ جلب الترجمات…" } else if c.language.is_empty() { "بدون" } else { "بالضغط هنا تُجلب الترجمات" }.into());
        ui.set_film_subtitles(ModelRc::new(VecModel::from(options)));
        ui.set_film_audios(ModelRc::new(VecModel::from(audios)));
        ui.set_film_subtitle_on(c.shown != Shown::Nothing);
    }

    pub fn send_look(&self) {
        let s = &self.settings;
        self.film_send(Command::Style(Style {
            size: s.subtitle_size,
            bold: s.subtitle_bold,
            color: format!("#{:08X}", s.subtitle_color),
            outline: true,
            background: s.subtitle_background,
            offset: s.subtitle_offset,
            font: FONT.into(),
        }));
        self.film_send(Command::Delay(self.cinema.delay));
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_film_delay(format!("{:+.1} ث", self.cinema.delay).into());
        ui.set_film_size(s.subtitle_size.to_string().into());
        ui.set_film_offset(s.subtitle_offset.to_string().into());
        ui.set_film_bold(s.subtitle_bold);
        ui.set_film_behind(s.subtitle_background);
        ui.set_film_color(COLORS.iter().position(|c| *c == s.subtitle_color).unwrap_or(0) as i32);
    }

    fn change_look(&mut self, what: i32, by: i32) {
        let s = &mut self.settings;
        match what {
            0 => self.cinema.delay = ((self.cinema.delay * 10.0).round() + by as f64).clamp(-600.0, 600.0) / 10.0,
            1 => s.subtitle_size = (s.subtitle_size + 2 * by).clamp(12, 40),
            2 => s.subtitle_offset = (s.subtitle_offset + 20 * by).clamp(0, 400),
            3 => s.subtitle_bold = !s.subtitle_bold,
            4 => s.subtitle_background = !s.subtitle_background,
            5 => s.subtitle_color = COLORS.get(by as usize).copied().unwrap_or(COLORS[0]),
            _ => {
                let d = mawj_core::settings::Settings::default();
                (s.subtitle_size, s.subtitle_offset, s.subtitle_bold) = (d.subtitle_size, d.subtitle_offset, d.subtitle_bold);
                (s.subtitle_background, s.subtitle_color) = (d.subtitle_background, d.subtitle_color);
                self.cinema.delay = 0.0;
            }
        }
        self.send_look();
        self.save_settings();
    }
}
