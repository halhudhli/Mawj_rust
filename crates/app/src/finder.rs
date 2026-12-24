//! What the companion's sheet does besides talking: a choice for tonight, a work found by its
//! description or by a picture, and two works side by side. And how the sheet comes up on its glass.

use crate::glass::{self, Place};
use crate::mate::{says, type_line};
use crate::pictures::Job;
use crate::{later, on_screen, poster_urls, App, MateLine, MateWork, HOME};
use mawj_core::arabic;
use mawj_core::details::{self, Details};
use mawj_core::mate::{self, Question, MOODS};
use mawj_core::model::Title;
use mawj_player::peek::{self, Peek};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

const MOVIES: usize = 1;
const SERIES: usize = 2;
pub const TALK: i32 = 0;
const TONIGHT: i32 = 1;
const WORDS: i32 = 2;
const PICTURE: i32 = 3;
const PAIR: i32 = 4;

/// More than these are not sent with one question.
const MOST: usize = 90;
/// A sheet that waits longer than this for its glass comes up without it.
const PATIENCE: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct Finder {
    pub kind: i32,
    works: Vec<Title>,
    shown: Rc<VecModel<MateWork>>,
    mood: usize,
    want: usize,
    /// How often tonight was asked for, so that the same five do not come again.
    turn: usize,
    first: Details,
    rise: Timer,
}

thread_local! {
    static WANTED: Cell<bool> = const { Cell::new(false) };
}

/// Told after each drawing, before it is seen.
pub fn drawn(size: slint::PhysicalSize) {
    if WANTED.take() {
        let page = peek::take(size.width, size.height, 6);
        later(move |app| app.sheet_rise(page));
    }
}

pub fn wire(ui: &crate::MainWindow) {
    ui.set_mate_moods(ModelRc::new(VecModel::from(MOODS.iter().map(|m| m.0.into()).collect::<Vec<_>>())));
    ui.on_mate_tonight(|| later(|app| app.tonight_open()));
    ui.on_mate_compare(|| later(|app| app.pair_open()));
    ui.on_mate_change(|| later(|app| app.pair_open()));
    ui.on_mate_suggest(|| later(|app| app.tonight_ask(None)));
    ui.on_mate_pick(|i| later(move |app| app.finder_pick(i as usize)));
    ui.on_mate_from_search(|way| later(move |app| app.from_search(way)));
    ui.on_mate_reshape(|| later(|app| app.sheet_reshape()));
    ui.on_mate_pick_mood(|i| {
        later(move |app| {
            app.finder.mood = i as usize;
            app.finder_marks();
        })
    });
    ui.on_mate_pick_want(|i| {
        later(move |app| {
            app.finder.want = i as usize;
            app.finder_marks();
        })
    });
}

impl App {
    // ------------------------------------------------------------ the sheet and its glass

    /// The page is looked at once, as it is now, and the sheet comes up over it.
    pub fn sheet_open(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        self.mate_watch_keyboard();
        if ui.get_mate_over() {
            return;
        }
        WANTED.set(true);
        ui.window().request_redraw();
        self.finder.rise.start(TimerMode::SingleShot, PATIENCE, || {
            WANTED.set(false);
            later(|app| app.sheet_rise(None));
        });
    }

    fn sheet_place(&self) -> Option<Place> {
        let ui = self.ui.upgrade()?;
        let size = ui.window().size().to_logical(ui.window().scale_factor());
        let (width, height) = (ui.get_mate_width(), ui.get_mate_height());
        Some(Place { x: ui.get_mate_x(), y: size.height - height, width, height, window: (size.width, size.height) })
    }

    fn sheet_rise(&mut self, page: Option<Peek>) {
        let (Some(ui), Some(at)) = (self.ui.upgrade(), self.sheet_place()) else { return };
        // Whichever comes second, the glass or the end of patience, finds it done.
        if ui.get_mate_over() {
            return;
        }
        self.finder.rise.stop();
        let made = page.and_then(|p| glass::make(&p, at));
        ui.set_mate_glass_ready(made.is_some());
        ui.set_mate_glass(made.unwrap_or_default());
        self.sheet_draw(at);
        ui.set_mate_over(true);
    }

