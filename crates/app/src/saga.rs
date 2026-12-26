//! «عالم السلاسل»: works that belong together, as a voyage with its stops in one order or the other.

use crate::soon::today;
use crate::{later, on_screen, App, Chip, SagaCard, SagaStop};
use mawj_core::diary::Reminder;
use mawj_core::model::Title;
use mawj_core::saga::{self, Part, Saga, KINDS};
use mawj_core::{arabic, details, films, when};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

const SERIES: usize = 1;
const ANIME: usize = 2;
const STEP: f32 = 186.0;

#[derive(Default)]
pub struct Sagas {
    kind: usize,
    filter: i32,
    all: Vec<Saga>,
    /// Which of them are on the page.
    shown: Vec<usize>,
    cards: Rc<VecModel<SagaCard>>,
    one: Option<Saga>,
    /// The order the story happens in, once it was asked for.
    story: Option<Vec<usize>>,
    by_story: bool,
    asking: bool,
    /// The parts as they stand on the way.
    order: Vec<usize>,
    stops: Rc<VecModel<SagaStop>>,
    numbers: HashMap<String, u64>,
    busy: bool,
    note: String,
    turn: u64,
    clock: Timer,
}

pub fn wire(ui: &crate::MainWindow, app: &App) {
    let g = ui.global::<crate::Sagas>();
    g.set_cards(app.sagas.cards.clone().into());
    g.set_stops(app.sagas.stops.clone().into());
    g.on_back(|| later(|app| app.sagas_back()));
    g.on_pick_kind(|i| later(move |app| app.sagas_kind(i as usize)));
    g.on_pick_filter(|i| {
        later(move |app| {
            app.sagas.filter = i;
            app.sagas_show();
            app.sagas_top();
        })
    });
    g.on_need(|i| later(move |app| app.sagas_need(i as usize)));
    g.on_look(|i| later(move |app| app.sagas_look(i as usize)));
    g.on_need_stop(|i| later(move |app| app.saga_need(i as usize)));
    g.on_look_stop(|i| {
        later(move |app| {
            if let Some(p) = app.saga_part(i as usize) {
                app.open_title(p.title);
            }
        })
    });
    g.on_hold_stop(|i| {
        later(move |app| {
            if let Some(p) = app.saga_part(i as usize) {
                app.title_known(p.title.clone(), |app, t| app.mate_about(t)).then(|| app.mate_about(p.title));
            }
        })
    });
    g.on_order(|story| later(move |app| app.saga_order(story)));
    g.on_remind(|| later(|app| app.saga_remind()));
}

fn parts_said(n: usize) -> String {
    crate::person::counted(n, ["جزء واحد", "جزآن", "أجزاء", "جزءاً", "جزء"])
}

/// The way from stop to stop: the first at the right, each at its own height.
fn way(ups: &[f32], width: f32, margin: f32) -> String {
    let at = |i: usize| (width - margin - (i as f32 + 1.0) * STEP + 18.0 + 75.0, 98.0 + ups[i] * 70.0);
    if ups.len() < 2 {
        return String::new();
    }
    let mut out = String::new();
    for i in 0..ups.len() - 1 {
        let ((x0, y0), (x1, y1)) = (at(i), at(i + 1));
        let bend = if i % 2 == 0 { -64.0 } else { 64.0 };
        let point = |t: f32| {
            let u = 1.0 - t;
            let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0 + bend);
            (u * u * x0 + 2.0 * u * t * mx + t * t * x1, u * u * y0 + 2.0 * u * t * my + t * t * y1)
        };
        // Drawn in strokes, as a course on a chart.
        for k in 0..12 {
            let (a, b) = (point(k as f32 / 12.0), point((k as f32 + 0.55) / 12.0));
            out += &format!("M{:.0} {:.0}L{:.0} {:.0}", a.0, a.1, b.0, b.1);
        }
    }
    out
}

