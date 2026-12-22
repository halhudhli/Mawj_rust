//! موج — joins the interface to what is behind it.

#[cfg(target_os = "android")]
mod cxx_hash;
mod pictures;

use mawj_core::cache::DiskCache;
use mawj_core::model::{Section, Title};
use mawj_core::net::Net;
use mawj_core::settings::Settings;
use mawj_core::{addon, arabic, home, mood};
use pictures::{Job, Pictures};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

slint::include_modules!();

const HOME: usize = 0;
const PAGES: usize = 3;
const MOOD_KEY: &str = "mood";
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
    addons: Vec<String>,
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
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs on the screen's thread with the app's state.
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
    let meta: Vec<&str> = [t.year.as_deref(), genre].into_iter().flatten().collect();
    Card {
        title: t.name.as_str().into(),
        meta: meta.join(" · ").into(),
        rating: t.rating.clone().unwrap_or_default().into(),
        poster: Image::default(),
        state: 0,
    }
}

fn row(s: &Section) -> Row {
    let cards: Vec<Card> = s.items.iter().map(card).collect();
    Row { key: s.key.as_str().into(), title: s.title.as_str().into(), loading: false, cards: ModelRc::new(VecModel::from(cards)) }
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
        self.pages.get(page)?.sections.iter().find(|s| s.key == key)?.items.get(at)
    }

    fn rows_of(&self, page: usize, key: &str) -> &Rc<VecModel<Row>> {
        if key == MOOD_KEY { &self.mood_rows } else { &self.pages[page].rows }
    }

    /// Changes one card without touching the rest of the page.
    fn edit_card(&self, page: usize, key: &str, at: usize, f: impl FnOnce(&mut Card)) {
        let Some(row) = self.rows_of(page, key).iter().find(|r| r.key == key) else { return };
        if let Some(mut c) = row.cards.row_data(at) {
            f(&mut c);
            row.cards.set_row_data(at, c);
        }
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
        let (net, disk, addons) = (self.net.clone(), self.pages_disk.clone(), self.addons.clone());
        self.rt.spawn(async move {
            let (manifests, error) = home::manifests(&net, &disk, &addons).await;
            let mut wanted = addon::home_rows(&manifests);
            if page != HOME {
                let kind = if page == 1 { "movie" } else { "series" };
                wanted.retain(|r| r.kind == kind);
                wanted.extend(addon::genre_rows(&manifests, kind));
                for r in &mut wanted {
                    if let Some((name, _)) = r.title.split_once(" · ") {
                        r.title = name.to_string();
                    }
                }
            }
            if wanted.is_empty() {
                on_screen(move |app| app.finish(page, error));
                return;
            }
            let plan: Vec<(String, String)> = wanted.iter().map(|r| (r.key.clone(), r.title.clone())).collect();
            let keys: Vec<String> = plan.iter().map(|p| p.0.clone()).collect();
            on_screen(move |app| app.lay_out(page, plan));
            let mut rx = home::stream_rows(&net, wanted);
            let mut error = None;
            while let Some((i, result)) = rx.recv().await {
                match result {
                    Ok(s) if !s.items.is_empty() => on_screen(move |app| app.row_arrived(page, s)),
                    Ok(_) => {
                        let key = keys[i].clone();
                        on_screen(move |app| app.row_missing(page, &key, true));
                    }
                    Err(e) => {
                        error = Some(e);
                        let key = keys[i].clone();
                        on_screen(move |app| app.row_missing(page, &key, false));
                    }
                }
            }
            on_screen(move |app| app.finish(page, error));
        });
    }

    /// Puts an empty place for every row in its final order, so nothing jumps as rows arrive.
    fn lay_out(&mut self, page: usize, plan: Vec<(String, String)>) {
        let p = &mut self.pages[page];
        let same = p.rows.row_count() == plan.len() && p.rows.iter().zip(&plan).all(|(r, w)| r.key == w.0.as_str());
        if same {
            return;
        }
        let old: Vec<Row> = p.rows.iter().collect();
        let rows: Vec<Row> = plan
            .iter()
            .map(|(key, title)| {
                old.iter().find(|r| r.key == key.as_str()).cloned().unwrap_or_else(|| Row {
                    key: key.as_str().into(),
                    title: title.as_str().into(),
                    loading: true,
                    cards: ModelRc::default(),
                })
            })
            .collect();
        p.sections.retain(|s| plan.iter().any(|w| w.0 == s.key));
        p.rows.set_vec(rows);
    }

    fn row_arrived(&mut self, page: usize, s: Section) {
        self.note_first_rows(false);
        let p = &mut self.pages[page];
        let Some(at) = p.rows.iter().position(|r| r.key == s.key.as_str()) else { return };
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
        p.loaded = error.is_none().then(Instant::now);
        let empty = p.sections.is_empty();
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
        } else if error.is_some() {
            self.toast("تعذّر تحديث بعض الصفوف");
        }
        if page == HOME && !empty {
            self.build_hero();
            let (dir, sections) = (self.dir.clone(), self.pages[HOME].sections.clone());
            self.rt.spawn_blocking(move || home::save_snapshot(&dir, &sections));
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
        ui.set_report(format!("ظهرت الصفوف الأولى بعد {:.2} ثانية من بدء التطبيق ({from}).", t.as_secs_f32()).into());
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
                    let facts: Vec<String> = [t.year.clone(), (!genres.is_empty()).then(|| genres.join("، ")), t.runtime.as_deref().and_then(arabic::runtime)]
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
                    let home = app.ui.upgrade().is_some_and(|ui| ui.get_tab() == 0);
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
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_toast(text.into());
        let weak = self.ui.clone();
        self.toast_timer.start(TimerMode::SingleShot, Duration::from_millis(2600), move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_toast("".into());
            }
        });
    }

    fn apply_settings(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let o = ui.global::<Options>();
        o.set_wave_motion(self.settings.wave_motion);
        o.set_icon_motion(self.settings.icon_motion);
        o.set_hero_rotation(self.settings.hero_rotation);
        o.set_mood_compass(self.settings.mood_compass);
        o.set_rating_badge(self.settings.rating_badge);
    }

    fn set_option(&mut self, which: i32, on: bool) {
        let s = &mut self.settings;
        match which {
            0 => s.wave_motion = on,
            1 => s.icon_motion = on,
            2 => s.hero_rotation = on,
            3 => s.mood_compass = on,
            _ => s.rating_badge = on,
        }
        self.apply_settings();
        self.schedule_hero();
        let (settings, dir) = (self.settings, self.dir.clone());
        self.rt.spawn_blocking(move || settings.save(&dir));
    }

    fn clear_pictures(&self) {
        let disk = self.pictures.disk.clone();
        self.rt.spawn_blocking(move || {
            disk.clear();
            on_screen(|app| app.toast("حُذفت الصور المؤقتة"));
        });
    }
}

