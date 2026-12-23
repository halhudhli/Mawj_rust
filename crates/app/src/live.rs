//! «مباشر»: the page of channels, and playing one beside its list or over the whole screen.

use crate::{later, on_screen, tablet, App, Chip, LiveSource, Show, Station};
use mawj_core::cache::name_for;
use mawj_core::guide::{self, Guide};
use mawj_core::live::{self, Book, Channel, Kind, Programme, Seen, Source, Works};
use mawj_core::streams::Stream;
use mawj_player::{Command, Snapshot};
use slint::{Image, Model, ModelRc, Timer, TimerMode, VecModel};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The tab's number; it has no rows of films behind it.
pub const LIVE: usize = 6;
const LOVED: &str = "loved";
/// Tiles put on the page at a time.
const PAGE: usize = 48;
const CHECKS_AT_ONCE: usize = 12;
/// This many unreachable channels in a row, and not one that plays, mean the tablet is offline.
const LOST: usize = 14;
const FRESH: Duration = Duration::from_secs(3 * 3600);
const LOGO: f32 = 84.0;

#[derive(Default)]
pub struct Live {
    pub book: Book,
    seen: Seen,
    lists: HashMap<String, (Vec<Channel>, Option<Instant>)>,
    loading: HashSet<String>,
    failed: HashMap<String, String>,
    place: String,
    group: String,
    words: String,
    home: String,
    /// Moves on when another list is chosen, so late checks for the previous one are only remembered.
    turn: u64,
    queue: VecDeque<(usize, Channel)>,
    checking: usize,
    lost: usize,
    want: usize,
    /// The end of the page came into sight while the page was still filling.
    hungry: bool,
    shown: Vec<Channel>,
    /// Where each of them stood in its list, and when that list was laid.
    ranks: Vec<usize>,
    laid: Option<Instant>,
    tiles: Rc<VecModel<Station>>,
    recent: Rc<VecModel<Station>>,
    /// The channel that is on, and which of its addresses.
    pub now: Option<Channel>,
    way: usize,
    tried: usize,
    guide: Vec<Programme>,
    /// What every channel shows today, and when that was read.
    days: Guide,
    days_at: Option<Instant>,
    links: HashMap<String, Vec<String>>,
    minute: Timer,
    /// The last channel was opened by itself, so the list around it may still take its order.
    resumed: bool,
    typing: Timer,
    keeping: Timer,
    still: Timer,
    adding: bool,
    next_own: u32,
}

pub fn wire(ui: &crate::MainWindow, app: &mut App) {
    let l = &mut app.live;
    l.book = Book::load(&app.dir);
    l.seen = Seen::load(&app.dir);
    l.home = tablet::country().to_lowercase();
    ui.set_live_tiles(l.tiles.clone().into());
    ui.set_live_recent(l.recent.clone().into());
    ui.on_live_place(|i| later(move |app| app.live_place(i as usize)));
    ui.on_live_group(|i| later(move |app| app.live_group(i as usize)));
    ui.on_live_words(|w| {
        later(move |app| {
            app.live.words = w.trim().to_string();
            app.live.typing.start(TimerMode::SingleShot, Duration::from_millis(350), || later(|app| app.live_lay()));
        })
    });
    ui.on_live_more(|| {
        later(|app| {
            app.live.hungry = true;
            app.live_pump();
        })
    });
    ui.on_live_need(|recent, i| later(move |app| app.live_need(recent, i as usize)));
    ui.on_live_open(|recent, i| {
        later(move |app| {
            let from = if recent { app.live.book.recent.get(i as usize) } else { app.live.shown.get(i as usize) };
            if let Some(c) = from.cloned() {
                app.live_open(c);
            }
        })
    });
    ui.on_live_move(|from, to| later(move |app| app.live_move(from as usize, to as usize)));
    l.minute.start(TimerMode::Repeated, Duration::from_secs(60), || {
        later(|app| {
            if app.ui.upgrade().is_some_and(|ui| ui.get_tab() == LIVE as i32) {
                app.live_told();
            }
        })
    });
    ui.on_live_love(|i| later(move |app| app.live_love(i)));
    ui.on_live_full(|| later(|app| app.live_full(true)));
    ui.on_live_close(|| later(|app| app.live_close()));
    ui.on_live_zap(|by| later(move |app| app.live_zap(by)));
    ui.on_live_again(|| later(|app| app.live_again()));
    ui.on_live_reload(|| later(|app| app.live_reload()));
    ui.on_live_switch(|id, on| later(move |app| app.live_switch(&id, on)));
    ui.on_live_drop(|id| later(move |app| app.live_drop(&id)));
    ui.on_live_restore(|| later(|app| app.live_restore()));
    ui.on_live_add(|kind, name, address, user, secret| {
        later(move |app| {
            let kind = [Kind::M3u, Kind::Xtream, Kind::Stalker][kind.clamp(0, 2) as usize];
            app.live_add(Source { id: String::new(), name: name.trim().into(), kind, address: address.trim().into(), user: user.trim().into(), secret: secret.trim().into(), on: true })
        })
    });
    // Seeing the frame change is how the picture learns its new size.
    ui.on_live_sized(|| later(|app| app.fit_film()));
}

