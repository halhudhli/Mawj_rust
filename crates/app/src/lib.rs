//! موج — joins the interface to what is behind it.

#[cfg(target_os = "android")]
mod cxx_hash;
mod cast;
mod cinema;
mod downloads;
mod expand;
mod faces;
mod family;
mod halls;
mod touches;
mod find;
mod finder;
mod isles;
mod links;
mod moment;
mod opener;
mod scene;
mod turns;
mod saga;
mod ship;
mod soon;
mod glass;
mod live;
mod mate;
mod mine;
mod me;
mod fame;
mod person;
mod pictures;
mod tablet;
mod said;
mod shelf;
mod swarm;
mod title;
mod reel;
mod tools;
mod works;
mod worlds;
mod remote;
mod badges;

use mawj_core::account::{Account, SERVERS};
use mawj_core::addon::Manifest;
use mawj_core::cache::DiskCache;
use mawj_core::model::{Section, Title};
use mawj_core::net::Net;
use mawj_core::settings::Settings;
use mawj_core::{addon, arabic, home, mood};
use pictures::{Job, Pictures};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

slint::include_modules!();

const HOME: usize = 0;
const PAGES: usize = 6;
const MOOD_KEY: &str = "mood";
const TITLE_KEY: &str = "title";
/// How the rows of someone's page begin.
const PERSON_KEY: &str = "person:";
/// Posters kept in memory; beyond this the longest-unused ones are dropped (the disk still has them).
const POSTERS_IN_MEMORY: usize = 140;
const HERO_EVERY: Duration = Duration::from_secs(8);
/// Seconds before an empty page asks again by itself.
const RETRY_AFTER: &[u64] = &[2, 4, 8, 15, 30, 60];
/// A page is asked for again when it is opened this long after its last load.
const FRESH_FOR: Duration = Duration::from_secs(30 * 60);

#[derive(Default)]
struct Page {
    sections: Vec<Section>,
    rows: Rc<VecModel<Row>>,
    loading: bool,
    loaded: Option<Instant>,
    failures: u32,
}

struct App {
    ui: slint::Weak<MainWindow>,
    rt: tokio::runtime::Handle,
    net: Net,
    pictures: Arc<Pictures>,
    pages_disk: DiskCache,
    dir: PathBuf,
    /// What can be fetched again; the system may empty it whenever it needs the room.
    cache: PathBuf,
    /// Set by the preview only; otherwise the profile's add-ons are used.
    fixed_addons: Vec<String>,
    manifests: Vec<Manifest>,
    account: Account,
    me: me::Me,
    people: me::People,
    /// A profile has been entered since the app was opened.
    inside: bool,
    /// Moves on when the profile changes, so late answers for the previous one are dropped.
    epoch: u32,
    title: title::TitlePage,
    cinema: cinema::Cinema,
    search: find::Search,
    expanded: expand::Expanded,
    /// Where each row came from, to ask for the rest of it.
    row_urls: std::collections::HashMap<String, String>,
    downloads: downloads::Downloads,
    faces: faces::Faces,
    said: said::Said,
    worlds: worlds::Worlds,
    badges: badges::Badges,
    live: live::Live,
    shelf: shelf::Shelf,
    mate: mate::Mate,
    finder: finder::Finder,
    persons: person::Persons,
    fames: fame::Fames,
    swarms: swarm::Swarms,
    mine: mine::Mine,
    works: works::Works,
    links: links::Links,
    isles: isles::Isles,
    soon: soon::Soon,
    sagas: saga::Sagas,
    ship: ship::Aboard,
    moments: moment::Moments,
    home: family::Household,
    halls: halls::Halls,
    touches: touches::Touches,
    turns: turns::Turns,
    finger_wait: Timer,
    settings: Settings,
    pages: [Page; PAGES],
    mood: Option<usize>,
    mood_titles: Vec<Title>,
    mood_rows: Rc<VecModel<Row>>,
    hero: Vec<Title>,
    hero_at: usize,
    hero_front_b: bool,
    used: VecDeque<(usize, String, usize)>,
    hero_timer: Timer,
    toast_timer: Timer,
    started: Instant,
    first_rows: Option<(Duration, bool)>,
    slowest: Option<(Duration, String)>,
    keep_soon: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs on the screen's thread with the app's state.
/// A row's place on a page, and whether its titles are still on their way.
struct Place {
    key: String,
    title: String,
    waiting: bool,
}

fn with_app(f: impl FnOnce(&mut App)) {
    APP.with(|a| {
        if let Some(app) = a.borrow_mut().as_mut() {
            f(app)
        }
    });
}

fn on_screen(f: impl FnOnce(&mut App) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || with_app(f));
}

fn card(t: &Title) -> Card {
    let genre = t.genres.first().map(|g| arabic::genre(g));
    let year = t.year.as_deref().map(arabic::years);
    let meta: Vec<&str> = [year.as_deref(), genre].into_iter().flatten().collect();
    Card {
        title: t.name.as_str().into(),
        meta: meta.join(" · ").into(),
        rating: t.rating.clone().unwrap_or_default().into(),
        poster: Image::default(),
        state: 0,
    }
}

fn wide(tag: String, side: String, name: &str, sub: String) -> Wide {
    Wide { tag: tag.into(), side: side.into(), name: name.into(), sub: sub.into(), picture: Image::default(), state: 0, fraction: 0.0, about: "".into() }
}