impl App {
    pub fn sagas_open(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        self.sagas.one = None;
        let g = ui.global::<crate::Sagas>();
        g.set_kinds(ModelRc::new(VecModel::from(KINDS.iter().enumerate().rev().map(|(i, k)| Chip { id: i as i32, label: (*k).into() }).collect::<Vec<_>>())));
        g.set_one(false);
        g.set_open(true);
        if self.sagas.all.is_empty() {
            self.sagas_kind(self.sagas.kind);
        } else {
            self.sagas_show();
        }
        self.sagas_top();
    }

    fn sagas_top(&self) {
        if let Some(ui) = self.ui.upgrade() {
            let g = ui.global::<crate::Sagas>();
            g.set_visit(g.get_visit() + 1);
        }
    }

    fn sagas_back(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let g = ui.global::<crate::Sagas>();
        self.sagas.clock.stop();
        if g.get_one() {
            g.set_one(false);
            self.sagas.one = None;
            return self.sagas_show();
        }
        g.set_open(false);
    }

    fn sagas_kind(&mut self, kind: usize) {
        let s = &mut self.sagas;
        s.kind = kind.min(ANIME);
        s.filter = 0;
        s.all.clear();
        s.busy = true;
        s.note.clear();
        s.turn += 1;
        let (turn, kind) = (s.turn, s.kind);
        self.sagas_show();
        self.sagas_top();
        let Some(f) = crate::title::films(self.settings.translate) else { return };
        // What was watched is known by one number, and the sagas by another.
        let mut seen: Vec<(i64, String, bool)> = self.me.progress.iter().filter(|p| p.done() && (p.content_id.starts_with("tt") || p.content_id.starts_with("tmdb:"))).map(|p| (p.last_watched, p.content_id.clone(), p.season.is_some())).collect();
        seen.sort_by_key(|s| std::cmp::Reverse(s.0));
        let mut once = HashSet::new();
        let seen: Vec<(String, bool)> = seen.into_iter().filter(|s| once.insert(s.1.clone())).map(|s| (s.1, s.2)).take(250).collect();
        let (net, disk) = (self.net.clone(), self.pages_disk.clone());
        self.rt.spawn(async move {
            let order: Vec<(String, bool)> = seen.iter().filter(|s| s.1 == (kind == SERIES)).cloned().collect();
            let numbers = if kind == ANIME { Default::default() } else { saga::numbers(&net, &disk, &f, order.clone()).await };
            let begun: Vec<u64> = order.iter().filter_map(|o| numbers.get(&o.0).copied()).collect();
            let got = saga::all(&net, &disk, &f, kind, begun).await;
            on_screen(move |app| {
                if app.sagas.turn != turn {
                    return;
                }
                app.sagas.busy = false;
                app.sagas.numbers.extend(numbers);
                match got {
                    Ok(all) => app.sagas.all = all,
                    Err(e) => app.sagas.note = format!("تعذّر جلب السلاسل. يُتحقق من الاتصال. ({e})"),
                }
                app.sagas_show();
            });
        });
    }

    /// Films that were seen whole, and series with an episode seen, by their numbers.
    fn sagas_seen(&self) -> HashSet<(u64, bool)> {
        self.me
            .progress
            .iter()
            .filter(|p| p.done())
            .filter_map(|p| Some((films::own_number(&p.content_id).or_else(|| self.sagas.numbers.get(&p.content_id).copied())?, p.season.is_some())))
            .collect()
    }

    fn part_seen(&self, seen: &HashSet<(u64, bool)>, p: &Part) -> bool {
        films::own_number(&p.title.id).is_some_and(|n| seen.contains(&(n, p.title.kind != "movie"))) || self.me.progress.iter().any(|x| x.content_id == p.title.id && x.done())
    }