/// Opens the app. `addons` replaces the installed list when it is not empty (used by the preview).
pub fn run(dir: PathBuf, addons: Vec<String>) -> Result<(), Box<dyn std::error::Error>> {
    let started = Instant::now();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(3).max_blocking_threads(6).enable_all().build()?;
    let net = Net::new()?;
    let pictures = Pictures::start(&rt, net.clone(), DiskCache::new(dir.join("pictures")));
    let ui = MainWindow::new()?;

    let addons = if addons.is_empty() { addon::DEFAULT_ADDONS.iter().map(|s| s.to_string()).collect() } else { addons };
    let mut app = App {
        ui: ui.as_weak(),
        rt: rt.handle().clone(),
        net,
        pictures,
        pages_disk: DiskCache::new(dir.join("pages")),
        settings: Settings::load(&dir),
        dir,
        addons,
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
    };

    ui.set_version(match option_env!("GITHUB_RUN_NUMBER") {
        Some(n) => format!("0.1.{n}").into(),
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

    // The last home page is on screen before the network is even asked.
    let saved = home::load_snapshot(&app.dir);
    if !saved.is_empty() {
        app.pages[HOME].rows.set_vec(saved.iter().map(row).collect::<Vec<_>>());
        app.pages[HOME].sections = saved;
        app.note_first_rows(true);
    }
    APP.with(|a| *a.borrow_mut() = Some(app));

    // Every call from the interface waits for the current step to end, so state is never borrowed twice.
    ui.on_need(|page, key, at| later(move |app| app.need_poster(page as usize, &key, at as usize)));
    ui.on_open(|_, _, _| later(|app| app.toast("صفحة العمل لم تُبنَ بعد")));
    ui.on_open_hero(|| later(|app| app.toast("صفحة العمل لم تُبنَ بعد")));
    ui.on_go(|i| later(move |app| app.show_hero(i as usize)));
    ui.on_pick_mood(|i| later(move |app| app.pick_mood(i as usize)));
    ui.on_retry(|p| later(move |app| app.load(p as usize, true)));
    ui.on_enter(|t| later(move |app| app.load(t as usize, false)));
    ui.on_set_option(|i, on| later(move |app| app.set_option(i, on)));
    ui.on_clear_pictures(|| later(|app| app.clear_pictures()));
    ui.on_leave(|| {
        let _ = slint::quit_event_loop();
    });

    later(|app| {
        app.build_hero();
        app.load(HOME, false);
    });
    let result = ui.run();
    APP.with(|a| a.borrow_mut().take());
    rt.shutdown_background();
    Ok(result?)
}

fn later(f: impl FnOnce(&mut App) + 'static) {
    Timer::single_shot(Duration::ZERO, move || with_app(f));
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_tag("Mawj").with_max_level(log::LevelFilter::Info));
    std::panic::set_hook(Box::new(|p| log::error!("توقّف: {p}")));
    let dir = app.internal_data_path().unwrap_or_else(|| PathBuf::from("/data/local/tmp/mawj"));
    if let Err(e) = slint::android::init(app) {
        log::error!("الواجهة لم تبدأ: {e}");
        return;
    }
    if let Err(e) = run(dir, Vec::new()) {
        log::error!("موج توقّف: {e}");
    }
}