fn row(s: &Section) -> Row {
    let cards: Vec<Card> = s.items.iter().map(card).collect();
    Row { key: s.key.as_str().into(), title: s.title.as_str().into(), loading: false, ranked: false, cards: ModelRc::new(VecModel::from(cards)) }
}

fn poster_urls(t: &Title) -> Vec<String> {
    let Some(p) = &t.poster else { return Vec::new() };
    let sharper = p.replace("/poster/small/", "/poster/medium/");
    if sharper == *p { vec![sharper] } else { vec![sharper, p.clone()] }
}

fn to_image(p: mawj_core::picture::Pixels) -> Image {
    Image::from_rgba8_premultiplied(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&p.rgba, p.width, p.height))
}

impl App {
    fn title(&self, page: usize, key: &str, at: usize) -> Option<&Title> {
        if key == MOOD_KEY {
            return self.mood_titles.get(at);
        }
        if key.starts_with(TITLE_KEY) {
            return self.title.lists.iter().find(|l| l.0 == key)?.1.get(at);
        }
        if key.starts_with(PERSON_KEY) {
            return self.person_title(key, at);
        }
        if key.starts_with(isles::HERE) {
            return self.isles.sections.iter().find(|s| s.key == key)?.items.get(at);
        }
        self.pages.get(page)?.sections.iter().find(|s| s.key == key)?.items.get(at)
    }

    fn rows_of(&self, page: usize, key: &str) -> &Rc<VecModel<Row>> {
        match key {
            MOOD_KEY => &self.mood_rows,
            _ if key.starts_with(TITLE_KEY) => &self.title.similar_rows,
            _ if key.starts_with(PERSON_KEY) => self.person_model(key),
            _ if key.starts_with(isles::HERE) => &self.isles.rows,
            _ => &self.pages[page].rows,
        }
    }

    /// Changes one card without touching the rest of the page.
    fn edit_card(&self, page: usize, key: &str, at: usize, f: impl FnOnce(&mut Card)) {
        let Some(row) = self.rows_of(page, key).iter().find(|r| r.key == key) else { return };
        if let Some(mut c) = row.cards.row_data(at) {
            f(&mut c);
            row.cards.set_row_data(at, c);
        }
    }

    fn pixels(&self, length: f32) -> u32 {
        (length * self.ui.upgrade().map_or(1.0, |ui| ui.window().scale_factor())).round() as u32
    }

    /// Large enough for the widest episode card.
    fn wide_size(&self) -> (u32, u32) {
        let w = self.pixels(350.0).min(900);
        (w, w * 9 / 16)
    }

    fn ask_picture(&self, urls: Vec<String>, width: u32, height: u32, radius: f32, done: impl FnOnce(&mut App, Option<Image>) + Send + 'static) {
        let done = Box::new(move |p: Option<mawj_core::picture::Pixels>| on_screen(move |app| done(app, p.map(to_image))));
        self.pictures.ask(Job { urls, width, height, radius, whole: false, done });
    }

    /// The add-ons that are on, as the owner arranged them here.
    fn addons(&self) -> Vec<String> {
        self.own().lines(&self.given_addons()).into_iter().filter(|l| l.on).map(|l| l.url).collect()
    }

    /// What the account gives, or what everyone starts with.
    fn given_addons(&self) -> Vec<String> {
        if !self.fixed_addons.is_empty() {
            self.fixed_addons.clone()
        } else if !self.me.addons.is_empty() {
            self.me.addons.clone()
        } else {
            addon::DEFAULT_ADDONS.iter().map(|s| s.to_string()).collect()
        }
    }

    /// Another profile: nothing of the previous one may stay on screen.
    fn forget_pages(&mut self) {
        self.epoch += 1;
        self.manifests.clear();
        self.hero.clear();
        self.used.clear();
        self.close_titles();
        self.close_expanded();
        self.isles_forget();
        self.soon_forget();
        self.links.lists.clear();
        self.row_urls.clear();
        self.hero_timer.stop();
        for p in &mut self.pages {
            p.rows.set_vec(vec![]);
            p.sections.clear();
            p.loading = false;
            p.loaded = None;
            p.failures = 0;
        }
        if self.mood.is_some() {
            self.pick_mood(self.mood.unwrap_or_default());
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_hero_info(HeroText::default());
            ui.set_hero_count(0);
            ui.set_hero_a(Image::default());
            ui.set_hero_b(Image::default());
        }
        let _ = std::fs::remove_file(self.dir.join("home.json"));
    }

    /// The same profile with other add-ons or another order: what is on screen gives way row by row.
    fn renew_pages(&mut self) {
        self.epoch += 1;
        for p in &mut self.pages {
            p.loading = false;
            p.loaded = None;
        }
        self.load(HOME, true);
        self.build_going();
    }

    fn need_poster(&mut self, page: usize, key: &str, at: usize) {
        let Some(t) = self.title(page, key, at) else { return };
        let (urls, id) = (poster_urls(t), t.key());
        let place = (page, key.to_string(), at);
        self.used.retain(|u| *u != place);
        self.used.push_back(place);
        let mut state = 1;
        self.edit_card(page, key, at, |c| state = c.state);
        if state == 1 {
            return;
        }
        if urls.is_empty() {
            self.edit_card(page, key, at, |c| c.state = 2);
            return;
        }
        let Some(ui) = self.ui.upgrade() else { return };
        let scale = ui.window().scale_factor();
        let width = (ui.get_card_width() * scale).round() as u32;
        let height = (ui.get_card_width() * 1.5 * scale).round() as u32;
        let key = key.to_string();
        self.pictures.ask(Job {
            urls,
            width,
            height,
            radius: 14.0 * scale,
            whole: false,
            done: Box::new(move |p| {
                on_screen(move |app| {
                    // The row may have changed while the picture was on its way.
                    if app.title(page, &key, at).map(Title::key).as_deref() != Some(id.as_str()) {
                        return;
                    }
                    app.edit_card(page, &key, at, |c| match p {
                        Some(p) => {
                            c.poster = to_image(p);
                            c.state = 1;
                        }
                        None => c.state = 2,
                    });
                    app.drop_old_posters();
                })
            }),
        });
    }