fn clock(at: i64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    tablet::clock_at(at - now)
}

fn kind_name(s: &Source) -> &'static str {
    match s.kind {
        Kind::M3u if s.checked() => "قائمة جاهزة",
        Kind::M3u => "قائمة M3U",
        Kind::Xtream => "حساب Xtream",
        Kind::Stalker => "حساب Stalker",
    }
}

impl App {
    pub fn live_on(&self) -> bool {
        self.live.now.is_some()
    }

    fn live_still(&self, c: &Channel) -> PathBuf {
        self.cache.join("live").join(format!("{}.jpg", name_for(&c.key())))
    }

    /// The page is entered: it goes on from the channel that was watched last.
    pub fn enter_live(&mut self) {
        self.show_live();
        let Some(c) = self.live.book.recent.first().cloned() else { return };
        if self.live_on() || !self.live.book.source(&c.source).is_some_and(|s| s.on) {
            return;
        }
        self.live.resumed = true;
        if !self.live.shown.iter().any(|s| s.key() == c.key()) {
            // The list beside it is one that has it.
            self.live.place = if self.live.book.is_favourite(&c) { LOVED.into() } else { c.source.clone() };
            self.live.group = if self.live.book.source(&c.source).is_some_and(Source::by_country) { c.country.clone() } else { String::new() };
            self.live.words.clear();
            if let Some(ui) = self.ui.upgrade() {
                ui.set_live_text("".into());
            }
            self.live_lay();
        }
        self.live_start(c);
    }

    /// Asks for today's programmes, with the guides that the owner's lists name for themselves.
    fn live_guide(&mut self) {
        if self.live.days_at.is_some_and(|t| t.elapsed() < FRESH) {
            return;
        }
        self.live.days_at = Some(Instant::now());
        let more: Vec<String> = self.live.links.values().flatten().cloned().collect();
        let (net, dir) = (self.net.clone(), self.cache.clone());
        self.rt.spawn(async move {
            let days = guide::load(&net, &dir, &more).await;
            on_screen(move |app| {
                if days.is_empty() {
                    // Asked again the next time the page is entered.
                    app.live.days_at = None;
                    return;
                }
                app.live.days = days;
                app.live_told();
            });
        });
    }

    /// Time went by, or a guide came: the names of what is on are written again.
    fn live_told(&self) {
        for (list, model) in [(&self.live.shown, &self.live.tiles), (&self.live.book.recent, &self.live.recent)] {
            for (i, c) in list.iter().enumerate() {
                let Some(mut s) = model.row_data(i) else { continue };
                let (programme, part) = self.live_showing(c);
                if s.programme.as_str() != programme || (s.part - part).abs() > 0.01 {
                    (s.programme, s.part) = (programme.into(), part);
                    model.set_row_data(i, s);
                }
            }
        }
        self.live_now();
    }

    fn live_showing(&self, c: &Channel) -> (String, f32) {
        self.live.days.on_now(c).map_or((String::new(), 0.0), |p| (p.name.clone(), (guide::now() - p.from) as f32 / (p.to - p.from) as f32))
    }

    /// A favourite was carried to another place.
    fn live_move(&mut self, from: usize, to: usize) {
        let l = &mut self.live;
        if l.place != LOVED || !l.words.is_empty() || from == to || from.max(to) >= l.shown.len() || l.shown.len() != l.book.favourites.len() {
            return;
        }
        let c = l.shown.remove(from);
        l.shown.insert(to, c);
        l.book.favourites = l.shown.clone();
        let mut tiles: Vec<Station> = l.tiles.iter().collect();
        let t = tiles.remove(from);
        tiles.insert(to, t);
        l.tiles.set_vec(tiles);
        self.live_keep();
        self.live_mark();
    }

    pub fn show_live(&mut self) {
        let wanted: Vec<Source> = self.live.book.sources.iter().filter(|s| s.on).cloned().collect();
        for s in wanted {
            let fresh = self.live.lists.get(&s.id).is_some_and(|l| l.1.is_some_and(|t| t.elapsed() < FRESH));
            if !fresh {
                self.live_fetch(s);
            }
        }
        if self.live.place.is_empty() {
            let first = self.live.book.sources.iter().find(|s| s.on).map(|s| s.id.clone());
            self.live.place = if self.live.book.favourites.is_empty() { first.unwrap_or(LOVED.into()) } else { LOVED.into() };
            self.live_lay();
        }
        self.live_recent();
        self.live_sources();
        self.live_say();
        self.live_guide();
    }

