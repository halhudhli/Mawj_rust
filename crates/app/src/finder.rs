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

/// So many are shown for tonight.
const SHOWN: usize = 5;
/// So many names are remembered, not to be told again.
const TOLD: usize = 40;
/// A sheet that waits longer than this for its glass comes up without it.
const PATIENCE: Duration = Duration::from_millis(300);

/// What one of the sheets found, kept as it stands until it is asked again.
#[derive(Default)]
struct Picks {
    works: Vec<Title>,
    shown: Rc<VecModel<MateWork>>,
    note: String,
    subject: String,
    /// Named, but found nowhere that is searched.
    missing: Vec<String>,
}

#[derive(Default)]
pub struct Finder {
    pub kind: i32,
    /// For tonight, for the searches, and for a comparison.
    lists: [Picks; 3],
    mood: usize,
    want: usize,
    /// How often tonight was asked for, so that the same five do not come again.
    turn: usize,
    /// The wish for tonight and what was changed about it since.
    wishes: Vec<String>,
    told: Vec<String>,
    /// Found besides those that are shown: one takes its place for «غيره».
    spare: Vec<(Title, String)>,
    /// The page tonight was asked from.
    tab: usize,
    /// The sheet a work was opened from: it is there again on the way back.
    pub again: Option<i32>,
    first: Details,
    rise: Timer,
    back: Timer,
}

impl Finder {
    fn picks(&mut self) -> &mut Picks {
        let i = match self.kind {
            TONIGHT => 0,
            PAIR => 2,
            _ => 1,
        };
        &mut self.lists[i]
    }
}