    fn drop_old_posters(&mut self) {
        while self.used.len() > POSTERS_IN_MEMORY {
            let Some((page, key, at)) = self.used.pop_front() else { return };
            self.edit_card(page, &key, at, |c| {
                c.poster = Image::default();
                c.state = 0;
            });
        }
    }

    fn set_error(&self, page: usize, text: &str) {
        let Some(ui) = self.ui.upgrade() else { return };
        match page {
            0 => ui.set_home_error(text.into()),
            1 => ui.set_movie_error(text.into()),
            _ => ui.set_series_error(text.into()),
        }
    }

    fn show_loading(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_loading(self.pages.iter().any(|p| p.loading));
        }
    }

    fn load(&mut self, page: usize, force: bool) {
        let Some(p) = self.pages.get_mut(page) else { return };
        if p.loading || (!force && p.loaded.is_some_and(|t| t.elapsed() < FRESH_FOR)) {
            return;
        }
        p.loading = true;
        self.set_error(page, "");
        self.show_loading();
        let (net, disk, addons, choices) = (self.net.clone(), self.pages_disk.clone(), self.addons(), self.me.choices.clone());
        let own = self.own();
        let epoch = self.epoch;
        let on_screen = move |f: Box<dyn FnOnce(&mut App) + Send>| {
            on_screen(move |app| {
                if app.epoch == epoch {
                    f(app)
                }
            })
        };
        self.rt.spawn(async move {
            let mut told = home::manifests(&net, &disk, &addons);
            let mut known: Vec<Option<Manifest>> = vec![None; addons.len()];
            let (mut news, mut all_told) = home::first_told(&mut told, addons.len()).await;
            let (rows_in, mut rows_out) = tokio::sync::mpsc::unbounded_channel();
            let (mut asked, mut answered): (HashSet<String>, HashSet<String>) = Default::default();
            let mut plan: Vec<(String, String)> = Vec::new();
            // A row that failed is known to exist; an add-on that failed may have rows nobody knows of.
            let mut unheard = false;
            let (mut waiting, mut error, mut slowest) = (0usize, None, (Duration::ZERO, String::new()));
            loop {
                let mut changed = false;
                for t in news.drain(..) {
                    // Only the server's name: the rest of the address may hold a private key.
                    let host = addons[t.place].split('/').nth(2).unwrap_or("").to_string();
                    let name = t.result.as_ref().map(|m| m.name.clone()).unwrap_or(host);
                    if t.took > slowest.0 {
                        slowest = (t.took, name);
                        let (took, name) = slowest.clone();
                        on_screen(Box::new(move |app| app.note_slowest(took, name)));
                    }
                    let (url, said) = (addons[t.place].clone(), t.result.clone());
                    on_screen(Box::new(move |app| app.shelf_told(&url, said)));
                    match t.result {
                        Ok(m) => {
                            known[t.place] = Some(m);
                            changed = true;
                        }
                        Err(e) => {
                            unheard |= known[t.place].is_none();
                            error = Some(e);
                        }
                    }
                }
                if changed {
                    let manifests: Vec<Manifest> = known.iter().flatten().cloned().collect();
                    let mut wanted = shelf::wanted(page, &manifests, &choices, &own);
                    on_screen(Box::new(move |app| {
                        if app.manifests != manifests {
                            app.manifests = manifests;
                            // Only now is it known who can describe what was being watched.
                            app.build_going();
                        }
                    }));
                    plan = wanted.iter().map(|r| (r.key.clone(), r.title.clone())).collect();
                    let places: Vec<Place> = plan.iter().map(|(k, t)| Place { key: k.clone(), title: t.clone(), waiting: !answered.contains(k) }).collect();
                    let urls: Vec<(String, String)> = wanted.iter().map(|r| (r.key.clone(), r.url.clone())).collect();
                    on_screen(Box::new(move |app| {
                        app.row_urls.extend(urls);
                        app.lay_out(page, places, false);
                    }));
                    wanted.retain(|r| asked.insert(r.key.clone()));
                    waiting += wanted.len();
                    let keys: Vec<String> = wanted.iter().map(|r| r.key.clone()).collect();
                    let mut rx = home::stream_rows(&net, wanted);
                    let rows_in = rows_in.clone();
                    tokio::spawn(async move {
                        while let Some((i, r)) = rx.recv().await {
                            let _ = rows_in.send((keys[i].clone(), r));
                        }
                    });
                }
                if waiting == 0 && all_told {
                    break;
                }
                tokio::select! {
                    t = told.recv(), if !all_told => match t {
                        Some(t) => news.push(t),
                        None => all_told = true,
                    },
                    Some((key, result)) = rows_out.recv(), if waiting > 0 => {
                        waiting -= 1;
                        answered.insert(key.clone());
                        let (k, came) = (key.clone(), result.clone());
                        on_screen(Box::new(move |app| app.shelf_row(&k, &came)));
                        match result {
                            Ok(s) if !s.items.is_empty() => on_screen(Box::new(move |app| app.row_arrived(page, s))),
                            Ok(_) => on_screen(Box::new(move |app| app.row_missing(page, &key, true))),
                            Err(e) => {
                                error = Some(e);
                                on_screen(Box::new(move |app| app.row_missing(page, &key, false)));
                            }
                        }
                    }
                }
            }
            // Rows nobody offers any more leave only when every add-on has been heard.
            if !unheard && !plan.is_empty() {
                let places = plan.into_iter().map(|(key, title)| Place { key, title, waiting: false }).collect();
                on_screen(Box::new(move |app| app.lay_out(page, places, true)));
            }
            on_screen(Box::new(move |app| app.finish(page, error)));
        });
    }

    /// Puts an empty place for every row in its final order. Until every add-on has been heard
    /// (`whole`), rows from last time that no one has claimed yet stay at the end.
    fn lay_out(&mut self, page: usize, plan: Vec<Place>, whole: bool) {
        let p = &mut self.pages[page];
        let old: Vec<Row> = p.rows.iter().collect();
        let mut rows: Vec<Row> = plan
            .iter()
            .filter_map(|w| {
                old.iter().find(|r| r.key == w.key.as_str()).cloned().map(|r| Row { title: w.title.as_str().into(), ..r }).or_else(|| {
                    w.waiting.then(|| Row { key: w.key.as_str().into(), title: w.title.as_str().into(), loading: true, ranked: false, cards: ModelRc::default() })
                })
            })
            .collect();
        for w in &plan {
            if let Some(s) = p.sections.iter_mut().find(|s| s.key == w.key) {
                s.title = w.title.clone();
            }
        }
        if whole {
            p.sections.retain(|s| plan.iter().any(|w| w.key == s.key));
        } else {
            rows.extend(old.iter().filter(|r| !plan.iter().any(|w| r.key == w.key.as_str())).cloned());
        }
        if rows.len() == old.len() && rows.iter().zip(&old).all(|(a, b)| a.key == b.key && a.title == b.title) {
            return;
        }
        p.rows.set_vec(rows);
    }

    fn row_arrived(&mut self, page: usize, mut s: Section) {
        self.note_first_rows(false);
        let p = &mut self.pages[page];
        let Some((at, place)) = p.rows.iter().enumerate().find(|(_, r)| r.key == s.key.as_str()) else { return };
        // It may have been named anew since it was asked for.
        s.title = place.title.to_string();
        match p.sections.iter_mut().find(|o| o.key == s.key) {
            // The same titles as last time: the pictures already on screen stay.
            Some(old) if *old == s => return,
            Some(old) => *old = s.clone(),
            None => p.sections.push(s.clone()),
        }
        self.used.retain(|u| !(u.0 == page && u.1 == s.key));
        p.rows.set_row_data(at, row(&s));
        if page == HOME && self.hero.is_empty() {
            self.build_hero();
        }
        // Kept soon, not only when the slowest row is in: the app may be closed before that.
        if page == HOME && !self.keep_soon {
            self.keep_soon = true;
            Timer::single_shot(Duration::from_secs(4), || {
                with_app(|app| {
                    app.keep_soon = false;
                    app.keep_home();
                })
            });
        }
    }

    fn row_missing(&mut self, page: usize, key: &str, empty_now: bool) {
        let p = &mut self.pages[page];
        // A row that failed keeps what it showed before; one with nothing to show gives up its place.
        if !empty_now && p.sections.iter().any(|s| s.key == key) {
            return;
        }
        p.sections.retain(|s| s.key != key);
        if let Some(at) = p.rows.iter().position(|r| r.key == key) {
            p.rows.remove(at);
        }
    }

    fn finish(&mut self, page: usize, error: Option<String>) {
        let p = &mut self.pages[page];
        p.loading = false;
        let empty = p.sections.is_empty();
        // One row that never comes is no reason to ask for all of them each time the page is opened.
        p.loaded = if error.is_none() { Some(Instant::now()) } else if empty { None } else { Instant::now().checked_sub(FRESH_FOR - Duration::from_secs(300)) };
        p.failures = if empty { p.failures + 1 } else { 0 };
        let wait = RETRY_AFTER.get(p.failures.wrapping_sub(1) as usize).copied();
        let order: Vec<SharedString> = p.rows.iter().map(|r| r.key).collect();
        p.sections.sort_by_key(|s| order.iter().position(|k| *k == s.key.as_str()));
        self.show_loading();
        if empty {
            let why = error.as_deref().unwrap_or("لا توجد صفوف في الإضافات المثبّتة");
            self.set_error(page, &format!("يُرجى التحقق من الاتصال بالإنترنت.\n({why})"));
            // The tablet may only just be joining the network: ask again without being told to.
            if let Some(wait) = wait {
                Timer::single_shot(Duration::from_secs(wait), move || {
                    with_app(|app| {
                        if app.pages[page].sections.is_empty() {
                            app.load(page, true)
                        }
                    })
                });
            }
        } else if error.is_some() && self.ui.upgrade().is_some_and(|ui| ui.get_tab() != shelf::SETTINGS as i32) {
            self.toast("لم تصل بعض الصفوف، والسبب في الإعدادات ثم الإضافات");
        }
        if page == HOME && !empty {
            self.build_hero();
            self.keep_home();
        }
        if page == HOME {
            self.isles_again();
            self.own_rows();
            self.links_sync(false);
        }
    }

    fn keep_home(&self) {
        let p = &self.pages[HOME];
        if p.sections.is_empty() {
            return;
        }
        let order: Vec<SharedString> = p.rows.iter().map(|r| r.key).collect();
        let (dir, mut sections) = (self.dir.clone(), p.sections.clone());
        sections.sort_by_key(|s| order.iter().position(|k| *k == s.key.as_str()));
        self.rt.spawn_blocking(move || home::save_snapshot(&dir, &sections));
    }

    fn note_slowest(&mut self, took: Duration, name: String) {
        if self.slowest.as_ref().is_none_or(|s| took > s.0) {
            self.slowest = Some((took, name));
            self.report();
        }
    }

    fn note_first_rows(&mut self, from_disk: bool) {
        if self.first_rows.is_none() {
            self.first_rows = Some((self.started.elapsed(), from_disk));
            self.report();
        }
    }

    fn report(&self) {
        let (Some(ui), Some((t, disk))) = (self.ui.upgrade(), self.first_rows) else { return };
        let from = if disk { "من النسخة المحفوظة" } else { "من الشبكة" };
        let mut text = format!("ظهرت الصفوف الأولى بعد {:.2} ثانية من بدء التطبيق ({from}).", t.as_secs_f32());
        if let Some((took, name)) = self.slowest.as_ref().filter(|s| s.0 > Duration::from_secs(2)) {
            text += &format!("\nأبطأ إضافة: {name} ({:.1} ثانية)، ولا تنتظرها بقية الصفوف.", took.as_secs_f32());
        }
        ui.set_report(text.into());
    }

    fn build_hero(&mut self) {
        let next = home::hero(&self.pages[HOME].sections);
        if next.is_empty() || next == self.hero {
            return;
        }
        // The title on show stays put when it is still among the new ones.
        let current = self.hero.get(self.hero_at).map(Title::key);
        let stay = current.and_then(|k| next.iter().position(|t| t.key() == k));
        self.hero = next;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_hero_count(self.hero.len() as i32);
        }
        match stay {
            Some(at) => {
                self.hero_at = at;
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_hero_current(at as i32);
                }
            }
            None => self.show_hero(0),
        }
    }

    fn show_hero(&mut self, at: usize) {
        let Some(t) = self.hero.get(at).cloned() else { return };
        let Some(ui) = self.ui.upgrade() else { return };
        self.hero_at = at;
        let size = ui.window().size();
        // Wide enough to be sharp, small enough to appear at once.
        let width = size.width.clamp(640, 1920);
        let id = t.key();
        self.pictures.ask(Job {
            urls: t.background.clone().into_iter().collect(),
            width,
            height: width * 9 / 16,
            radius: 0.0,
            whole: false,
            done: Box::new(move |p| {
                on_screen(move |app| {
                    if app.hero.get(app.hero_at).map(Title::key).as_deref() != Some(id.as_str()) {
                        return;
                    }
                    let Some(ui) = app.ui.upgrade() else { return };
                    // Words and picture change together.
                    let image = p.map(to_image).unwrap_or_default();
                    app.hero_front_b = !app.hero_front_b;
                    if app.hero_front_b { ui.set_hero_b(image) } else { ui.set_hero_a(image) }
                    ui.set_hero_front_b(app.hero_front_b);
                    let genres: Vec<&str> = t.genres.iter().take(2).map(|g| arabic::genre(g)).collect();
                    let facts: Vec<String> = [t.year.as_deref().map(arabic::years), (!genres.is_empty()).then(|| genres.join("، ")), t.runtime.as_deref().and_then(arabic::runtime)]
                        .into_iter()
                        .flatten()
                        .collect();
                    ui.set_hero_info(HeroText {
                        title: t.name.as_str().into(),
                        rating: t.rating.clone().unwrap_or_default().into(),
                        facts: facts.join("  ·  ").into(),
                        about: t.description.clone().unwrap_or_default().into(),
                    });
                    ui.set_hero_current(app.hero_at as i32);
                    app.schedule_hero();
                })
            }),
        });
    }

    fn schedule_hero(&self) {
        self.hero_timer.stop();
        if self.settings.hero_rotation && self.hero.len() > 1 {
            self.hero_timer.start(TimerMode::SingleShot, HERO_EVERY, || {
                with_app(|app| {
                    let home = app.ui.upgrade().is_some_and(|ui| ui.get_tab() == 0 && ui.get_layer() == 0 && !ui.get_mate_over());
                    if home {
                        app.show_hero((app.hero_at + 1) % app.hero.len().max(1));
                    } else {
                        app.schedule_hero();
                    }
                })
            });
        }
    }

    fn pick_mood(&mut self, at: usize) {
        self.mood = (self.mood != Some(at)).then_some(at);
        self.used.retain(|u| u.1 != MOOD_KEY);
        self.mood_titles = self.mood.map(|m| mood::matches(&self.pages[HOME].sections, m, addon::ROW_LIMIT)).unwrap_or_default();
        match self.mood {
            Some(m) if !self.mood_titles.is_empty() => self.mood_rows.set_vec(vec![row(&Section {
                key: MOOD_KEY.into(),
                title: format!("على مزاج «{}»", mood::MOODS[m].0),
                kind: String::new(),
                items: self.mood_titles.clone(),
            })]),
            Some(_) => {
                self.mood_rows.set_vec(vec![]);
                self.toast("لا يوجد في الرئيسية ما يناسب هذا المزاج الآن");
            }
            None => self.mood_rows.set_vec(vec![]),
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mood(self.mood.map_or(-1, |m| m as i32));
        }
    }

    fn toast(&self, text: &str) {
        self.toast_for(text, "", 2600);
    }

    fn toast_for(&self, text: &str, act: &str, long: u64) {
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_toast_act(act.into());
        // The same words again would change nothing.
        if ui.get_toast() == text {
            ui.set_toast("".into());
        }
        ui.set_toast(text.into());
        let weak = self.ui.clone();
        self.toast_timer.start(TimerMode::SingleShot, Duration::from_millis(long), move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_toast("".into());
            }
        });
    }

    /// Words with something to press beside them, such as a way back.
    fn toast_with(&mut self, text: &str, act: &str, then: impl FnOnce(&mut App) + 'static) {
        self.touches.undo = Some(Box::new(then));
        self.toast_for(text, act, 6000);
    }

    fn apply_settings(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let o = ui.global::<Options>();
        o.set_wave_motion(self.settings.wave_motion);
        o.set_icon_motion(self.settings.icon_motion);
        o.set_hero_rotation(self.settings.hero_rotation);
        o.set_mood_compass(self.settings.mood_compass);
        o.set_rating_badge(self.settings.rating_badge);
        o.set_continue_row(self.settings.continue_row);
        o.set_remember_profile(self.settings.remember_profile);
        o.set_hold_speed(self.settings.hold_speed);
        o.set_arabic_subtitles(self.settings.arabic_subtitles);
        o.set_next_card(self.settings.next_card);
        o.set_hardware(self.settings.hardware);
        o.set_sync_progress(self.settings.sync_progress);
        o.set_level_swipes(self.settings.level_swipes);
        o.set_seek_swipes(self.settings.seek_swipes);
        o.set_skip_button(self.settings.skip_button);
        o.set_skip_alone(self.settings.skip_alone);
        o.set_float_on_leave(self.settings.float_on_leave);
        o.set_wifi_only(self.settings.wifi_only);
        o.set_keep_searches(self.settings.keep_searches);
        o.set_translate(self.settings.translate);
        o.set_next_row(self.settings.next_row);
        o.set_isles_row(self.settings.isles);
        o.set_poster_turn(self.settings.poster_turn);
        o.set_poster_size(mawj_core::settings::POSTERS[(self.settings.posters as usize).min(3)].1);
        ui.set_film_skip(self.settings.skip_seconds as i32);
    }

    fn set_option(&mut self, which: i32, on: bool) {
        if which == 26 && on && self.torrent_asks(None) {
            return self.show_settings();
        }
        let s = &mut self.settings;
        match which {
            0 => s.wave_motion = on,
            1 => s.icon_motion = on,
            2 => s.hero_rotation = on,
            3 => s.mood_compass = on,
            4 => s.rating_badge = on,
            5 => s.continue_row = on,
            6 => s.remember_profile = on,
            7 => s.arabic_subtitles = on,
            8 => s.hold_speed = on,
            9 => s.next_card = on,
            10 => s.hardware = on,
            11 => s.sync_progress = on,
            12 => s.level_swipes = on,
            13 => s.seek_swipes = on,
            14 => s.skip_button = on,
            15 => s.skip_alone = on,
            16 => s.float_on_leave = on,
            17 => s.wifi_only = on,
            18 => s.keep_searches = on,
            20 => s.subtitle_bold = on,
            21 => s.subtitle_background = on,
            22 => s.clear_speech = on,
            23 => s.night_sound = on,
            24 => s.even_sound = on,
            25 => s.wide_sound = on,
            26 => s.torrents = on,
            27 => s.share_torrents = on,
            28 => s.theme_by_day = on,
            30 => s.next_row = on,
            31 => s.isles = on,
            32 => s.top_ten = on,
            33 => s.because = on,
            35 => s.sounds = on,
            36 => s.calm_sea = on,
            37 => s.evening = on,
            38 => s.memories = on,
            39 => s.poster_turn = on,
            _ => s.translate = on,
        }
        self.apply_settings();
        if self.ui.upgrade().is_some_and(|ui| ui.get_tab() == shelf::SETTINGS as i32) {
            self.show_settings();
        }
        self.schedule_hero();
        if which == 32 || which == 33 {
            self.own_rows();
        }
        match which {
            35 if on => self.sound(touches::GLINT),
            37 | 38 => self.evenings_plan(true),
            _ => {}
        }
        if which == 28 {
            self.world_apply();
        }
        if which == 10 {
            self.film_send(mawj_player::Command::Hardware(on));
        }
        self.save_settings();
    }

    fn save_settings(&self) {
        let (settings, dir) = (self.settings, self.dir.clone());
        self.rt.spawn_blocking(move || settings.save(&dir));
    }

    fn clear_pictures(&mut self) {
        self.torrent_clear();
        let cache = self.cache.clone();
        self.rt.spawn_blocking(move || {
            for (name, _) in FETCHED {
                DiskCache::new(cache.join(name)).clear();
            }
            on_screen(|app| {
                app.toast("حُذفت الملفات المؤقتة");
                app.enter_settings();
            });
        });
    }
}