    fn live_fetch(&mut self, s: Source) {
        if !self.live.loading.insert(s.id.clone()) {
            return;
        }
        self.live.failed.remove(&s.id);
        let net = self.net.clone();
        self.rt.spawn(async move {
            let got = live::channels(&net, &s).await;
            on_screen(move |app| app.live_fetched(s, got));
        });
    }

    fn live_fetched(&mut self, s: Source, got: Result<(Vec<Channel>, Vec<String>), String>) {
        self.live.loading.remove(&s.id);
        // It may have been removed or switched off while it was on its way.
        if self.live.book.source(&s.id).is_some_and(|b| b.on) {
            match got {
                Ok((list, guides)) => {
                    if self.live.book.renew(&list) {
                        self.live_keep();
                    }
                    self.live_links(&s.id, guides);
                    self.live.lists.insert(s.id.clone(), (list, Some(Instant::now())));
                }
                Err(e) => {
                    log::warn!("live source {}: {e}", s.id);
                    self.live.failed.insert(s.id.clone(), e);
                }
            }
            if self.live.place == s.id || !self.live.words.is_empty() {
                self.live_lay();
            }
        }
        self.live_sources();
        self.live_say();
    }

    fn live_links(&mut self, id: &str, guides: Vec<String>) {
        if self.live.links.get(id).map_or(&[][..], Vec::as_slice) != guides {
            self.live.links.insert(id.to_string(), guides);
            self.live.days_at = None;
            self.live_guide();
        }
    }

    fn live_reload(&mut self) {
        for l in self.live.lists.values_mut() {
            l.1 = None;
        }
        self.live.lost = 0;
        self.show_live();
        self.live_lay();
    }

    // ------------------------------------------------------------ what is on the page

    fn live_places(&self) -> Vec<(String, String)> {
        std::iter::once((LOVED.to_string(), "المفضلة".to_string())).chain(self.live.book.sources.iter().filter(|s| s.on).map(|s| (s.id.clone(), s.name.clone()))).collect()
    }

    fn live_groups(&self) -> Vec<(String, String)> {
        let Some(s) = self.live.book.source(&self.live.place) else { return Vec::new() };
        let Some((list, _)) = self.live.lists.get(&s.id) else { return Vec::new() };
        let mut all = live::groups(list, s.by_country(), &self.live.home);
        if all.len() > 1 && !s.by_country() {
            all.insert(0, (String::new(), "الكل".into()));
        }
        all
    }