/// What is written over each sheet, and in its empty line.
fn heading(kind: i32) -> (&'static str, &'static str) {
    match kind {
        TONIGHT => ("ماذا يُشاهَد الليلة؟", "طلب خاص، مثل: قصة حقيقية وقصيرة"),
        WORDS => ("البحث بالوصف", "مثل: محامية عبقرية تحب الحيتان"),
        PICTURE => ("البحث بصورة", "أو وصف العمل كما يُتذكَّر"),
        _ => ("مقارنة بين عملين", "اسم العمل الثاني"),
    }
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
    ui.on_mate_swap(|i| later(move |app| app.tonight_swap(i as usize)));
    ui.on_mate_look_for(|i| later(move |app| app.missing_look(i as usize)));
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
        if self.kids_on() {
            return self.toast("الرفيق غير متاح في ملف الأطفال");
        }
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
        let (ground, pale) = self.world_glass();
        Some(Place { x: ui.get_mate_x(), y: size.height - height, width, height, window: (size.width, size.height), ground, pale })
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

    fn finder_open(&mut self, kind: i32, subject: &str) {
        self.mate_drop();
        self.finder.kind = kind;
        self.finder_clear("");
        self.finder_subject(subject);
        self.finder_show();
    }

    /// The sheet as it was left.
    fn finder_show(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let kind = self.finder.kind;
        let (head, _) = heading(kind);
        ui.set_mate_kind(kind);
        ui.set_mate_heading(head.into());
        ui.set_mate_turns(ModelRc::default());
        let p = self.finder.picks();
        ui.set_mate_subject(p.subject.as_str().into());
        ui.set_mate_note(p.note.as_str().into());
        ui.set_mate_picks(p.shown.clone().into());
        let some = !p.works.is_empty();
        self.finder_missing();
        self.finder_marks();
        self.finder_hint();
        if some {
            self.finder_seen();
        }
        self.sheet_open();
    }

    /// On the way back from a work that was opened from a sheet.
    pub fn finder_again(&mut self) {
        if let Some(kind) = self.finder.again.take() {
            if self.finder.kind != kind {
                self.mate_drop();
                self.finder.kind = kind;
            }
            if !self.finder.picks().works.is_empty() {
                // The page below has to be there whole before the glass is made of it.
                self.finder.back.start(TimerMode::SingleShot, Duration::from_millis(380), move || {
                    later(move |app| {
                        if app.finder.kind == kind && !app.on_title() && !app.mate_is_over() {
                            app.finder_show();
                        }
                    })
                });
            }
        }
    }

    fn finder_hint(&mut self) {
        let kind = self.finder.kind;
        let changes = kind == TONIGHT && !self.finder.picks().works.is_empty();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_hint(if changes { "تعديل الاقتراحات، مثل: أقصر، أو أقدم، أو بلا رعب" } else { heading(kind).1 }.into());
        }
    }

    fn finder_subject(&mut self, subject: &str) {
        self.finder.picks().subject = subject.to_string();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_subject(subject.into());
        }
    }

    fn finder_missing(&mut self) {
        let names: Vec<slint::SharedString> = self.finder.picks().missing.iter().map(|m| m.as_str().into()).collect();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_missing(ModelRc::new(VecModel::from(names)));
        }
    }

    /// A name that was found nowhere is looked for once more on the search page, where all that is near it shows.
    fn missing_look(&mut self, i: usize) {
        let Some(name) = self.finder.picks().missing.get(i).cloned() else { return };
        self.mate_close();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_tab(crate::find::SEARCH as i32);
        }
        self.search_for(&name);
    }

    fn finder_marks(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_mood(self.finder.mood as i32);
            ui.set_mate_want(self.finder.want as i32);
        }
    }

    fn finder_clear(&mut self, note: &str) {
        let p = self.finder.picks();
        p.works.clear();
        p.missing.clear();
        p.shown.set_vec(Vec::new());
        self.finder_note(note);
        self.finder_missing();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_lines(ModelRc::default());
            ui.set_mate_pair(ModelRc::default());
            ui.set_mate_verdict("".into());
        }
    }

    fn finder_note(&mut self, note: &str) {
        self.finder.picks().note = note.to_string();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_note(note.into());
        }
    }

    fn finder_add(&mut self, t: Title, why: &str) {
        if self.finder.picks().works.iter().any(|w| w.key() == t.key()) {
            return;
        }
        let card = self.mate_card(&t, why);
        let p = self.finder.picks();
        let i = p.works.len();
        p.shown.push(card);
        p.works.push(t.clone());
        let list = p.shown.clone().into();
        self.poster_into(&t, list, i);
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
        let Some(t) = self.finder.picks().works.get(i).cloned() else { return };
        if self.finder.kind == PAIR {
            return self.pair_with(t);
        }
        self.mate_close();
        let from = self.finder.kind;
        let below = self.on_title();
        self.open_title(t);
        self.finder.again = (!below).then_some(from);
    }

    // ------------------------------------------------------------ tonight

    fn tonight_open(&mut self) {
        let tab = self.ui.upgrade().map_or(HOME, |ui| ui.get_tab() as usize);
        let here = self.finder.kind == TONIGHT;
        let going = here && self.mate_is_busy();
        // What was suggested on this page is still there, and so is what is being looked for.
        if self.finder.tab == tab && (going || !self.finder.lists[0].works.is_empty()) {
            if !here {
                self.mate_drop();
                self.finder.kind = TONIGHT;
            }
            return self.finder_show();
        }
        self.finder.tab = tab;
        self.finder.want = match tab {
            MOVIES => 0,
            SERIES => 1,
            _ => 2,
        };
        self.finder.spare.clear();
        self.finder.wishes.clear();
        self.finder_open(TONIGHT, "يُختار المزاج، أو يُكتب طلب خاص");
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

    /// Asked by the button for a mood; by words for a wish, or for a change to what is there.
    fn tonight_ask(&mut self, words: Option<String>) {
        if self.mate_is_busy() {
            return;
        }
        let (name, _, mood) = MOODS.get(self.finder.mood).copied().unwrap_or(MOODS[0]);
        match words {
            Some(w) if self.finder.picks().works.is_empty() => self.finder.wishes = vec![w],
            Some(w) => self.finder.wishes.push(w),
            None => self.finder.wishes = vec![mood.to_string()],
        }
        let told: Vec<&str> = self.finder.wishes.iter().map(|w| if w == mood { name } else { w }).collect();
        let subject = format!("\u{200f}{}", told.join("  ·  "));
        self.finder_clear("");
        self.finder_subject(&subject);
        self.finder_hint();
        self.finder.spare.clear();
        self.finder.turn += 1;
        if self.said.secret().is_none() {
            return self.tonight_from_rows("");
        }
        self.tonight_send(None);
    }

    /// `place` is that of one work which another is wanted for; without it all are new.
    fn tonight_send(&mut self, place: Option<usize>) {
        let Some(secret) = self.said.secret() else { return };
        let seen: Vec<String> = self.mate_lately().into_iter().take(12).collect();
        let kind = ["movie", "series"].get(self.finder.want).copied().unwrap_or("");
        let ask = mate::tonight(&self.finder.wishes, kind, &seen, &self.finder.told, &details::today());
        let number = self.mate_begin();
        self.tonight_moon();
        let (net, addons) = (self.net.clone(), self.manifests.clone());
        self.rt.spawn(async move {
            let q = Question { manner: "أنت خبير في السينما والمسلسلات العالمية، وتكتب بالعربية الفصحى.", before: &[], ask: &ask, picture: None, search: false, json: true };
            let named = match mate::ask(&net, &crate::said::server(), &secret, &q).await {
                Ok(t) => mate::read_picks(&t),
                Err(t) => {
                    return on_screen(move |app| {
                        if app.mate_done(number) {
                            if place.is_some() { app.toast(says(&t).lines().next().unwrap_or("")) } else { app.tonight_from_rows(&says(&t)) }
                        }
                    });
                }
            };
            let names: Vec<String> = named.iter().map(|n| n.title.clone()).collect();
            on_screen(move |app| {
                app.finder.told.extend(names);
                let over = app.finder.told.len().saturating_sub(TOLD);
                app.finder.told.drain(..over);
            });
            // Looked for side by side, and shown in the order they were named.
            let tasks: Vec<_> = named
                .into_iter()
                .map(|n| {
                    let (net, addons) = (net.clone(), addons.clone());
                    tokio::spawn(async move { (mate::find(&net, &addons, &n).await, n) })
                })
                .collect();
            for t in tasks {
                if let Ok((found, n)) = t.await {
                    on_screen(move |app| app.tonight_found(number, place, n, found));
                }
            }
            on_screen(move |app| app.tonight_end(number, place));
        });
    }

    fn tonight_found(&mut self, number: u32, place: Option<usize>, n: mate::Named, found: Option<Title>) {
        if !self.mate_is(number) || self.finder.kind != TONIGHT {
            return;
        }
        let Some(t) = found else {
            let missing = &mut self.finder.picks().missing;
            if missing.len() < 3 && !missing.contains(&n.title) {
                missing.push(n.title);
            }
            return;
        };
        let wanted = ["movie", "series"].get(self.finder.want).is_none_or(|k| t.kind == *k);
        if !wanted || self.finder.spare.iter().any(|s| s.0.id == t.id) || self.finder.picks().works.iter().any(|w| w.id == t.id) {
            return;
        }
        match place {
            // The first that is found takes the place, and the rest wait for the next time.
            Some(i) if self.mate_is_busy() => {
                self.mate_busy(false);
                self.tonight_put(i, t, &n.why);
            }
            None if self.finder.picks().works.len() < SHOWN => {
                self.finder_add(t, &n.why);
                self.tonight_moon();
                match self.finder.picks().works.len() {
                    1 => self.finder_seen(),
                    SHOWN => self.mate_busy(false),
                    _ => {}
                }
            }
            _ => self.finder.spare.push((t, n.why)),
        }
    }

    fn tonight_end(&mut self, number: u32, place: Option<usize>) {
        if !self.mate_is(number) || self.finder.kind != TONIGHT {
            return;
        }
        let waiting = self.mate_is_busy();
        self.mate_busy(false);
        self.finder_missing();
        self.finder_hint();
        if place.is_some() && waiting {
            self.toast("لم يُعثر على بديل هذه المرة");
        } else if place.is_none() && self.finder.picks().works.is_empty() {
            self.tonight_from_rows("لم يُعثر على أعمال تناسب هذا الطلب.");
        }
    }

    /// Out of the catalogue alone: without a key, or when the companion cannot be reached.
    fn tonight_from_rows(&mut self, trouble: &str) {
        // The catalogue has an answer to a mood, though not to a wish.
        let mood = MOODS.get(self.finder.mood).is_some_and(|m| self.finder.wishes == [m.2]);
        let from = self.tonight_from();
        let mut all = if mood { mate::by_mood(self.finder.mood, &from, self.finder.turn) } else { Vec::new() }.into_iter();
        let why = |t: &Title| t.genres.iter().take(3).map(|g| arabic::genre(g)).collect::<Vec<_>>().join("، ");
        for t in all.by_ref().take(SHOWN) {
            let why = why(&t);
            self.finder_add(t, &why);
        }
        self.finder.spare = all.map(|t| (why(&t), t)).map(|(w, t)| (t, w)).collect();
        let some = !self.finder.picks().works.is_empty();
        let note = match (trouble.is_empty(), some) {
            (true, true) => String::new(),
            (true, false) if from.is_empty() => "لم تصل صفوف الكتالوج بعد. تُعاد المحاولة بعد ظهورها.".into(),
            (true, false) => "لا يوجد في الكتالوج ما يناسب هذا المزاج. يمكن تجربة مزاج آخر.".into(),
            (false, true) => format!("{trouble}\nوهذه اختيارات من الكتالوج بحسب التصنيف والتقييم."),
            (false, false) => trouble.into(),
        };
        self.finder_note(&note);
        self.finder_hint();
        if some {
            self.finder_seen();
        }
    }

    /// The moon grows with what has been found, and is full with the fifth.
    fn tonight_moon(&mut self) {
        let full = self.finder.picks().works.len() as f32 / SHOWN as f32;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_moon(full);
        }
    }

    /// «غيره»: one is changed, and the others stay.
    fn tonight_swap(&mut self, i: usize) {
        if self.mate_is_busy() || i >= self.finder.picks().works.len() {
            return;
        }
        if !self.finder.spare.is_empty() {
            let (t, why) = self.finder.spare.remove(0);
            return self.tonight_put(i, t, &why);
        }
        if self.said.secret().is_none() || self.finder.wishes.is_empty() {
            return self.toast("لا يوجد في الكتالوج غير هذه لهذا المزاج");
        }
        self.tonight_send(Some(i));
    }

    fn tonight_put(&mut self, i: usize, t: Title, why: &str) {
        let card = self.mate_card(&t, why);
        let p = self.finder.picks();
        if i >= p.works.len() {
            return;
        }
        p.works[i] = t.clone();
        p.shown.set_row_data(i, card);
        let list = p.shown.clone().into();
        self.poster_into(&t, list, i);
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
                self.finder_open(WORDS, "يُكتب ما يُتذكَّر من القصة أو من مشهد فيها");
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
        self.finder_open(PICTURE, "لقطة من العمل أو ملصق له");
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
        self.finder_subject(&format!("\u{200f}«{words}»"));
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
                if app.mate_done(number) && app.finder.picks().works.is_empty() {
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
        self.finder_open(PAIR, &format!("\u{200f}«{name}» وأي عمل آخر"));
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
        ("البطولة", of(&|d| d.cast.iter().filter(|p| !p.maker).take(4).map(|p| p.name.clone()).collect::<Vec<_>>().join("، ")), 0),
    ]
    .into_iter()
    .filter(|(_, (x, y), _)| !(x.is_empty() && y.is_empty()))
    .map(|(label, (x, y), win)| {
        let or = |s: String| if s.is_empty() { "—".to_string() } else { s };
        MateLine { label: label.into(), right: or(x).into(), left: or(y).into(), win }
    })
    .collect()
}