/// What can be fetched again, and the room each may take between two starts.
const FETCHED: &[(&str, u64)] = &[("pictures", 300 << 20), ("pages", 60 << 20), ("live", 30 << 20), ("subtitles", 30 << 20), ("guides", 20 << 20)];

/// The system's own folder for such things, so that its «clear cache» clears them too.
fn cache_beside(dir: &std::path::Path) -> PathBuf {
    let Some(cache) = dir.parent().map(|p| p.join("cache")).filter(|_| cfg!(target_os = "android")) else { return dir.to_path_buf() };
    if std::fs::create_dir_all(&cache).is_err() {
        return dir.to_path_buf();
    }
    // Earlier versions kept them among the app's own files.
    for (name, _) in FETCHED {
        let (old, new) = (dir.join(name), cache.join(name));
        if old.exists() && (new.exists() || std::fs::rename(&old, &new).is_err()) {
            let _ = std::fs::remove_dir_all(&old);
        }
    }
    cache
}

/// Opens the app. `addons` replaces the profile's list when it is not empty, and `service` the
/// address and key of the account service; the preview uses both.
pub fn run(dir: PathBuf, addons: Vec<String>, service: Option<(String, String)>) -> Result<(), Box<dyn std::error::Error>> {
    let started = Instant::now();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(3).max_blocking_threads(6).enable_all().build()?;
    let net = Net::new()?;
    let cache = cache_beside(&dir);
    let pictures = Pictures::start(&rt, net.clone(), DiskCache::new(cache.join("pictures")));
    {
        let cache = cache.clone();
        rt.spawn_blocking(move || {
            for (name, most) in FETCHED {
                DiskCache::new(cache.join(name)).trim(*most);
            }
        });
    }
    let ui = MainWindow::new()?;

    // The client key is public by design, yet it is given to the build and not written here.
    let (servers, key) = match service {
        Some((server, key)) => (vec![server], key),
        None => (SERVERS.iter().map(|s| s.to_string()).collect(), option_env!("MAWJ_ACCOUNT_KEY").unwrap_or("").to_string()),
    };
    let account = Account::new(net.clone(), servers, key, &dir);
    let mut app = App {
        ui: ui.as_weak(),
        rt: rt.handle().clone(),
        net,
        pictures,
        pages_disk: DiskCache::new(cache.join("pages")),
        settings: Settings::load(&dir),
        me: me::Me::load(&dir),
        dir,
        cache,
        fixed_addons: addons,
        manifests: Vec::new(),
        account,
        people: Default::default(),
        inside: false,
        epoch: 0,
        title: Default::default(),
        cinema: Default::default(),
        search: Default::default(),
        expanded: Default::default(),
        row_urls: Default::default(),
        downloads: Default::default(),
        faces: Default::default(),
        said: Default::default(),
        worlds: Default::default(),
        badges: Default::default(),
        live: Default::default(),
        shelf: Default::default(),
        mate: Default::default(),
        finder: Default::default(),
        persons: Default::default(),
        works: Default::default(),
        fames: Default::default(),
        swarms: Default::default(),
        mine: Default::default(),
        links: Default::default(),
        isles: Default::default(),
        soon: Default::default(),
        sagas: Default::default(),
        ship: Default::default(),
        moments: Default::default(),
        home: Default::default(),
        halls: Default::default(),
        touches: Default::default(),
        turns: Default::default(),
        finger_wait: Timer::default(),
        pages: Default::default(),
        mood: None,
        mood_titles: Vec::new(),
        mood_rows: Default::default(),
        hero: Vec::new(),
        hero_at: 0,
        hero_front_b: false,
        used: VecDeque::new(),
        hero_timer: Timer::default(),
        toast_timer: Timer::default(),
        started,
        first_rows: None,
        slowest: None,
        keep_soon: false,
    };

    ui.set_version(match option_env!("GITHUB_RUN_NUMBER") {
        Some(n) => format!("0.22.{n}").into(),
        None => "للمعاينة".into(),
    });
    ui.set_home_rows(app.pages[0].rows.clone().into());
    ui.set_movie_rows(app.pages[1].rows.clone().into());
    ui.set_series_rows(app.pages[2].rows.clone().into());
    ui.set_mood_rows(app.mood_rows.clone().into());
    // Laid out from left to right, so the first mood is given last.
    let moods: Vec<Chip> = mood::MOODS.iter().enumerate().rev().map(|(i, m)| Chip { label: m.0.into(), id: i as i32 }).collect();
    ui.set_moods(ModelRc::new(VecModel::from(moods)));
    app.apply_settings();
    remote::wire(&ui);
    worlds::wire(&ui, &mut app);
    badges::wire(&ui, &mut app);
    faces::wire(&ui, &mut app);
    said::wire(&ui, &mut app);
    live::wire(&ui, &mut app);
    shelf::wire(&ui, &mut app);
    mate::wire(&ui);
    finder::wire(&ui);
    title::wire(&ui, &app.title);
    person::wire(&ui, &app.persons);
    works::wire(&ui, &mut app);
    fame::wire(&ui, &app);
    swarm::wire(&ui, &app);
    mine::wire(&ui, &app);
    links::wire(&ui, &mut app);
    isles::wire(&ui, &app);
    soon::wire(&ui);
    saga::wire(&ui, &app);
    ship::wire(&ui);
    family::wire(&ui, &mut app);
    halls::wire(&ui, &app);
    touches::wire(&ui, &mut app);
    turns::wire(&ui);
    opener::wire(&ui);
    me::wire(&ui, &app.people, &app.account);
    cinema::wire(&ui, &app.cinema);
    tools::wire(&ui);
    reel::wire(&ui);
    cast::wire(&ui);
    find::wire(&ui, &mut app);
    expand::wire(&ui);
    downloads::wire(&ui, &mut app);
    app.cinema.tools.marks = mawj_core::marks::load(&app.dir);

    // The last home page is on screen before the network is even asked.
    // A locked profile's page waits for its code.
    let open = app.settings.remember_profile && app.me.profile.as_ref().is_none_or(|p| !p.pin_enabled);
    let saved = if open { home::load_snapshot(&app.dir) } else { Vec::new() };
    if !saved.is_empty() {
        app.pages[HOME].rows.set_vec(saved.iter().map(row).collect::<Vec<_>>());
        app.pages[HOME].sections = saved;
        app.note_first_rows(true);
    }
    // Someone who comes for one work is not kept at the door.
    if !app.jump_look() {
        app.opener_begin(false);
    }
    APP.with(|a| *a.borrow_mut() = Some(app));

    // Every call from the interface waits for the current step to end, so state is never borrowed twice.
    ui.on_need(|page, key, at| later(move |app| app.need_poster(page as usize, &key, at as usize)));
    ui.on_open(|page, key, at| {
        later(move |app| {
            if let Some(t) = app.title(page as usize, &key, at as usize).cloned() {
                let from = if page as usize == expand::EXPANDED { app.expanded_from().unwrap_or(0) } else { page as usize };
                if from == find::SEARCH {
                    app.keep_search();
                }
                app.open_title(t);
            }
        })
    });
    ui.on_hold(|page, key, at| {
        later(move |app| {
            if let Some(t) = app.title(page as usize, &key, at as usize).cloned() {
                app.mate_about(t);
            }
        })
    });
    ui.on_open_hero(|| {
        later(|app| {
            if let Some(t) = app.hero.get(app.hero_at).cloned() {
                app.open_title(t);
            }
        })
    });
    let weak = ui.as_weak();
    ui.on_go_back(move || {
        let Some(ui) = weak.upgrade() else { return };
        if ui.get_layer() == 1 {
            ui.invoke_title_back();
        } else if ui.get_layer() == 4 {
            later(|app| app.sources_back_key());
        } else if ui.get_layer() == 5 {
            later(|app| app.film_back_key());
        } else {
            let layer = ui.get_layer();
            later(move |app| app.leave_layer(layer));
        }
    });
    ui.on_go(|i| later(move |app| app.show_hero(i as usize)));
    ui.on_pick_mood(|i| later(move |app| app.pick_mood(i as usize)));
    ui.on_retry(|p| later(move |app| app.load(p as usize, true)));
    ui.on_enter(|t| later(move |app| app.enter_tab(t as usize)));
    ui.on_set_option(|i, on| later(move |app| app.set_option(i, on)));
    ui.on_clear_pictures(|| later(|app| app.clear_pictures()));
    ui.on_leave(|| {
        let _ = slint::quit_event_loop();
    });

    // The player draws beside the interface and needs to know its drawing context.
    let weak = ui.as_weak();
    let told = ui.window().set_rendering_notifier(move |state, _| match state {
        slint::RenderingState::RenderingSetup => {
            let screen = mawj_player::gl::Shared::here().ok();
            later(move |app| app.screen_changed(screen));
        }
        slint::RenderingState::RenderingTeardown => {
            opener::torn();
            with_app(|app| app.screen_changed(None))
        }
        slint::RenderingState::AfterRendering => {
            if let Some(ui) = weak.upgrade() {
                finder::drawn(ui.window().size());
                if opener::drawn(ui.window().size()) {
                    let weak = weak.clone();
                    Timer::single_shot(Duration::ZERO, move || {
                        if let Some(ui) = weak.upgrade() {
                            ui.window().request_redraw();
                        }
                    });
                }
            }
        }
        _ => {}
    });
    if let Err(e) = told {
        eprintln!("the player cannot draw here: {e}");
    }

    later(|app| {
        app.build_hero();
        app.isles_build();
        app.begin();
    });
    let result = ui.run();
    APP.with(|a| a.borrow_mut().take());
    rt.shutdown_background();
    Ok(result?)
}

fn later(f: impl FnOnce(&mut App) + 'static) {
    // Whatever is asked for from the screen comes through here.
    Timer::single_shot(Duration::ZERO, move || {
        with_app(|app| {
            app.touches.last = Instant::now();
            f(app)
        })
    });
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_tag("Mawj").with_max_level(log::LevelFilter::Info));
    std::panic::set_hook(Box::new(|p| log::error!("توقّف: {p}")));
    tablet::meet(&app);
    let dir = app.internal_data_path().unwrap_or_else(|| PathBuf::from("/data/local/tmp/mawj"));
    // «المشهد» may have been touched while the app was away.
    let listen = |e: &slint::android::android_activity::PollEvent<'_>| {
        if matches!(e, slint::android::android_activity::PollEvent::Main(slint::android::android_activity::MainEvent::GainedFocus)) {
            scene::returned();
        }
    };
    if let Err(e) = slint::android::init_with_event_listener(app, listen) {
        log::error!("الواجهة لم تبدأ: {e}");
        return;
    }
    if let Err(e) = run(dir, Vec::new(), None) {
        log::error!("موج توقّف: {e}");
    }
}
