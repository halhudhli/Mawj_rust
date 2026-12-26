//! The page of someone in the cast: the life, the works and the people often worked with.

use crate::{card, later, on_screen, App, Card, PersonInfo, Prize, Row, Someone, PERSON_KEY};
use mawj_core::{details, fame};
use mawj_core::mate::{self, Question};
use mawj_core::model::Title;
use mawj_core::person::{self, Human, Places, Work};
use slint::{Image, Model, ModelRc, VecModel};
use std::rc::Rc;
use std::time::Duration;

/// Someone's works change slowly.
const KEEP: Duration = Duration::from_secs(14 * 24 * 3600);
/// For so many of the best known works the rating is looked up.
const RATED: usize = 30;
const WORKS: &str = "works";

#[derive(Default)]
pub struct Open {
    number: u64,
    name: String,
    photo: Option<String>,
    /// How many titles were open below: with as many again, this page is the one to be seen.
    depth: usize,
    human: Option<Human>,
    failed: bool,
    rated: bool,
    kind: i32,
    sort: i32,
    watched: i32,
    /// Only works rated so high, and of this year; 0 for all.
    pub floor: i32,
    pub year: i32,
}

#[derive(Default)]
pub struct Persons {
    trail: Vec<Open>,
    number: u64,
    /// Whose page is laid out now.
    shown: u64,
    lists: Vec<(String, Vec<Title>)>,
    pub rows: Rc<VecModel<Row>>,
    pub works: Rc<VecModel<Row>>,
    friends: Rc<VecModel<Someone>>,
    photos: Rc<VecModel<Card>>,
    /// The years of the curve, with the best work of each.
    years: Vec<(String, f32, String)>,
}

pub fn places() -> Places {
    std::env::var("MAWJ_OPEN").map(|b| Places::at(&b)).unwrap_or_default()
}

pub fn wire(ui: &crate::MainWindow, p: &Persons) {
    ui.set_person_rows(p.rows.clone().into());
    ui.set_person_works(p.works.clone().into());
    ui.set_person_friends(p.friends.clone().into());
    ui.set_person_photos(p.photos.clone().into());
    ui.on_open_face(|i| later(move |app| app.open_face(i as usize)));
    ui.on_person_back(|| later(|app| app.title_back()));
    ui.on_person_mate(|| later(|app| app.mate_about_person()));
    ui.on_person_need_friend(|i| later(move |app| app.need_friend(i as usize)));
    ui.on_person_open_friend(|i| later(move |app| app.open_friend(i as usize)));
    ui.on_person_need_photo(|i| later(move |app| app.need_photo(i as usize)));
    ui.on_person_look(|i| later(move |app| app.look_photo(i as usize)));
    ui.on_person_pick(|what, i| {
        later(move |app| {
            if let Some(o) = app.persons.trail.last_mut() {
                match what {
                    0 => o.kind = i,
                    1 => o.sort = i,
                    _ => o.watched = i,
                }
                app.person_works();
            }
        })
    });
    ui.on_person_point(|i| later(move |app| app.person_point(i as usize)));
}

/// 3 أعمال، 11 عملاً، 100 عمل.
pub fn counted(n: usize, [one, two, few, many, plain]: [&str; 5]) -> String {
    match n {
        1 => one.into(),
        2 => two.into(),
        _ => match n % 100 {
            3..=10 => format!("{n} {few}"),
            11..=99 => format!("{n} {many}"),
            _ => format!("{n} {plain}"),
        },
    }
}

pub const COUNT_WORKS: [&str; 5] = ["عمل واحد", "عملان", "أعمال", "عملاً", "عمل"];

/// The year, the part played and in how many episodes.
fn part(w: &Work) -> String {
    let Some(role) = &w.role else { return String::new() };
    let times = (w.episodes > 1).then(|| counted(w.episodes as usize, ["حلقة واحدة", "حلقتان", "حلقات", "حلقة", "حلقة"]));
    // The mark keeps the line in the page's direction when the part is written in English.
    format!("\u{200f}{}", [w.title.year.clone(), Some(role.clone()), times].into_iter().flatten().collect::<Vec<_>>().join(" \u{200f}· "))
}

fn rating(t: &Title) -> Option<f32> {
    t.rating.as_deref()?.parse().ok().filter(|r| *r > 0.0)
}

impl App {
    // ------------------------------------------------------------ ways in and out

    pub fn persons_number(&self) -> u64 {
        self.persons.shown
    }

    pub fn person_filter(&mut self, change: impl FnOnce(&mut Open)) {
        if let Some(o) = self.persons.trail.last_mut() {
            change(o);
            self.person_works();
        }
    }