    fn sagas_show(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let g = ui.global::<crate::Sagas>();
        let seen = self.sagas_seen();
        let s = &self.sagas;
        let of: Vec<usize> = s.all.iter().map(|x| x.parts.iter().filter(|p| self.part_seen(&seen, p)).count()).collect();
        let day = today();
        let out = |x: &Saga| x.parts.iter().filter(|p| p.day.as_deref().and_then(when::day).is_some_and(|d| d <= day)).count();
        let mut shown: Vec<usize> = (0..s.all.len())
            .filter(|&i| {
                let whole = of[i] >= out(&s.all[i]).max(1);
                match (s.kind, s.filter) {
                    (_, 0) | (ANIME, _) => true,
                    (_, 1) => of[i] == 0,
                    (SERIES, _) => of[i] > 0,
                    (_, 2) => of[i] > 0 && !whole,
                    _ => whole,
                }
            })
            .collect();
        // Those that were begun come first.
        shown.sort_by_key(|&i| (of[i] == 0, i));
        let cards: Vec<SagaCard> = shown
            .iter()
            .map(|&i| {
                let x = &s.all[i];
                let coming = x.coming(day).map(|c| format!("  ·  القادم {}", when::until(c.1 - day))).unwrap_or_default();
                let line = match s.kind {
                    ANIME => String::new(),
                    SERIES => format!("{}{coming}", crate::person::counted(x.parts.len(), ["عمل واحد", "عملان", "أعمال", "عملاً", "عمل"])),
                    _ if of[i] > 0 => format!("شوهد {} من {}{coming}", of[i], parts_said(x.parts.len())),
                    _ => format!("{}{coming}", parts_said(x.parts.len())),
                };
                SagaCard { name: x.name.as_str().into(), line: line.into(), picture: Default::default(), state: 0, seen: if s.kind == 0 { of[i] as i32 } else { 0 }, total: if s.kind == 0 { x.parts.len() as i32 } else { 0 } }
            })
            .collect();
        let filters: &[(i32, &str)] = if s.kind == SERIES { &[(0, "الكل"), (1, "لم تبدأ"), (2, "بدأت")] } else { &[(0, "الكل"), (1, "لم تبدأ"), (2, "لم تكتمل"), (3, "مكتملة")] };
        g.set_filters(ModelRc::new(VecModel::from(filters.iter().rev().map(|f| Chip { id: f.0, label: f.1.into() }).collect::<Vec<_>>())));
        g.set_kind(s.kind as i32);
        g.set_filter(s.filter);
        g.set_busy(s.busy);
        g.set_note(if !s.note.is_empty() { s.note.clone() } else if shown.is_empty() && !s.busy { "لا توجد سلسلة هنا بعد".into() } else { String::new() }.into());
        let bare = |c: &SagaCard| (c.name.clone(), c.line.clone(), c.seen);
        // Those that did not change keep their pictures.
        if self.sagas.shown == shown && self.sagas.cards.row_count() == cards.len() && self.sagas.cards.iter().zip(&cards).all(|(a, b)| a.name == b.name) {
            for (i, c) in cards.into_iter().enumerate() {
                if let Some(old) = self.sagas.cards.row_data(i).filter(|o| bare(o) != bare(&c)) {
                    self.sagas.cards.set_row_data(i, SagaCard { picture: old.picture, state: old.state, ..c });
                }
            }
        } else {
            self.sagas.cards.set_vec(cards);
        }
        self.sagas.shown = shown;
        if self.sagas.one.is_some() {
            self.saga_show();
        }
    }

    fn sagas_need(&mut self, at: usize) {
        let Some(x) = self.sagas.shown.get(at).and_then(|i| self.sagas.all.get(*i)) else { return };
        if self.sagas.cards.row_data(at).is_none_or(|c| c.state != 0) {
            return;
        }
        let (key, urls) = (x.key.clone(), [x.background.clone(), x.poster.clone()].into_iter().flatten().collect::<Vec<_>>());
        let w = self.pixels(400.0);
        self.ask_picture(urls, w, (w as f32 * 0.56) as u32, 0.0, move |app, p| {
            let here = app.sagas.shown.get(at).and_then(|i| app.sagas.all.get(*i)).is_some_and(|x| x.key == key);
            if let (true, Some(p), Some(mut c)) = (here, p, app.sagas.cards.row_data(at)) {
                (c.picture, c.state) = (p, 1);
                app.sagas.cards.set_row_data(at, c);
            }
        });
    }

    fn sagas_look(&mut self, at: usize) {
        let Some(x) = self.sagas.shown.get(at).and_then(|i| self.sagas.all.get(*i)).cloned() else { return };
        self.saga_open(x);
    }