    fn sheet_draw(&self, at: Place) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (line, whole) = glass::drawing(at.width, at.height);
        ui.set_mate_edge(line.into());
        ui.set_mate_shape(whole.into());
    }

    /// The tablet was turned: the picture of the page behind no longer fits.
    fn sheet_reshape(&mut self) {
        let (Some(ui), Some(at)) = (self.ui.upgrade(), self.sheet_place()) else { return };
        if ui.get_mate_over() {
            ui.set_mate_glass_ready(false);
            ui.set_mate_glass(Default::default());
            self.sheet_draw(at);
        }
    }

    // ------------------------------------------------------------ what is common to the four

    fn finder_open(&mut self, kind: i32, heading: &str, subject: &str, hint: &str) {
        let Some(ui) = self.ui.upgrade() else { return };
        self.mate_drop();
        self.finder.kind = kind;
        self.finder_clear("");
        ui.set_mate_kind(kind);
        ui.set_mate_heading(heading.into());
        ui.set_mate_subject(subject.into());
        ui.set_mate_hint(hint.into());
        ui.set_mate_turns(ModelRc::default());
        ui.set_mate_picks(self.finder.shown.clone().into());
        self.finder_marks();
        self.sheet_open();
    }

    fn finder_marks(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_mood(self.finder.mood as i32);
            ui.set_mate_want(self.finder.want as i32);
        }
    }

    fn finder_clear(&mut self, note: &str) {
        self.finder.works.clear();
        self.finder.shown.set_vec(Vec::new());
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_lines(ModelRc::default());
            ui.set_mate_pair(ModelRc::default());
            ui.set_mate_verdict("".into());
            ui.set_mate_note(note.into());
        }
    }

    fn finder_note(&self, note: &str) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_note(note.into());
        }
    }

    fn finder_add(&mut self, t: Title, why: &str) {
        if self.finder.works.iter().any(|w| w.key() == t.key()) {
            return;
        }
        let i = self.finder.works.len();
        self.finder.shown.push(self.mate_card(&t, why));
        self.poster_into(&t, self.finder.shown.clone().into(), i);
        self.finder.works.push(t);
    }

    pub fn mate_card(&self, t: &Title, why: &str) -> MateWork {
        MateWork { name: self.said_name(&t.name).into(), meta: type_line(t).into(), why: why.into(), poster: Default::default(), state: 0 }
    }

    /// The poster takes its place in the list when it comes, unless the list holds others by then.
    pub fn poster_into(&mut self, t: &Title, list: ModelRc<MateWork>, i: usize) {
        thread_local! {
            static WAITING: std::cell::RefCell<std::collections::HashMap<u64, (ModelRc<MateWork>, usize, String)>> = Default::default();
            static NEXT: Cell<u64> = const { Cell::new(0) };
        }
        let ticket = NEXT.replace(NEXT.get() + 1);
        let name = self.said_name(&t.name);
        WAITING.with(|w| w.borrow_mut().insert(ticket, (list, i, name)));
        let done = Box::new(move |p: Option<mawj_core::picture::Pixels>| {
            on_screen(move |_| {
                let Some((list, i, name)) = WAITING.with(|w| w.borrow_mut().remove(&ticket)) else { return };
                if let (Some(p), Some(mut c)) = (p, list.row_data(i).filter(|c| c.name == name.as_str())) {
                    (c.poster, c.state) = (crate::to_image(p), 1);
                    list.set_row_data(i, c);
                }
            })
        });
        let (w, h) = (self.pixels(156.0), self.pixels(234.0));
        self.pictures.ask(Job { urls: poster_urls(t), width: w, height: h, radius: 0.0, whole: false, done });
    }

    pub fn finder_typed(&mut self, typed: &str) {
        match self.finder.kind {
            TONIGHT => self.tonight_ask(Some(typed.to_string())),
            WORDS | PICTURE => self.words_ask(typed),
            PAIR => self.pair_search(typed),
            _ => {}
        }
    }

    fn finder_pick(&mut self, i: usize) {
        let Some(t) = self.finder.works.get(i).cloned() else { return };
        if self.finder.kind == PAIR {
            return self.pair_with(t);
        }
        self.mate_close();
        self.open_title(t);
    }

    // ------------------------------------------------------------ tonight

    fn tonight_open(&mut self) {
        let tab = self.ui.upgrade().map_or(HOME, |ui| ui.get_tab() as usize);
        self.finder.want = match tab {
            MOVIES => 0,
            SERIES => 1,
            _ => 2,
        };
        self.finder_open(TONIGHT, "ماذا يُشاهَد الليلة؟", "اختيار المزاج يعطي خمسة اقتراحات من الكتالوج", "طلب خاص، مثل: قصة حقيقية وقصيرة");
    }

    /// Works of the rows that are here already, from all three pages.
    fn tonight_from(&self) -> Vec<Title> {
        let kind = ["movie", "series"].get(self.finder.want);
        let mut out: Vec<Title> = Vec::new();
        let rows: Vec<&Vec<Title>> = [HOME, MOVIES, SERIES].iter().filter_map(|p| self.pages.get(*p)).flat_map(|p| p.sections.iter().map(|s| &s.items)).collect();
        // One of each row in turn, so that the first rows do not fill the list.
        for at in 0..rows.iter().map(|r| r.len()).max().unwrap_or(0) {
            for t in rows.iter().filter_map(|r| r.get(at)) {
                if kind.is_none_or(|k| t.kind == *k) && matches!(t.kind.as_str(), "movie" | "series") && !out.iter().any(|o| o.id == t.id) {
                    out.push(t.clone());
                }
            }
        }
        out
    }

    fn tonight_ask(&mut self, wish: Option<String>) {
        if self.mate_is_busy() {
            return;
        }
        let from = self.tonight_from();
        if from.is_empty() {
            return self.finder_clear("لم تصل صفوف الكتالوج بعد. تُعاد المحاولة بعد ظهورها.");
        }
        self.finder_clear("");
        let turn = self.finder.turn;
        self.finder.turn += 1;
        let (mood, given) = (self.finder.mood, wish.is_some());
        let Some(secret) = self.said.secret() else {
            return self.tonight_show(mate::by_mood(mood, &from, turn).into_iter().map(|t| (t, String::new())).collect());
        };
        let wish = wish.unwrap_or_else(|| MOODS.get(mood).map_or("", |m| m.2).to_string());
        // Those that fit stand first, so that a long catalogue does not push them out.
        let mut list = from.clone();
        if !given {
            let fits = MOODS.get(mood).map_or(&[][..], |m| m.1);
            list.sort_by_key(|t| !t.genres.iter().any(|g| fits.iter().any(|f| g.to_lowercase().contains(f))));
        }
        if list.len() > MOST {
            let step = (turn * 30) % (list.len() - MOST + 1);
            list = list[step..step + MOST].to_vec();
        }
        let ask = mate::tonight(&wish, &list, &self.mate_lately().into_iter().take(12).collect::<Vec<_>>());
        let number = self.mate_begin();
        let net = self.net.clone();
        self.rt.spawn(async move {
            let q = Question { manner: "أنت خبير في السينما والمسلسلات، وتكتب بالعربية الفصحى.", before: &[], ask: &ask, picture: None, search: false, json: true };
            let got = mate::ask(&net, &crate::said::server(), &secret, &q).await.map(|t| mate::read_picks(&t, &list));
            on_screen(move |app| {
                if !app.mate_done(number) {
                    return;
                }
                match got {
                    Ok(p) if !p.is_empty() => app.tonight_show(p),
                    other => {
                        // The catalogue alone still has an answer to a mood, though not to a wish.
                        let trouble = other.err().map_or("لم يُعثر على ما يناسب في الكتالوج.".to_string(), |t| says(&t));
                        if !given {
                            app.tonight_show(mate::by_mood(mood, &from, turn).into_iter().map(|t| (t, String::new())).collect());
                        }
                        app.finder_note(&if given || app.finder.works.is_empty() { trouble } else { format!("{trouble}\nوهذه اختيارات من الكتالوج بحسب التصنيف والتقييم.") });
                    }
                }
            });
        });
    }

    fn tonight_show(&mut self, picks: Vec<(Title, String)>) {
        self.finder_clear(if picks.is_empty() { "لا يوجد في الكتالوج ما يناسب هذا المزاج. يمكن تجربة مزاج آخر." } else { "" });
        for (t, why) in picks {
            let why = if why.is_empty() { t.genres.iter().take(3).map(|g| arabic::genre(g)).collect::<Vec<_>>().join("، ") } else { why };
            self.finder_add(t, &why);
        }
        self.finder_seen();
    }

    /// The list is long enough to stand below the edge: it is brought into sight.
    fn finder_seen(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_visit(ui.get_mate_visit() + 1);
        }
    }

    // ------------------------------------------------------------ by words, by a picture, by voice

    fn from_search(&mut self, way: i32) {
        let Some(ui) = self.ui.upgrade() else { return };
        match way {
            0 => {
                self.finder_open(WORDS, "البحث بالوصف", "يُكتب ما يُتذكَّر من القصة أو من مشهد فيها", "مثل: محامية عبقرية تحب الحيتان");
                let typed = ui.get_search_text().trim().to_string();
                if self.said.secret().is_none() {
                } else if typed.chars().count() > 5 {
                    self.words_ask(&typed);
                } else {
                    ui.invoke_mate_write();
                }
            }
            // Without the key there is nothing to do with a picture, and the sheet says so.
            1 if self.said.secret().is_none() => self.picture_open(),
            1 => self.picture_look(),
            _ => self.pick_then("speech", |app, file| {
                let said = file.and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default().trim().to_string();
                if !said.is_empty() {
                    app.search_for(&said);
                }
            }),
        }
    }

    fn picture_open(&mut self) {
        self.finder_open(PICTURE, "البحث بصورة", "لقطة من العمل أو ملصق له", "أو وصف العمل كما يُتذكَّر");
    }

    pub fn picture_look(&mut self) {
        self.pick_then("image", |app, file| {
            let Some(file) = file else { return };
            app.picture_open();
            let number = app.mate_begin();
            app.mate_picture(file, 2, move |app, picture| {
                if !app.mate_done(number) {
                    return;
                }
                match picture {
                    Some(p) => app.works_ask(mate::PICTURE.into(), Some(p)),
                    None => app.finder_note("هذا الملف ليس صورة يمكن قراءتها."),
                }
            });
        });
    }

    fn words_ask(&mut self, words: &str) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_subject(format!("\u{200f}«{words}»").into());
        }
        self.works_ask(mate::describe(words), None);
    }

    fn works_ask(&mut self, ask: String, picture: Option<String>) {
        let Some(secret) = self.said.secret() else { return };
        self.finder_clear("");
        let number = self.mate_begin();
        let (net, addons) = (self.net.clone(), self.manifests.clone());
        self.rt.spawn(async move {
            let manner = mate::general(&[], &details::today());
            let q = Question { manner: &manner, before: &[], ask: &ask, picture: picture.as_deref(), search: false, json: false };
            let got = match mate::ask(&net, &crate::said::server(), &secret, &q).await {
                Ok(t) => mate::read(&t),
                Err(t) => {
                    return on_screen(move |app| {
                        if app.mate_done(number) {
                            app.finder_note(&says(&t));
                        }
                    });
                }
            };
            let text = got.text;
            on_screen(move |app| {
                if app.mate_is(number) {
                    app.finder_note(&text);
                }
            });
            let tasks: Vec<_> = got
                .works
                .into_iter()
                .map(|n| {
                    let (net, addons) = (net.clone(), addons.clone());
                    tokio::spawn(async move { mate::find(&net, &addons, &n).await.map(|t| (n, t)) })
                })
                .collect();
            for t in tasks {
                if let Ok(Some((n, t))) = t.await {
                    on_screen(move |app| {
                        if app.mate_is(number) {
                            app.finder_add(t, &n.why);
                        }
                    });
                }
            }
            on_screen(move |app| {
                if app.mate_done(number) && app.finder.works.is_empty() {
                    app.finder_note("لم يُعثر على أعمال مطابقة. يمكن تجربة وصف آخر.");
                }
            });
        });
    }

    // ------------------------------------------------------------ two works side by side

    fn pair_open(&mut self) {
        let Some(d) = self.title_now().and_then(|t| self.known_details(&t.id)).cloned() else { return self.toast("لم تكتمل تفاصيل العمل بعد") };
        let name = self.said_name(&d.title.name);
        self.finder.first = d;
        self.finder_open(PAIR, "مقارنة بين عملين", &format!("\u{200f}«{name}» وأي عمل آخر"), "اسم العمل الثاني");
        if let Some(ui) = self.ui.upgrade() {
            ui.invoke_mate_write();
        }
    }

    fn pair_search(&mut self, words: &str) {
        self.finder_clear("");
        let number = self.mate_begin();
        let (net, addons, words, first) = (self.net.clone(), self.manifests.clone(), words.to_string(), self.finder.first.title.id.clone());
        self.rt.spawn(async move {
            let got = mate::hits(&net, &addons, &words).await;
            on_screen(move |app| {
                if !app.mate_done(number) {
                    return;
                }
                app.finder_note(if got.is_empty() { "لم يُعثر على عمل بهذا الاسم." } else { "" });
                for t in got.into_iter().filter(|t| t.id != first) {
                    app.finder_add(t, "");
                }
            });
        });
    }

    fn pair_with(&mut self, t: Title) {
        if self.mate_is_busy() {
            return;
        }
        let number = self.mate_begin();
        let (net, disk, addons) = (self.net.clone(), self.pages_disk.clone(), self.manifests.clone());
        self.rt.spawn(async move {
            let got = details::fetch(&net, &disk, &addons, &t.kind, &t.id, crate::title::KEEP).await;
            on_screen(move |app| {
                if !app.mate_done(number) {
                    return;
                }
                match got {
                    Ok(mut d) => {
                        d.title.poster = d.title.poster.or(t.poster);
                        app.pair_show(d)
                    }
                    Err(_) => app.finder_note("تعذّر جلب تفاصيل هذا العمل. تُرجى المحاولة من جديد."),
                }
            });
        });
    }

    fn pair_show(&mut self, second: Details) {
        let (a, b) = (self.in_words(&self.finder.first), self.in_words(&second));
        self.finder_clear("");
        let Some(ui) = self.ui.upgrade() else { return };
        let pair: ModelRc<MateWork> = ModelRc::new(VecModel::from(vec![self.mate_card(&a.title, ""), self.mate_card(&b.title, "")]));
        ui.set_mate_pair(pair.clone());
        self.poster_into(&a.title, pair.clone(), 0);
        self.poster_into(&b.title, pair, 1);
        ui.set_mate_lines(ModelRc::new(VecModel::from(lines(&a, &b))));
        ui.set_mate_subject(format!("\u{200f}«{}» و«{}»", a.title.name, b.title.name).into());
        ui.invoke_mate_top();
        let Some(secret) = self.said.secret() else { return };
        let ask = mate::verdict(&self.finder.first, &second);
        let number = self.mate_begin();
        let net = self.net.clone();
        self.rt.spawn(async move {
            let manner = mate::general(&[], &details::today());
            let q = Question { manner: &manner, before: &[], ask: &ask, picture: None, search: false, json: false };
            let got = mate::ask(&net, &crate::said::server(), &secret, &q).await.map(|t| mate::read(&t).text);
            on_screen(move |app| {
                if app.mate_done(number) {
                    if let Some(ui) = app.ui.upgrade() {
                        ui.set_mate_verdict(got.unwrap_or_else(|t| says(&t)).into());
                    }
                }
            });
        });
    }
}