    fn live_place(&mut self, i: usize) {
        let Some((id, _)) = self.live_places().into_iter().nth(i) else { return };
        self.live.place = id;
        self.live.group.clear();
        self.live.words.clear();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_live_text("".into());
        }
        self.live_lay();
    }

    fn live_group(&mut self, i: usize) {
        let Some((g, _)) = self.live_groups().into_iter().nth(i) else { return };
        self.live.group = g;
        self.live_lay();
    }

    /// Lays the chosen list out anew: channels known to play at once, the others as they prove themselves.
    fn live_lay(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let searching = self.live.words.chars().count() >= 2;
        let groups = if searching { Vec::new() } else { self.live_groups() };
        if !groups.is_empty() && !groups.iter().any(|g| g.0 == self.live.group) {
            self.live.group = groups[0].0.clone();
        }
        let l = &mut self.live;
        let mut list: Vec<Channel> = if searching {
            let on = |id: &str| l.book.source(id).is_some_and(|s| s.on);
            let mut seen = HashSet::new();
            let mine = l.book.sources.iter().filter(|s| on(&s.id)).filter_map(|s| l.lists.get(&s.id)).flat_map(|x| &x.0);
            mine.filter(|c| c.fits(&l.words) && seen.insert(c.key())).cloned().collect()
        } else if l.place == LOVED {
            l.book.favourites.clone()
        } else {
            let by_country = l.book.source(&l.place).is_some_and(Source::by_country);
            l.lists.get(&l.place).map(|x| x.0.iter().filter(|c| live::in_group(c, by_country, &l.group)).cloned().collect()).unwrap_or_default()
        };
        // An account keeps the order its owner is used to.
        if searching || l.book.source(&l.place).is_some_and(Source::checked) {
            list.sort_by_key(live::standing);
        }
        l.turn += 1;
        l.hungry = false;
        (l.checking, l.lost, l.want) = (0, 0, PAGE);
        // What the owner chose is always shown, playing or not.
        let own = l.place == LOVED && !searching;
        let (mut ready, mut rest) = (VecDeque::new(), VecDeque::new());
        for (rank, c) in list.into_iter().enumerate() {
            let c = (rank, c);
            let checked = l.book.source(&c.1.source).is_none_or(Source::checked);
            match l.seen.of(&c.1) {
                _ if own || !checked => ready.push_back(c),
                Some(true) => ready.push_back(c),
                Some(false) => {}
                None => rest.push_back(c),
            }
        }
        l.shown.clear();
        l.ranks.clear();
        l.laid = Some(Instant::now());
        l.tiles.set_vec(vec![]);
        // Those that need no check stand first in the queue and pass straight through.
        ready.extend(rest);
        l.queue = ready;
        ui.set_live_places(chips(&self.live_places()));
        ui.set_live_place_now(self.live_places().iter().position(|p| p.0 == self.live.place && !searching).map_or(-1, |i| i as i32));
        ui.set_live_groups(chips(&groups));
        ui.set_live_group_now(groups.iter().position(|g| g.0 == self.live.group).map_or(-1, |i| i as i32));
        ui.set_live_visit(ui.get_live_visit() + 1);
        self.live_pump();
    }

    fn live_pump(&mut self) {
        if self.live.hungry && self.live.shown.len() >= self.live.want {
            self.live.hungry = false;
            self.live.want += PAGE;
        }
        let loved = self.live.place == LOVED && self.live.words.chars().count() < 2;
        // Those that need no check stand first in the queue; a dead one leaves its turn to the next.
        while self.live.shown.len() + self.live.checking < self.live.want && self.live.checking < CHECKS_AT_ONCE && self.live.lost < LOST {
            let Some((rank, c)) = self.live.queue.pop_front() else { break };
            let checked = self.live.book.source(&c.source).is_none_or(Source::checked);
            if loved || !checked || self.live.seen.of(&c) == Some(true) {
                self.live_put(rank, c);
                continue;
            }
            self.live.checking += 1;
            let (net, turn) = (self.net.clone(), self.live.turn);
            self.rt.spawn(async move {
                let mut said = Works::Unsure;
                let mut way = 0;
                for (i, w) in c.ways.iter().enumerate().take(4) {
                    let one = live::works(&net, w).await;
                    (said, way) = (if one == Works::Unsure && said == Works::No { Works::No } else { one }, i);
                    if said == Works::Yes {
                        break;
                    }
                }
                on_screen(move |app| app.live_checked(turn, rank, c, said, way));
            });
        }
        self.live_say();
    }

    fn live_checked(&mut self, turn: u64, rank: usize, c: Channel, said: Works, way: usize) {
        if said != Works::Unsure {
            self.live.seen.note(&c, said == Works::Yes, way);
            // Hundreds may come one after another; they are written together.
            let (seen, dir) = (&self.live.keeping, self.dir.clone());
            seen.start(TimerMode::SingleShot, Duration::from_secs(3), move || {
                let dir = dir.clone();
                later(move |app| {
                    let seen = app.live.seen.clone();
                    app.rt.spawn_blocking(move || seen.save(&dir));
                })
            });
        }
        if self.live.turn != turn {
            return;
        }
        self.live.checking -= 1;
        self.live.lost = if said == Works::Unsure { self.live.lost + 1 } else { 0 };
        if said == Works::Yes {
            self.live_put(rank, c);
        }
        self.live_pump();
    }

    fn station(&self, c: &Channel) -> Station {
        let (programme, part) = self.live_showing(c);
        Station {
            programme: programme.into(),
            part,
            name: c.shown().into(),
            about: c.group_line().into(),
            letter: c.shown().chars().find(|x| x.is_alphanumeric()).map(String::from).unwrap_or_default().into(),
            loved: self.live.book.is_favourite(c),
            on: self.live.now.as_ref().is_some_and(|n| n.key() == c.key()),
            ..Default::default()
        }
    }

    fn live_put(&mut self, rank: usize, c: Channel) {
        // In the first moments a channel takes its own place; later nothing moves under a finger.
        let new = self.live.laid.is_some_and(|t| t.elapsed() < Duration::from_secs(5));
        let at = if new && (self.live.now.is_none() || self.live.resumed) { self.live.ranks.partition_point(|r| *r < rank) } else { self.live.shown.len() };
        self.live.tiles.insert(at, self.station(&c));
        self.live.ranks.insert(at, rank);
        let on = self.live.now.as_ref().is_some_and(|n| n.key() == c.key());
        self.live.shown.insert(at, c);
        if on || (self.live.resumed && self.live.now.is_some()) {
            self.live_mark();
        }
    }

    fn live_recent(&mut self) {
        let list: Vec<Station> = self.live.book.recent.iter().map(|c| self.station(c)).collect();
        self.live.recent.set_vec(list);
    }

    /// One line about the list, or what to do when there is nothing in it.
    fn live_say(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let l = &self.live;
        let busy = l.checking > 0 || l.loading.contains(&l.place) || (!l.words.is_empty() && !l.loading.is_empty());
        let n = l.shown.len();
        let more = !l.queue.is_empty();
        let loved = l.place == LOVED && l.words.chars().count() < 2;
        let count = |n: usize| match n {
            1 => "قناة واحدة".to_string(),
            2 => "قناتان".into(),
            3..=10 => format!("{n} قنوات"),
            _ => format!("{n} قناة"),
        };
        ui.set_live_status(
            match (n, busy) {
                (0, true) => "يجري فحص القنوات…".to_string(),
                (0, false) => String::new(),
                (n, true) => format!("{} · يجري فحص الباقي", count(n)),
                (n, false) if more => format!("{} حتى الآن", count(n)),
                (n, false) => count(n),
            }
            .into(),
        );
        ui.set_live_busy(busy);
        ui.set_live_end(!more && !busy);
        let failed = l.failed.get(&l.place);
        let note = if n > 0 || busy {
            String::new()
        } else if loved {
            "تُضاف القناة إلى المفضلة بلمس القلب على بطاقتها.".into()
        } else if l.lost >= LOST {
            "تعذّر الوصول إلى القنوات. يُرجى التحقق من الاتصال بالإنترنت.".into()
        } else if let Some(e) = failed {
            format!("تعذّر تحميل هذا المصدر.\n({e})")
        } else if l.words.chars().count() >= 2 {
            format!("لا توجد قناة تعمل الآن باسم «{}»", l.words)
        } else if l.lists.contains_key(&l.place) {
            "لا توجد قناة تعمل الآن في هذا القسم".into()
        } else {
            String::new()
        };
        ui.set_live_retry(!loved && n == 0 && !busy && l.words.is_empty());
        ui.set_live_note(note.into());
    }

    fn live_need(&mut self, recent: bool, i: usize) {
        let from = if recent { self.live.book.recent.get(i) } else { self.live.shown.get(i) };
        let Some(c) = from.cloned() else { return };
        let model = if recent { self.live.recent.clone() } else { self.live.tiles.clone() };
        if model.row_data(i).is_none_or(|s| s.state != 0) {
            return;
        }
        let key = c.key();
        let put = move |app: &mut App, f: &dyn Fn(&mut Station)| {
            // It may have moved since its picture was asked for.
            let all = if recent { &app.live.book.recent } else { &app.live.shown };
            let model = if recent { &app.live.recent } else { &app.live.tiles };
            let Some(i) = all.iter().position(|c| c.key() == key) else { return };
            if let Some(mut s) = model.row_data(i) {
                f(&mut s);
                model.set_row_data(i, s);
            }
        };
        if recent {
            // The last thing seen on it, kept on this tablet.
            let (path, width, put) = (self.live_still(&c), self.pixels(264.0), put.clone());
            self.rt.spawn_blocking(move || {
                let Some(p) = std::fs::read(path).ok().and_then(|b| mawj_core::picture::cover(&b, width, width * 9 / 16, 0.0).ok()) else { return };
                on_screen(move |app| {
                    let p = crate::to_image(p);
                    put(app, &|s| (s.still, s.seen) = (p.clone(), true))
                });
            });
        }
        if c.logo.is_empty() {
            return put(self, &|s| s.state = 2);
        }
        let size = self.pixels(LOGO);
        let done = Box::new(move |p: Option<mawj_core::picture::Pixels>| {
            on_screen(move |app| {
                let p = p.map(crate::to_image);
                put(app, &|s| match &p {
                    Some(p) => (s.logo, s.state) = (p.clone(), 1),
                    None => s.state = 2,
                })
            })
        });
        self.pictures.ask(crate::pictures::Job { urls: vec![c.logo.clone()], width: size, height: size, radius: 0.0, whole: true, done });
    }

    fn live_keep(&self) {
        let (book, dir) = (self.live.book.clone(), self.dir.clone());
        self.rt.spawn_blocking(move || book.save(&dir));
    }

    /// `i` is a tile, or -1 for the channel that is on.
    fn live_love(&mut self, i: i32) {
        let Some(c) = (if i < 0 { self.live.now.clone() } else { self.live.shown.get(i as usize).cloned() }) else { return };
        let on = self.live.book.flip_favourite(&c);
        self.live_keep();
        for (at, s) in self.live.shown.iter().enumerate() {
            if let (true, Some(mut t)) = (s.key() == c.key(), self.live.tiles.row_data(at)) {
                t.loved = on;
                self.live.tiles.set_row_data(at, t);
            }
        }
        self.live_now();
        self.toast(if on { "أُضيفت إلى المفضلة" } else { "أُزيلت من المفضلة" });
    }

    // ------------------------------------------------------------ playing

    fn live_open(&mut self, c: Channel) {
        if self.live.now.as_ref().is_some_and(|n| n.key() == c.key()) {
            return self.live_full(true);
        }
        self.live.resumed = false;
        self.live_start(c);
    }

    fn live_start(&mut self, c: Channel) {
        self.live_shot();
        self.live.way = self.live.seen.way(&c);
        self.live.tried = 0;
        self.live.guide.clear();
        self.live.book.watched(&c);
        self.live.now = Some(c.clone());
        self.live_keep();
        self.live_mark();
        self.live_play();
        let Some(s) = self.live.book.source(&c.source).cloned() else { return };
        let net = self.net.clone();
        self.rt.spawn(async move {
            let guide = live::guide(&net, &s, &c).await;
            on_screen(move |app| {
                if app.live.now.as_ref().is_some_and(|n| n.key() == c.key()) {
                    // An account knows its own channels best; the day's guide fills in for the rest.
                    app.live.guide = guide;
                    app.live_now();
                }
            });
        });
    }

    /// Lights the tile of the channel that is on.
    fn live_mark(&self) {
        let now = self.live.now.as_ref().map(Channel::key);
        for (at, c) in self.live.shown.iter().enumerate() {
            if let Some(mut t) = self.live.tiles.row_data(at) {
                let on = Some(c.key()) == now;
                if t.on != on {
                    t.on = on;
                    self.live.tiles.set_row_data(at, t);
                }
            }
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_live_at(now.and_then(|k| self.live.shown.iter().position(|c| c.key() == k)).map_or(-1, |i| i as i32));
        }
    }

    fn live_play(&mut self) {
        let (Some(c), Some(ui)) = (self.live.now.clone(), self.ui.upgrade()) else { return };
        let Some(way) = c.ways.get(self.live.way).cloned() else { return };
        if self.cinema.player.is_none() {
            if let Err(e) = self.open_player() {
                return self.toast(&format!("تعذّر فتح المشغّل: {e}"));
            }
        }
        let cinema = &mut self.cinema;
        cinema.request = None;
        cinema.next = None;
        cinema.auto = None;
        cinema.kept = false;
        cinema.found.clear();
        cinema.shown = crate::cinema::Shown::Nothing;
        cinema.number += 1;
        let number = cinema.number;
        cinema.news = Snapshot { number, busy: true, ..Default::default() };
        let from = self.live.book.source(&c.source).map_or("", |s| s.name.as_str()).to_string();
        self.cinema.playing = Some(Stream { addon: from, name: c.name.clone(), url: Some(way.url.clone()), headers: way.headers.clone(), ..Default::default() });
        ui.set_film_error("".into());
        ui.set_film_ready(false);
        ui.set_film_panel(0);
        ui.set_live_playing(true);
        ui.set_live_split(true);
        tablet::lit(true);
        self.fit_film();
        self.live_now();
        self.show_news();
        // Only a portal has to be asked first; anything else plays at once.
        let (net, source) = (self.net.clone(), self.live.book.source(&c.source).cloned());
        self.rt.spawn(async move {
            let got = live::address(&net, source.as_ref(), &way).await;
            on_screen(move |app| {
                if app.cinema.number != number || app.live.now.is_none() {
                    return;
                }
                match got {
                    Ok(w) => {
                        app.film_send(Command::Load { number, url: w.url, headers: w.headers, start: 0.0, audio: String::new() });
                        app.film_send(Command::Speed(1.0));
                        app.live_dress();
                    }
                    Err(e) => {
                        app.cinema.news.busy = false;
                        app.cinema.news.error = Some(e);
                        app.show_news();
                    }
                }
            });
        });
        // A still for the page, once the picture has settled.
        self.live.still.start(TimerMode::SingleShot, Duration::from_secs(12), || later(|app| app.live_shot()));
    }

    fn live_shot(&self) {
        if let (Some(c), true) = (&self.live.now, self.cinema.news.loaded && self.cinema.news.height > 0) {
            let path = self.live_still(c);
            if path.parent().is_some_and(|p| std::fs::create_dir_all(p).is_ok()) {
                self.film_send(Command::Shot(path));
            }
        }
    }

    /// The names beside the picture and over it.
    fn live_now(&self) {
        let (Some(c), Some(ui)) = (&self.live.now, self.ui.upgrade()) else { return };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let day: Vec<&Programme> = if self.live.guide.iter().any(|p| p.to > now) { self.live.guide.iter().filter(|p| p.to > now).collect() } else { self.live.days.of(c).iter().collect() };
        let shows: Vec<Show> = day.iter().take(40).map(|p| Show { name: p.name.as_str().into(), at: clock(p.from).into(), on: p.from <= now }).collect();
        ui.set_live_shows(ModelRc::new(VecModel::from(shows)));
        let on = day.iter().find(|p| p.from <= now && now < p.to);
        let next = day.iter().find(|p| p.from >= on.map_or(now, |o| o.to));
        ui.set_live_name(c.shown().into());
        ui.set_live_about(c.group_line().into());
        ui.set_live_loved(self.live.book.is_favourite(c));
        ui.set_live_programme(on.map(|p| p.name.clone()).unwrap_or_default().into());
        ui.set_live_from(on.map(|p| clock(p.from)).unwrap_or_default().into());
        ui.set_live_to(on.map(|p| clock(p.to)).unwrap_or_default().into());
        ui.set_live_part(on.map_or(0.0, |p| (now - p.from) as f32 / (p.to - p.from) as f32));
        ui.set_live_next(next.map(|p| p.name.clone()).unwrap_or_default().into());
        ui.set_film_over(c.group_line().into());
        ui.set_film_name(c.shown().into());
        ui.set_film_episode(on.map(|p| p.name.clone()).unwrap_or_default().into());
        ui.set_film_has_next(self.live.shown.len() > 1);
        ui.set_film_next_card(false);
        ui.set_film_skip_label("".into());
    }

    fn live_full(&mut self, on: bool) {
        let Some(ui) = self.ui.upgrade() else { return };
        if self.live.now.is_none() {
            return;
        }
        ui.set_layer(if on { 5 } else { 0 });
        tablet::watching(on);
        tablet::lit(true);
        if on {
            tablet::float(false, self.settings.float_on_leave);
        } else {
            tablet::set_brightness(-1.0);
            tablet::float(false, false);
        }
        self.fit_film();
        self.live_mark();
    }

    /// From the whole screen back to the list; the channel goes on.
    pub fn live_shrink(&mut self) {
        self.live_shot();
        self.live_full(false);
    }

    pub fn live_close(&mut self) {
        if self.live.now.is_none() {
            return;
        }
        self.live_shot();
        self.live.still.stop();
        self.live.now = None;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_live_split(false);
            ui.set_live_playing(false);
        }
        self.close_player();
        tablet::lit(false);
        self.live_mark();
        // The still is written by the player as it closes.
        Timer::single_shot(Duration::from_millis(500), || later(|app| app.live_recent()));
    }

    pub fn live_zap(&mut self, by: i32) {
        let Some(now) = self.live.now.as_ref().map(Channel::key) else { return };
        let n = self.live.shown.len() as i32;
        if n < 2 {
            return;
        }
        let at = self.live.shown.iter().position(|c| c.key() == now).map_or(0, |i| i as i32 + by).rem_euclid(n);
        let c = self.live.shown[at as usize].clone();
        self.live_open(c);
    }

    pub fn live_again(&mut self) {
        self.live.tried = 0;
        self.live_play();
    }

    /// The channel did not open: another of its addresses may, and if none does it is not shown again today.
    pub fn live_broke(&mut self) {
        let Some(c) = self.live.now.clone() else { return };
        self.live.tried += 1;
        if self.live.tried < c.ways.len() {
            self.live.way = (self.live.way + 1) % c.ways.len();
            return self.live_play();
        }
        if self.live.book.source(&c.source).is_some_and(Source::checked) && self.live.lost == 0 {
            self.live.seen.note(&c, false, 0);
        }
    }

    pub fn live_plays(&mut self) {
        if let Some(c) = self.live.now.clone() {
            self.live.tried = 0;
            self.live.seen.note(&c, true, self.live.way);
        }
    }

    // ------------------------------------------------------------ the sources

    fn live_sources(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let l = &self.live;
        let list: Vec<LiveSource> = l
            .book
            .sources
            .iter()
            .map(|s| {
                let (state, bad) = match (s.on, l.loading.contains(&s.id), l.failed.get(&s.id), l.lists.get(&s.id)) {
                    (false, ..) => ("متوقف".to_string(), false),
                    (_, true, ..) => ("جارٍ التحميل…".into(), false),
                    (_, _, Some(e), _) => (e.clone(), true),
                    (.., Some(x)) => (format!("القنوات: {}", x.0.len()), false),
                    _ => (String::new(), false),
                };
                LiveSource { id: s.id.as_str().into(), name: s.name.as_str().into(), kind: kind_name(s).into(), state: state.into(), on: s.on, bad }
            })
            .collect();
        ui.set_live_sources(ModelRc::new(VecModel::from(list)));
        ui.set_live_missing(live::ready().iter().any(|r| l.book.source(&r.id).is_none()));
    }

    fn live_changed(&mut self) {
        self.live_keep();
        if self.live.place != LOVED && !self.live.book.source(&self.live.place).is_some_and(|s| s.on) {
            self.live.place.clear();
            self.live.group.clear();
        }
        let laid = !self.live.place.is_empty();
        self.show_live();
        if laid {
            self.live_lay();
        }
    }

    fn live_switch(&mut self, id: &str, on: bool) {
        if let Some(s) = self.live.book.sources.iter_mut().find(|s| s.id == id) {
            s.on = on;
        }
        self.live_changed();
    }

    fn live_drop(&mut self, id: &str) {
        self.live.book.sources.retain(|s| s.id != id);
        self.live.lists.remove(id);
        self.live.failed.remove(id);
        if !id.starts_with("ready:") {
            // An account's channels cannot be opened without it.
            self.live.book.favourites.retain(|c| c.source != id);
            self.live.book.recent.retain(|c| c.source != id);
        }
        self.live_changed();
        self.toast("حُذف المصدر");
    }

    fn live_restore(&mut self) {
        for (i, r) in live::ready().into_iter().enumerate() {
            if self.live.book.source(&r.id).is_none() {
                let at = i.min(self.live.book.sources.len());
                self.live.book.sources.insert(at, r);
            }
        }
        self.live_changed();
    }

    fn live_add(&mut self, mut s: Source) {
        let Some(ui) = self.ui.upgrade() else { return };
        if self.live.adding {
            return;
        }
        let missing = match s.kind {
            _ if s.address.is_empty() => "يلزم كتابة الرابط",
            Kind::Xtream if s.user.is_empty() || s.secret.is_empty() => "يلزم كتابة اسم المستخدم وكلمة المرور",
            Kind::Stalker if s.user.split(':').count() != 6 => "يُكتب عنوان MAC بهذا الشكل: 00:1A:79:12:34:56",
            _ => "",
        };
        if !missing.is_empty() {
            return ui.set_live_add_note(missing.into());
        }
        if s.kind == Kind::M3u && !s.address.starts_with("http") {
            s.address = format!("http://{}", s.address);
        }
        if s.name.is_empty() {
            s.name = live::server_of(&s.address).split("://").last().unwrap_or("مصدر").split([':', '/']).next().unwrap_or("مصدر").to_string();
        }
        self.live.next_own = self.live.book.sources.iter().filter_map(|o| o.id.strip_prefix("own:")?.parse().ok()).max().unwrap_or(0).max(self.live.next_own) + 1;
        s.id = format!("own:{}", self.live.next_own);
        self.live.adding = true;
        ui.set_live_adding(true);
        ui.set_live_add_note("تجري تجربة المصدر…".into());
        let net = self.net.clone();
        self.rt.spawn(async move {
            let got = live::channels(&net, &s).await;
            on_screen(move |app| {
                let Some(ui) = app.ui.upgrade() else { return };
                app.live.adding = false;
                ui.set_live_adding(false);
                match got {
                    Ok((list, guides)) => {
                        let n = list.len();
                        app.live_links(&s.id, guides);
                        app.live.place = s.id.clone();
                        app.live.group.clear();
                        app.live.lists.insert(s.id.clone(), (list, Some(Instant::now())));
                        app.live.book.sources.push(s.clone());
                        app.live_changed();
                        ui.set_live_add_note(format!("أُضيف «{}»، وفيه {n} قناة", s.name).into());
                        ui.set_live_added(ui.get_live_added() + 1);
                    }
                    Err(e) => ui.set_live_add_note(format!("لم يُضف المصدر: {e}").into()),
                }
            });
        });
    }

    fn live_dress(&self) {
        self.send_picture();
        self.send_sound();
        self.film_send(Command::Boost(100 + (self.cinema.boost * 100.0) as i64));
        self.film_send(Command::Aspect(self.cinema.aspect));
        self.show_tools();
    }

    /// The app left the screen and is back: a channel is joined where it is now, not where it was.
    pub fn live_back(&mut self) {
        if let (Some(ui), true) = (self.ui.upgrade(), self.live_on()) {
            ui.set_film(Image::default());
            self.live_again();
        }
    }
}

/// Laid out from left to right, so the first is given last.
fn chips(all: &[(String, String)]) -> ModelRc<Chip> {
    ModelRc::new(VecModel::from(all.iter().enumerate().rev().map(|(i, g)| Chip { id: i as i32, label: g.1.as_str().into() }).collect::<Vec<_>>()))
}