    fn saga_open(&mut self, x: Saga) {
        let s = &mut self.sagas;
        s.turn += 1;
        let (turn, key, empty) = (s.turn, x.key.clone(), x.parts.is_empty());
        (s.story, s.by_story, s.asking) = (None, false, false);
        s.order.clear();
        s.stops.set_vec(Vec::new());
        s.one = Some(x);
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<crate::Sagas>().set_one(true);
        }
        self.saga_show();
        self.sagas_top();
        self.sagas.clock.start(TimerMode::Repeated, Duration::from_secs(20), || crate::with_app(|app| app.saga_clock()));
        let Some(f) = crate::title::films(self.settings.translate).filter(|_| empty) else { return };
        // An anime's seasons are asked for only when it is opened.
        let (net, disk) = (self.net.clone(), self.pages_disk.clone());
        self.rt.spawn(async move {
            let got = saga::one(&net, &disk, &f, &key).await;
            on_screen(move |app| {
                if app.sagas.turn != turn {
                    return;
                }
                match got {
                    Ok(x) => {
                        app.sagas.one = Some(x);
                        app.saga_show();
                        app.sagas_top();
                    }
                    Err(e) => app.toast(&format!("تعذّر جلب الأجزاء ({e})")),
                }
            });
        });
    }

    fn saga_part(&self, at: usize) -> Option<Part> {
        self.sagas.one.as_ref()?.parts.get(*self.sagas.order.get(at)?).cloned()
    }

    fn saga_show(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let g = ui.global::<crate::Sagas>();
        let Some(x) = self.sagas.one.clone() else { return };
        let order: Vec<usize> = match &self.sagas.story {
            Some(o) if self.sagas.by_story => o.clone(),
            _ => (0..x.parts.len()).collect(),
        };
        let seen = self.sagas_seen();
        let day = today();
        let count = |p: &Part| self.me.progress.iter().filter(|w| w.done() && w.season.is_some() && (w.content_id == p.title.id || films::own_number(&p.title.id).is_some_and(|n| self.sagas.numbers.get(&w.content_id) == Some(&n)))).count();
        let ups: Vec<f32> = (0..order.len()).map(|i| [0.75, 0.0, 0.95, 0.25, 0.85, 0.1][i % 6]).collect();
        let stops: Vec<SagaStop> = order
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let p = &x.parts[*n];
                let films = p.title.kind == "movie";
                let when = match p.day.as_deref().map(|d| (d, when::day(d))) {
                    Some((d, Some(n))) if n > day => arabic::day(d),
                    Some((d, _)) => d.get(..4).unwrap_or("").to_string(),
                    None => "لم يُعلن موعده".into(),
                };
                let watched = if films { 0 } else { count(p) };
                let line = [when, p.note.clone(), if watched > 0 { format!("شوهد منها {watched}") } else { String::new() }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ");
                let old = self.sagas.order.get(i).filter(|o| **o == *n).and_then(|_| self.sagas.stops.row_data(i)).filter(|s| s.state == 1 && s.name == self.said_name(&p.title.name).as_str());
                SagaStop { name: self.said_name(&p.title.name).into(), line: line.into(), picture: old.as_ref().map(|o| o.picture.clone()).unwrap_or_default(), state: old.map_or(0, |o| o.state), seen: films && self.part_seen(&seen, p), aside: p.aside, up: ups[i] }
            })
            .collect();
        let (all, done) = (x.parts.len(), stops.iter().filter(|s| s.seen).count());
        g.set_name(x.name.as_str().into());
        g.set_over(if all == 0 { "عالم السلسلة  ·  لحظات…".into() } else if done > 0 { format!("عالم السلسلة  ·  شوهد {done} من {}", parts_said(all)) } else { format!("عالم السلسلة  ·  {}", parts_said(all)) }.into());
        let width = ui.window().size().width as f32 / ui.window().scale_factor();
        let margin = if width < 700.0 { 20.0 } else { 56.0 };
        g.set_way(way(&ups, width.max(2.0 * margin + all as f32 * STEP), margin).into());
        g.set_as_it_happens(self.sagas.by_story);
        g.set_asking(self.sagas.asking);
        crate::shelf::settle(&self.sagas.stops, stops);
        self.sagas.order = order;
        self.saga_clock();
    }

    fn saga_clock(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let g = ui.global::<crate::Sagas>();
        let coming = self.sagas.one.as_ref().and_then(|x| x.coming(today()).map(|(p, d)| (p.clone(), d)));
        g.set_has_coming(coming.is_some());
        let Some((p, day)) = coming else { return };
        let left = (day * 86_400 - crate::soon::away() - when::now()).max(0);
        g.set_coming(self.said_name(&p.title.name).into());
        g.set_coming_line(format!("{}، {}", when::WEEK[when::weekday(day)], arabic::day(&details::day_of(day))).into());
        let clock: Vec<SharedString> = [left / 86_400, left / 3600 % 24, left / 60 % 60].iter().map(|n| n.to_string().into()).collect();
        g.set_clock(ModelRc::new(VecModel::from(clock)));
        g.set_told(self.is_reminded(&p.title));
    }

    fn saga_remind(&mut self) {
        let Some((p, day)) = self.sagas.one.as_ref().and_then(|x| x.coming(today()).map(|(p, d)| (p.clone(), d))) else { return };
        let title = Title { name: self.said_name(&p.title.name), ..p.title };
        let r = Reminder { title: title.clone(), day: details::day_of(day), text: format!("يبدأ اليوم عرض «{}»", title.name) };
        self.remind_of(&title, r);
        self.saga_clock();
    }

    fn saga_need(&mut self, at: usize) {
        let Some(p) = self.saga_part(at) else { return };
        if self.sagas.stops.row_data(at).is_none_or(|s| s.state != 0) {
            return;
        }
        let (w, key) = (self.pixels(120.0), p.title.key());
        self.ask_picture(crate::poster_urls(&p.title), w, w * 3 / 2, 0.0, move |app, pic| {
            if let (true, Some(pic), Some(mut s)) = (app.saga_part(at).is_some_and(|p| p.title.key() == key), pic, app.sagas.stops.row_data(at)) {
                (s.picture, s.state) = (pic, 1);
                app.sagas.stops.set_row_data(at, s);
            }
        });
    }

    /// The order of the story is asked of the companion once, and used only when it knows every part.
    fn saga_order(&mut self, story: bool) {
        if !story || self.sagas.story.is_some() {
            self.sagas.by_story = story;
            self.saga_show();
            return self.sagas_top();
        }
        let Some(secret) = self.said.secret() else { return self.toast("يلزم مفتاح Gemini لترتيب القصة، ويُضاف من الإعدادات") };
        let Some(x) = self.sagas.one.clone().filter(|x| !x.parts.is_empty() && !self.sagas.asking) else { return };
        self.sagas.asking = true;
        self.saga_show();
        let (net, disk, turn) = (self.net.clone(), self.pages_disk.clone(), self.sagas.turn);
        self.rt.spawn(async move {
            // It never changes, unless a part is added.
            let key = format!("story:{}:{}", x.key, x.parts.len());
            let got = match disk.get(&key).and_then(|b| serde_json::from_slice::<Vec<usize>>(&b).ok()).filter(|o| o.len() == x.parts.len()) {
                Some(o) => Some(o),
                None => {
                    let o = saga::as_it_happens(&net, &crate::said::server(), &secret, &x).await;
                    if let Some(b) = o.as_ref().and_then(|o| serde_json::to_vec(o).ok()) {
                        disk.put(&key, &b);
                    }
                    o
                }
            };
            on_screen(move |app| {
                if app.sagas.turn != turn {
                    return;
                }
                app.sagas.asking = false;
                if got.is_none() {
                    app.toast("لم يصل ترتيب مؤكد لقصة هذه السلسلة");
                }
                app.sagas.by_story = got.is_some();
                app.sagas.story = got;
                app.saga_show();
                app.sagas_top();
            });
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_way_from_right_to_left() {
        let w = super::way(&[0.0, 1.0], 1000.0, 56.0);
        assert!(w.starts_with("M851 98L"), "{w}");
        assert!(super::way(&[0.5], 1000.0, 56.0).is_empty());
    }
}