/// What the two have to say on each point; a point neither has anything on is left out.
fn lines(a: &Details, b: &Details) -> Vec<MateLine> {
    let seasons = |d: &Details| match d.seasons().iter().filter(|s| **s > 0).count() {
        0 => String::new(),
        n => arabic::seasons(n),
    };
    let of = |f: &dyn Fn(&Details) -> String| (f(a), f(b));
    let rate = |d: &Details| d.title.rating.as_deref().and_then(|r| r.parse::<f32>().ok());
    let win = match (rate(a), rate(b)) {
        (Some(x), Some(y)) if x > y => 1,
        (Some(x), Some(y)) if y > x => 2,
        _ => 0,
    };
    [
        ("التقييم", of(&|d| d.title.rating.clone().unwrap_or_default()), win),
        ("السنة", of(&|d| d.title.year.as_deref().map(arabic::years).unwrap_or_default()), 0),
        ("المدة", of(&|d| d.title.runtime.as_deref().and_then(arabic::runtime).unwrap_or_default()), 0),
        ("المواسم", of(&seasons), 0),
        ("التصنيف", of(&|d| d.title.genres.iter().take(3).map(|g| arabic::genre(g)).collect::<Vec<_>>().join("، ")), 0),
        ("الإخراج", of(&|d| d.directors.iter().take(2).cloned().collect::<Vec<_>>().join("، ")), 0),
        ("البطولة", of(&|d| d.cast.iter().take(4).map(|p| p.name.clone()).collect::<Vec<_>>().join("، ")), 0),
    ]
    .into_iter()
    .filter(|(_, (x, y), _)| !(x.is_empty() && y.is_empty()))
    .map(|(label, (x, y), win)| {
        let or = |s: String| if s.is_empty() { "—".to_string() } else { s };
        MateLine { label: label.into(), right: or(x).into(), left: or(y).into(), win }
    })
    .collect()
}