    fn open_face(&mut self, at: usize) {
        let Some(d) = &self.title.details else { return };
        let Some(p) = d.cast.get(at) else { return };
        let (name, photo, work) = (p.name.clone(), p.photo.clone(), d.imdb.clone().unwrap_or(d.title.id.clone()));
        let id = p.film.map(|n| format!("tmdb:{n}"));
        self.open_person(name, photo, work, id);
    }

    fn open_friend(&mut self, at: usize) {
        let Some(f) = self.person_now().and_then(|h| h.friends.get(at)).cloned() else { return };
        self.open_person(f.name, f.photo, String::new(), Some(f.id));
    }

    pub fn open_person(&mut self, name: String, photo: Option<String>, work: String, id: Option<String>) {
        self.persons.number += 1;
        let number = self.persons.number;
        let films = crate::title::films(self.settings.translate);
        let tongue = films.as_ref().map_or("", |f| f.language.as_str());
        let key = format!("person:2:{tongue}:{}:{}", id.as_deref().unwrap_or(&name), if id.is_some() { "" } else { &work });
        self.persons.trail.push(Open { number, name: name.clone(), photo, depth: self.title.stack.len(), ..Default::default() });
        self.person_show();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_layer(1);
        }
        let (net, disk) = (self.net.clone(), self.pages_disk.clone());
        self.rt.spawn(async move {
            let kept = |age| disk.get_newer(&key, age).and_then(|b| serde_json::from_slice::<Human>(&b).ok());
            if let Some(h) = kept(KEEP) {
                return on_screen(move |app| app.person_came(number, Some(h), true));
            }
            let first = match &films {
                Some(f) => person::career(&net, f, &name, id.as_deref()).await.map_err(|e| log::info!("no career: {e}")).ok().filter(|h| !h.works.is_empty() || h.about.is_some()),
                None => None,
            };
            if let Some(h) = first.clone() {
                on_screen(move |app| app.person_came(number, Some(h), false));
            }
            // Who it is comes with the career; only without one is the name looked for.
            let open = match &first {
                Some(h) if h.id.starts_with("tmdb:") => Err("not in the open sources".to_string()),
                Some(h) => person::fetch(&net, &places(), &name, &work, Some(&h.id)).await,
                None => person::fetch(&net, &places(), &name, &work, id.as_deref().filter(|i| i.starts_with('Q'))).await,
            };
            let whole = match (first, open, &films) {
                (Some(h), open, Some(f)) => {
                    let sure = open.is_ok();
                    let mut h = match open {
                        Ok(o) => person::join(h, o),
                        Err(_) => h,
                    };
                    let (friends, ()) = {
                        let asked = h.clone();
                        tokio::join!(person::company(&net, f, &asked), person::settle(&net, f, &mut h))
                    };
                    if friends.len() >= h.friends.len().min(6) {
                        h.friends = friends;
                    }
                    if sure || h.id.starts_with("tmdb:") {
                        disk.put(&key, &serde_json::to_vec(&h).unwrap_or_default());
                    }
                    return on_screen(move |app| app.person_whole(number, h));
                }
                (_, Ok(h), _) => {
                    // A page without works is most likely one whose answer was cut short.
                    if !h.works.is_empty() {
                        disk.put(&key, &serde_json::to_vec(&h).unwrap_or_default());
                    }
                    Some(h)
                }
                (_, Err(e), _) => {
                    log::warn!("person: {e}");
                    kept(Duration::MAX)
                }
            };
            on_screen(move |app| app.person_came(number, whole, true));
        });
    }

    /// Gives back whether there was a person's page to leave.
    pub fn person_back(&mut self) -> bool {
        if !self.person_is_over() {
            return false;
        }
        self.persons.trail.pop();
        self.person_sync();
        // Opened from «حسابي», where no work was open before.
        if !self.on_title() {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_layer(0);
            }
        }
        true
    }

    pub fn person_is_over(&self) -> bool {
        self.persons.trail.last().is_some_and(|o| o.depth == self.title.stack.len())
    }

    /// Titles were opened or left: the page of someone shows again when its turn comes.
    pub fn person_sync(&mut self) {
        let depth = self.title.stack.len();
        self.persons.trail.retain(|o| o.depth <= depth);
        let over = self.person_is_over();
        if over && self.persons.trail.last().is_some_and(|o| o.number == self.persons.shown) {
            // Back from a work: the page stands where it was left, with what was watched since.
            self.person_info();
            if let Some(ui) = self.ui.upgrade() {
                ui.set_person_over(true);
            }
        } else if over {
            self.person_show();
        } else if let Some(ui) = self.ui.upgrade() {
            ui.set_person_over(false);
        }
    }

    pub fn person_now(&self) -> Option<&Human> {
        self.persons.trail.last()?.human.as_ref()
    }

    pub fn person_name(&self) -> Option<String> {
        self.persons.trail.last().map(|o| o.name.clone())
    }

    /// The name as the page writes it.
    pub fn person_label(&self, name: &str) -> String {
        self.person_now().and_then(|h| h.arabic.clone()).filter(|_| self.settings.translate).unwrap_or_else(|| self.said_name(name))
    }

    pub fn person_title(&self, key: &str, at: usize) -> Option<&Title> {
        self.persons.lists.iter().find(|l| l.0 == key)?.1.get(at)
    }

    // ------------------------------------------------------------ the page

    /// `whole` is false for the first half, which is shown while the second is on its way.
    fn person_came(&mut self, number: u64, got: Option<Human>, whole: bool) {
        let Some(at) = self.persons.trail.iter().position(|o| o.number == number) else { return };
        let o = &mut self.persons.trail[at];
        o.failed = got.is_none();
        let career = got.as_ref().is_some_and(|h| h.film.is_some());
        // These ratings are there from the start.
        o.rated = career;
        o.human = got;
        let (name, top) = (o.name.clone(), at + 1 == self.persons.trail.len());
        if top && self.person_is_over() {
            self.person_show();
        }
        if whole {
            self.person_rate(number);
            self.person_story(number);
            if !career {
                self.person_search(number, name);
            }
        }
    }

    /// The second half: prizes, friends, and by which ids the works are known. The rows above stay.
    fn person_whole(&mut self, number: u64, h: Human) {
        let Some(o) = self.persons.trail.iter_mut().find(|o| o.number == number) else { return };
        let more = o.human.as_ref().is_none_or(|b| b.works.len() != h.works.len());
        o.human = Some(h.clone());
        if self.persons.shown == number {
            for t in self.persons.lists.iter_mut().flat_map(|l| &mut l.1) {
                if let (Some(n), kind) = (mawj_core::films::own_number(&t.id), t.kind.clone()) {
                    if let Some(w) = h.works.iter().find(|w| w.film == Some(n) && w.title.kind == kind) {
                        t.id = w.title.id.clone();
                    }
                }
            }
            self.person_info();
            self.person_around(&h);
            self.fame_year_chips(&h);
            self.fame_state();
            if more || self.persons.trail.last().is_some_and(|o| o.watched != 0) {
                self.person_works();
            }
        }
        self.person_rate(number);
        self.person_story(number);
    }

    /// The people, the photos and the prizes.
    fn person_around(&mut self, h: &Human) {
        let Some(ui) = self.ui.upgrade() else { return };
        self.persons.friends.set_vec(h.friends.iter().map(|f| Someone { name: self.said_name(&f.name).into(), role: counted(f.works, COUNT_WORKS).into(), initial: first(&f.name).into(), picture: Image::default(), state: 0, maker: false }).collect::<Vec<_>>());
        for _ in self.persons.photos.row_count()..h.photos.len() {
            self.persons.photos.push(Card::default());
        }
        ui.set_person_prizes(ModelRc::new(VecModel::from(h.prizes.iter().map(|p| Prize { year: p.year.clone().unwrap_or_default().into(), name: p.name.as_str().into(), work: p.work.clone().unwrap_or_default().into() }).collect::<Vec<_>>())));
    }

    fn person_work_name(&self, w: &Work) -> String {
        let said = self.said_name(&w.title.name);
        match &w.arabic {
            Some(a) if self.settings.translate && said == w.title.name => a.clone(),
            _ => said,
        }
    }

    fn person_shown(&self, w: &Work) -> Title {
        Title { name: self.person_work_name(w), ..w.title.clone() }
    }

    pub fn was_watched(&self, id: &str) -> bool {
        self.me.progress.iter().any(|p| p.content_id == id)
    }

    fn person_show(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        self.persons.lists.clear();
        self.persons.rows.set_vec(Vec::new());
        self.persons.works.set_vec(Vec::new());
        self.persons.friends.set_vec(Vec::new());
        self.persons.photos.set_vec(Vec::new());
        ui.set_person_prizes(ModelRc::default());
        ui.set_person_curve(ModelRc::default());
        ui.set_person_portrait_ready(false);
        ui.set_person_scene_ready(false);
        self.fame_clear();
        let Some(o) = self.persons.trail.last() else { return };
        ui.set_person_loading(o.human.is_none() && !o.failed);
        let (photo, number) = (o.photo.clone(), o.number);
        self.persons.shown = number;
        self.person_info();
        ui.set_person_visit(ui.get_person_visit() + 1);
        ui.set_person_over(true);
        let Some(h) = self.person_now().cloned() else { return self.person_portrait(number, photo) };
        self.person_portrait(number, h.photos.first().cloned().or(photo));
        if let Some(scene) = h.works.first().and_then(|w| w.title.background.clone()) {
            let width = ui.window_width().clamp(640, 1920);
            self.ask_picture(vec![scene], width, width * 9 / 16, 0.0, move |app, p| {
                if let (Some(p), Some(ui), true) = (p, app.ui.upgrade(), app.persons.trail.last().is_some_and(|o| o.number == number)) {
                    ui.set_person_scene(p);
                    ui.set_person_scene_ready(true);
                }
            });
        }
        let known: Vec<Title> = h.works.iter().take(14).map(|w| self.person_shown(w)).collect();
        self.person_row(0, "known", "أشهر الأعمال", known);
        self.person_around(&h);
        self.person_picks();
        self.person_works();
        self.fame_year_chips(&h);
        self.fame_state();
        self.fame_years();
    }

    fn person_info(&self) {
        let (Some(ui), Some(o)) = (self.ui.upgrade(), self.persons.trail.last()) else { return };
        let name = self.said_name(&o.name);
        let Some(h) = &o.human else {
            let note = if o.failed { "لا تتوفر صفحة لهذا الاسم الآن. تُرجى المحاولة لاحقاً." } else { "" };
            return ui.set_person_info(PersonInfo { initial: first(&name).into(), name: name.into(), note: note.into(), ..Default::default() });
        };
        let arabic_name = h.arabic.clone().filter(|_| self.settings.translate).unwrap_or(name);
        let today = details::today();
        let life = match (&h.born, &h.died) {
            (Some(b), Some(d)) => format!("{}–{}", &b[..4], &d[..4]),
            (Some(b), None) => person::age(b, &today).map(|a| counted(a as usize, ["عام واحد", "عامان", "أعوام", "عاماً", "عام"])).unwrap_or_default(),
            _ => String::new(),
        };
        let line = [h.jobs.join("، "), life, h.land.clone().unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ");
        let of = |k: &str| h.works.iter().filter(|w| w.title.kind == k).count();
        let mut facts = Vec::new();
        if of("movie") > 0 {
            facts.push(counted(of("movie"), ["فيلم واحد", "فيلمان", "أفلام", "فيلماً", "فيلم"]));
        }
        if of("series") > 0 {
            facts.push(counted(of("series"), ["مسلسل واحد", "مسلسلان", "مسلسلات", "مسلسلاً", "مسلسل"]));
        }
        let rates: Vec<f32> = h.works.iter().filter_map(|w| rating(&w.title)).collect();
        if rates.len() > 2 {
            facts.push(format!("متوسط التقييم {:.1} ★", rates.iter().sum::<f32>() / rates.len() as f32));
        }
        let seen = h.works.iter().filter(|w| self.was_watched(&w.title.id)).count();
        let all = h.works.len();
        let count = if all == 0 { String::new() } else if seen == 0 { format!("لم يُشاهَد شيء بعد من {}", counted(all, COUNT_WORKS)) } else { format!("شوهد {seen} من {}", counted(all, COUNT_WORKS)) };
        let prizes = [(h.prizes.len(), ["جائزة واحدة", "جائزتان", "جوائز", "جائزة", "جائزة"]), (h.named, ["ترشيح واحد", "ترشيحان", "ترشيحات", "ترشيحاً", "ترشيح"])];
        ui.set_person_info(PersonInfo {
            initial: first(&arabic_name).into(),
            other: if h.name == arabic_name { "".into() } else { h.name.as_str().into() },
            name: arabic_name.into(),
            line: line.into(),
            facts: facts.join("  ·  ").into(),
            about: h.about.clone().unwrap_or_default().into(),
            count: count.into(),
            note: if all == 0 { "لا تتوفر أعمال لهذا الاسم الآن.".into() } else { "".into() },
            seen: if all == 0 { 0.0 } else { seen as f32 / all as f32 },
            prizes: prizes.into_iter().filter(|p| p.0 > 0).map(|(n, w)| counted(n, w)).collect::<Vec<_>>().join("  ·  ").into(),
        });
    }

    fn person_row(&mut self, at: usize, key: &str, title: &str, items: Vec<Title>) {
        let key = format!("{PERSON_KEY}{key}");
        if items.is_empty() {
            return;
        }
        let cards: Vec<Card> = items.iter().map(card).collect();
        self.persons.lists.retain(|l| l.0 != key);
        let row = Row { key: key.as_str().into(), title: title.into(), loading: false, ranked: false, cards: ModelRc::new(VecModel::from(cards)) };
        self.persons.lists.push((key, items));
        self.persons.rows.insert(at.min(self.persons.rows.row_count()), row);
    }

    /// Where to begin, what few know, and how the years went: told by the ratings, once they are here.
    fn person_picks(&mut self) {
        let Some((h, true)) = self.persons.trail.last().and_then(|o| Some((o.human.clone()?, o.rated))) else { return };
        while self.persons.rows.row_count() > 1 {
            let last = self.persons.rows.row_count() - 1;
            self.persons.rows.remove(last);
        }
        // A visit to one episode, or a word in a documentary, is not where anyone begins.
        let real = |w: &&Work| w.episodes == 0 || w.episodes > 2;
        let told = |w: &&Work| !w.title.genres.iter().any(|g| matches!(g.as_str(), "Documentary" | "Music"));
        let rated: Vec<(&Work, f32)> = h.works.iter().filter(real).filter(told).filter_map(|w| Some((w, rating(&w.title)?))).collect();
        let by_rate = |l: &[&(&Work, f32)]| l.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|w| (**w).0.clone());
        let left: Vec<&(&Work, f32)> = rated.iter().filter(|w| !self.was_watched(&w.0.title.id)).collect();
        // The better known half is the one to begin with; the rest hides the surprises.
        let half = rated.len().div_ceil(2);
        let well = |w: &Work| rated.iter().take(half).any(|r| r.0.title.id == w.title.id);
        let mut start: Vec<(Work, &str)> = Vec::new();
        if let Some(w) = by_rate(&left.iter().copied().filter(|w| well(w.0)).collect::<Vec<_>>()) {
            start.push((w, "الأعلى تقييماً"));
        }
        if let Some(w) = left.iter().find(|w| start.iter().all(|s| s.0.title.id != w.0.title.id)) {
            start.push((w.0.clone(), "الأشهر"));
        }
        if let Some(w) = by_rate(&left.iter().copied().filter(|w| !well(w.0) && start.iter().all(|s| s.0.title.id != w.0.title.id)).collect::<Vec<_>>()) {
            start.push((w, "جوهرة مخفية"));
        }
        if start.len() > 1 {
            let items: Vec<Title> = start.iter().map(|s| self.person_shown(&s.0)).collect();
            self.person_row(1, "start", "من أين يُبدأ؟", items);
            if let Some(row) = self.persons.rows.row_data(1) {
                for (i, s) in start.iter().enumerate() {
                    if let Some(mut c) = row.cards.row_data(i) {
                        c.meta = s.1.into();
                        row.cards.set_row_data(i, c);
                    }
                }
            }
        }
        let mut gems: Vec<&(&Work, f32)> = rated.iter().skip(rated.len() / 4).take(half).filter(|w| w.1 >= 7.2).collect();
        gems.sort_by(|a, b| b.1.total_cmp(&a.1));
        if gems.len() > 2 {
            let items: Vec<Title> = gems.iter().take(12).map(|w| self.person_shown(w.0)).collect();
            self.person_row(2, "gems", "جواهر مخفية", items);
        }
        // Heard and not seen.
        let voices: Vec<Work> = h.works.iter().filter(|w| fame::voiced(w)).take(14).cloned().collect();
        if voices.len() > 1 {
            let items: Vec<Title> = voices.iter().map(|w| self.person_shown(w)).collect();
            let at = self.persons.rows.row_count();
            self.person_row(at, "voices", "الأدوار الصوتية", items);
            if let Some(row) = self.persons.rows.row_data(at) {
                for (i, w) in voices.iter().enumerate() {
                    if let Some(mut c) = row.cards.row_data(i) {
                        c.meta = w.role.clone().unwrap_or_default().replace("(صوت)", "").trim().into();
                        row.cards.set_row_data(i, c);
                    }
                }
            }
        }
        self.person_curve(&rated);
    }

    fn person_curve(&mut self, rated: &[(&Work, f32)]) {
        let mut years: std::collections::BTreeMap<String, Vec<(f32, String)>> = Default::default();
        for (w, r) in rated {
            if let Some(y) = w.title.year.as_deref().and_then(|y| y.get(..4)).filter(|y| y.bytes().all(|b| b.is_ascii_digit())) {
                years.entry(y.into()).or_default().push((*r, self.person_work_name(w)));
            }
        }
        self.persons.years = years
            .into_iter()
            .map(|(y, l)| {
                let mean = l.iter().map(|x| x.0).sum::<f32>() / l.len() as f32;
                let best = l.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).map(|b| b.1).unwrap_or_default();
                (y, mean, best)
            })
            .collect();
        let Some(ui) = self.ui.upgrade() else { return };
        let all = &self.persons.years;
        let (low, high) = all.iter().fold((10.0f32, 0.0f32), |(l, h), y| (l.min(y.1), h.max(y.1)));
        // Years that are all alike stand in the middle.
        let height = |r: f32| if high - low < 0.05 { 0.5 } else { (r - low) / (high - low) };
        ui.set_person_curve(ModelRc::new(VecModel::from(all.iter().map(|y| height(y.1)).collect::<Vec<f32>>())));
        ui.set_person_curve_from(all.first().map(|y| y.0.clone()).unwrap_or_default().into());
        ui.set_person_curve_to(all.last().map(|y| y.0.clone()).unwrap_or_default().into());
        if let Some(best) = all.iter().enumerate().max_by(|a, b| a.1 .1.total_cmp(&b.1 .1)).map(|b| b.0) {
            self.person_point(best);
        }
    }

    fn person_point(&mut self, at: usize) {
        if let (Some(ui), Some((y, r, name))) = (self.ui.upgrade(), self.persons.years.get(at)) {
            ui.set_person_best(at as i32);
            let born: Option<i32> = self.person_now().and_then(|h| h.born.as_deref()?.get(..4)?.parse().ok());
            let old = born.and_then(|b| Some(y.parse::<i32>().ok()? - b)).filter(|a| *a > 0).map(|a| format!("  ·  بعمر {a}")).unwrap_or_default();
            ui.set_person_curve_label(format!("\u{200f}{y}  ·  ★ {r:.1}  ·  {name}{old}").into());
        }
    }

    fn person_works(&mut self) {
        let (Some(ui), Some(o)) = (self.ui.upgrade(), self.persons.trail.last()) else { return };
        ui.set_person_kind(o.kind);
        ui.set_person_sort(o.sort);
        ui.set_person_watched(o.watched);
        self.fame_filters(o.floor, o.year);
        let Some(h) = &o.human else { return };
        let mut list: Vec<&Work> = h
            .works
            .iter()
            .filter(|w| match o.kind {
                1 => w.title.kind == "movie",
                2 => w.title.kind == "series",
                _ => true,
            })
            .filter(|w| o.floor == 0 || rating(&w.title).is_some_and(|r| r >= o.floor as f32))
            .filter(|w| o.year == 0 || w.title.year.as_deref().and_then(|y| y.get(..4)) == Some(o.year.to_string().as_str()))
            .filter(|w| o.watched == 0 || self.was_watched(&w.title.id) == (o.watched == 1))
            .collect();
        match o.sort {
            1 => list.sort_by(|a, b| rating(&b.title).unwrap_or(0.0).total_cmp(&rating(&a.title).unwrap_or(0.0))),
            2 => list.sort_by(|a, b| b.title.year.cmp(&a.title.year)),
            3 => {
                list.retain(|w| w.title.year.is_some());
                list.sort_by(|a, b| a.title.year.cmp(&b.title.year));
            }
            _ => {}
        }
        let parts: Vec<String> = list.iter().map(|w| part(w)).collect();
        let items: Vec<Title> = list.into_iter().map(|w| self.person_shown(w)).collect();
        let key = format!("{PERSON_KEY}{WORKS}");
        let mut cards: Vec<Card> = items.iter().map(card).collect();
        for (c, p) in cards.iter_mut().zip(parts).filter(|(_, p)| !p.is_empty()) {
            c.meta = p.into();
        }
        self.persons.lists.retain(|l| l.0 != key);
        let row = Row { key: key.as_str().into(), title: "".into(), loading: false, ranked: false, cards: ModelRc::new(VecModel::from(cards)) };
        // Changed in its place: a grid that goes and comes again would throw the page upwards.
        match (h.works.is_empty(), self.persons.works.row_count()) {
            (true, _) => self.persons.works.set_vec(Vec::new()),
            (_, 0) => self.persons.works.push(row),
            _ => self.persons.works.set_row_data(0, row),
        }
        self.persons.lists.push((key, items));
    }

    pub fn person_model(&self, key: &str) -> &Rc<VecModel<Row>> {
        if key.ends_with(WORKS) { &self.persons.works } else { &self.persons.rows }
    }

    // ------------------------------------------------------------ what comes after the page

    /// The ratings are the add-ons' own, asked for the best known works, a few at a time.
    fn person_rate(&mut self, number: u64) {
        let Some(h) = self.persons.trail.iter().find(|o| o.number == number).and_then(|o| o.human.as_ref()) else { return };
        let works: Vec<(String, String)> = h.works.iter().filter(|w| w.title.id.starts_with("tt")).take(RATED).map(|w| (w.title.kind.clone(), w.title.id.clone())).collect();
        let (net, disk, addons) = (self.net.clone(), self.pages_disk.clone(), self.manifests.clone());
        self.rt.spawn(async move {
            for some in works.chunks(6) {
                let tasks: Vec<_> = some
                    .iter()
                    .cloned()
                    .map(|(kind, id)| {
                        let (net, disk, addons) = (net.clone(), disk.clone(), addons.clone());
                        tokio::spawn(async move { details::fetch(&net, &disk, &addons, &kind, &id, KEEP).await.ok().map(|d| Title { id, kind, ..d.title }) })
                    })
                    .collect();
                for t in tasks {
                    if let Ok(Some(t)) = t.await {
                        on_screen(move |app| app.person_rated(number, t));
                    }
                }
            }
            on_screen(move |app| {
                let Some(o) = app.persons.trail.iter_mut().find(|o| o.number == number) else { return };
                // The rows that are read already stay as they are.
                if std::mem::replace(&mut o.rated, true) {
                    return app.person_info();
                }
                if app.persons.trail.last().is_some_and(|o| o.number == number) && app.person_is_over() {
                    app.person_picks();
                    app.person_info();
                }
            });
        });
    }

    fn person_rated(&mut self, number: u64, t: Title) {
        let Some(h) = self.persons.trail.iter_mut().find(|o| o.number == number).and_then(|o| o.human.as_mut()) else { return };
        let Some(w) = h.works.iter_mut().find(|w| w.title.id == t.id) else { return };
        w.title.rating = t.rating.clone().or(w.title.rating.take());
        w.title.year = w.title.year.take().or(t.year);
        if !t.genres.is_empty() {
            w.title.genres = t.genres;
        }
        w.title.poster = w.title.poster.take().filter(|_| w.film.is_some()).or(t.poster);
        let poster = w.title.poster.clone();
        if self.persons.trail.last().is_none_or(|o| o.number != number) {
            return;
        }
        // The cards that are there already get their star without moving.
        let places: Vec<(String, usize)> = self.persons.lists.iter().filter_map(|(k, l)| Some((k.clone(), l.iter().position(|x| x.id == t.id)?))).collect();
        for (key, at) in places {
            let mut missing = false;
            self.edit_card(0, &key, at, |c| {
                c.rating = t.rating.clone().unwrap_or_default().into();
                missing = c.state == 2;
                c.state = if missing { 0 } else { c.state };
            });
            // The add-on may have the poster that was not where posters usually are.
            if let Some(x) = self.persons.lists.iter_mut().find(|l| l.0 == key).and_then(|l| l.1.get_mut(at)) {
                x.poster = poster.clone();
            }
            if missing {
                self.need_poster(0, &key, at);
            }
        }
    }

    /// A story in English is put into Arabic, where there is a key for it.
    fn person_story(&mut self, number: u64) {
        let Some(h) = self.persons.trail.iter().find(|o| o.number == number).and_then(|o| o.human.as_ref()) else { return };
        let Some(about) = h.about.clone().filter(|a| !a.chars().take(80).any(|c| ('\u{0600}'..='\u{06ff}').contains(&c))) else { return };
        let Some(secret) = self.said.secret().filter(|_| self.settings.translate) else { return };
        let net = self.net.clone();
        self.rt.spawn(async move {
            let ask = format!("ترجم هذه النبذة إلى العربية الفصحى ترجمة أمينة، وأعد الترجمة وحدها:\n{about}");
            let q = Question { manner: "أنت مترجم.", before: &[], ask: &ask, picture: None, search: false, json: false };
            let Ok(told) = mate::ask(&net, &crate::said::server(), &secret, &q).await else { return };
            on_screen(move |app| {
                if let Some(h) = app.persons.trail.iter_mut().find(|o| o.number == number).and_then(|o| o.human.as_mut()) {
                    h.about = Some(told.trim().to_string());
                }
                if app.person_is_over() && app.persons.trail.last().is_some_and(|o| o.number == number) {
                    app.person_info();
                }
            });
        });
    }

    /// Works the open sources do not have yet: the add-ons' own search, taken only when the name is
    /// among the people of the work.
    fn person_search(&mut self, number: u64, name: String) {
        let have: Vec<String> = self.persons.trail.iter().find(|o| o.number == number).and_then(|o| o.human.as_ref()).map(|h| h.works.iter().map(|w| w.title.id.clone()).collect()).unwrap_or_default();
        let (net, disk, addons) = (self.net.clone(), self.pages_disk.clone(), self.manifests.clone());
        self.rt.spawn(async move {
            let mut more: Vec<Work> = Vec::new();
            for t in mate::hits(&net, &addons, &name).await.into_iter().filter(|t| !have.contains(&t.id)).take(12) {
                if let Ok(d) = details::fetch(&net, &disk, &addons, &t.kind, &t.id, KEEP).await {
                    if person::takes_part(&d, &name) {
                        more.push(Work { title: Title { id: t.id, kind: t.kind, poster: t.poster.or(d.title.poster.clone()), ..d.title }, ..Default::default() });
                    }
                }
            }
            if !more.is_empty() {
                on_screen(move |app| app.person_more(number, more));
            }
        });
    }

    fn person_more(&mut self, number: u64, more: Vec<Work>) {
        let Some(o) = self.persons.trail.iter_mut().find(|o| o.number == number) else { return };
        let (name, before) = (o.name.clone(), o.human.is_some());
        let h = o.human.get_or_insert_with(|| Human { name, ..Default::default() });
        for w in more {
            if !h.works.iter().any(|x| x.title.id == w.title.id) {
                h.works.push(w);
            }
        }
        o.failed = false;
        if self.persons.trail.last().is_none_or(|o| o.number != number) || !self.person_is_over() {
            return;
        }
        // Only what stands at the end of the page changes under the reader.
        if before {
            self.person_info();
            self.person_works();
        } else {
            self.person_show();
        }
    }

    // ------------------------------------------------------------ pictures

    fn person_portrait(&mut self, number: u64, photo: Option<String>) {
        let Some(photo) = photo else { return };
        let (w, h) = (self.pixels(226.0), self.pixels(332.0));
        self.ask_picture(vec![photo], w, h, 0.0, move |app, p| {
            if let (Some(p), Some(ui), true) = (p, app.ui.upgrade(), app.persons.trail.last().is_some_and(|o| o.number == number)) {
                ui.set_person_portrait(p);
                ui.set_person_portrait_ready(true);
            }
        });
    }

    fn need_friend(&mut self, at: usize) {
        let Some(f) = self.person_now().and_then(|h| h.friends.get(at)).cloned() else { return };
        let Some(photo) = f.photo else { return };
        if self.persons.friends.row_data(at).is_none_or(|c| c.state != 0) {
            return;
        }
        let size = self.pixels(85.0);
        self.ask_picture(vec![photo], size, size, size as f32 / 2.0, move |app, p| {
            let same = app.person_now().and_then(|h| h.friends.get(at)).is_some_and(|x| x.id == f.id);
            if let (Some(p), Some(mut c), true) = (p, app.persons.friends.row_data(at), same) {
                (c.picture, c.state) = (p, 1);
                app.persons.friends.set_row_data(at, c);
            }
        });
    }

    fn need_photo(&mut self, at: usize) {
        let Some(photo) = self.person_now().and_then(|h| h.photos.get(at)).cloned() else { return };
        if self.persons.photos.row_data(at).is_none_or(|c| c.state != 0) {
            return;
        }
        let (w, h) = (self.pixels(128.0), self.pixels(180.0));
        self.ask_picture(vec![photo.clone()], w, h, 0.0, move |app, p| {
            let same = app.person_now().and_then(|h| h.photos.get(at)) == Some(&photo);
            if let (Some(p), Some(mut c), true) = (p, app.persons.photos.row_data(at), same) {
                (c.poster, c.state) = (p, 1);
                app.persons.photos.set_row_data(at, c);
            }
        });
    }

    fn look_photo(&mut self, at: usize) {
        let (Some(ui), Some(photo)) = (self.ui.upgrade(), self.person_now().and_then(|h| h.photos.get(at)).cloned()) else { return };
        ui.set_person_large_ready(false);
        let number = self.persons.number;
        let size = ui.window_width().clamp(640, 1600);
        let done = Box::new(move |p: Option<mawj_core::picture::Pixels>| {
            on_screen(move |app| {
                let same = app.persons.number == number && app.ui.upgrade().is_some_and(|ui| ui.get_person_viewing() == at as i32);
                if let (Some(p), Some(ui), true) = (p, app.ui.upgrade(), same) {
                    ui.set_person_large(crate::to_image(p));
                    ui.set_person_large_ready(true);
                }
            })
        });
        self.pictures.ask(crate::pictures::Job { urls: vec![photo], width: size, height: size, radius: 0.0, whole: true, done });
    }
}

fn first(name: &str) -> String {
    name.chars().next().map(String::from).unwrap_or_default()
}

trait Wide {
    fn window_width(&self) -> u32;
}

impl Wide for crate::MainWindow {
    fn window_width(&self) -> u32 {
        slint::ComponentHandle::window(self).size().width
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn counts_in_arabic() {
        let say = |n| super::counted(n, super::COUNT_WORKS);
        assert_eq!([1, 2, 7, 61, 100, 103].map(say), ["عمل واحد", "عملان", "7 أعمال", "61 عملاً", "100 عمل", "103 أعمال"]);
    }
}
