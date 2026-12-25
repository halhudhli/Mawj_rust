//! What can be done with someone's page: following, a birthday, a marathon, two careers side by
//! side, the way between two, a scene to guess, the lands, and the years in photos.

use crate::person::{counted, COUNT_WORKS};
use crate::{later, on_screen, tablet, to_image, Answer, App, Chip, Fame as Desk, Land, Rung, Shot, Slip, Versus};
use mawj_core::diary::Fan;
use mawj_core::fame::{self, Hit, Still, Stop};
use mawj_core::mate::{self, Question};
use mawj_core::model::Title;
use mawj_core::person::{self, Human, Work};
use mawj_core::{arabic, details, library};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::rc::Rc;
use std::time::Duration;

const MARATHON: i32 = 1;
const SEARCH: i32 = 2;
const SIDES: i32 = 3;
const WAY: i32 = 4;
const GUESS: i32 = 5;
const LANDS: i32 = 6;
const FACTS: i32 = 7;

const ROUNDS: usize = 5;
const MONTH: Duration = Duration::from_secs(30 * 24 * 3600);

/// What a line of the list leads to.
#[derive(Clone)]
enum Goal {
    Work(Title),
    Someone(Hit),
    Nowhere,
}

#[derive(Default)]
pub struct Fames {
    mode: i32,
    /// What someone is looked for: SIDES or WAY.
    aim: i32,
    /// Tells the answer that is waited for from an older one.
    number: u64,
    rungs: Rc<VecModel<Rung>>,
    goals: Vec<(Goal, Option<String>)>,
    stills: Rc<VecModel<Shot>>,
    years: Vec<Still>,
    writing: Timer,
    /// The scenes to guess, which one it is, and how many were right.
    scenes: Vec<Title>,
    round: usize,
    right: usize,
    choices: Vec<Title>,
    marathon: Vec<Title>,
}

pub fn wire(ui: &crate::MainWindow, app: &App) {
    let desk = ui.global::<Desk>();
    desk.set_rungs(app.fames.rungs.clone().into());
    desk.set_stills(app.fames.stills.clone().into());
    desk.on_act(|i| later(move |app| app.fame_act(i)));
    desk.on_pick_floor(|i| later(move |app| app.person_filter(|o| o.floor = i)));
    desk.on_pick_year(|i| later(move |app| app.person_filter(|o| o.year = i)));
    desk.on_need_still(|i| later(move |app| app.fame_need_still(i as usize)));
    desk.on_see(|i| later(move |app| app.fame_see(i as usize)));
    desk.on_back(|| later(|app| app.fame_back()));
    desk.on_look(|t| later(move |app| app.fame_look(t.to_string())));
    desk.on_need_rung(|i| later(move |app| app.fame_need_rung(i as usize)));
    desk.on_open_rung(|i| later(move |app| app.fame_open_rung(i as usize)));
    desk.on_press(|| later(|app| app.fame_press()));
    desk.on_answer(|i| later(move |app| app.fame_answer(i as usize)));
    desk.on_slip_act(|| {
        later(|app| {
            app.fame_shut();
            app.mine_close();
            if let Some(ui) = app.ui.upgrade() {
                ui.invoke_to_key();
            }
        })
    });
    // The first pages come before the news of those who are followed.
    app.rt.spawn(async {
        tokio::time::sleep(Duration::from_secs(20)).await;
        on_screen(|app| app.fame_news());
    });
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

fn alarm(of: &str) -> i32 {
    of.bytes().fold(11i32, |h, b| h.wrapping_mul(31).wrapping_add(i32::from(b)))
}

fn rate(w: &Work) -> Option<f32> {
    w.title.rating.as_deref()?.parse().ok().filter(|r| *r > 0.0)
}

/// Another order each time, without anything that has to be secret.
fn shuffle<T>(list: &mut [T], mut seed: u64) {
    for i in (1..list.len()).rev() {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        list.swap(i, (seed >> 33) as usize % (i + 1));
    }
}

fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64)
}

/// The lines of a comparison, each with the one who is ahead. Only what the same source tells of
/// both is counted: a page knows more of the one it is about.
fn compare(a: &Human, b: &Human, translate: bool) -> Vec<Versus> {
    struct Of {
        all: usize,
        films: usize,
        series: usize,
        mean: Option<f32>,
        best: Option<(f32, String)>,
        years: Option<(i32, i32)>,
    }
    let of = |h: &Human| {
        let works = || h.works.iter().filter(|w| w.film.is_some());
        // A rating of a handful of people says little about a career.
        let rated: Vec<(f32, &Work)> = works().filter(|w| w.fame >= 50).filter_map(|w| Some((rate(w)?, w))).collect();
        let years: Vec<i32> = works().filter_map(|w| w.title.year.as_deref()?.get(..4)?.parse().ok()).collect();
        Of {
            all: works().count(),
            films: works().filter(|w| w.title.kind == "movie").count(),
            series: works().filter(|w| w.title.kind != "movie").count(),
            mean: (!rated.is_empty()).then(|| rated.iter().map(|r| r.0).sum::<f32>() / rated.len() as f32),
            best: rated.iter().filter(|r| r.1.episodes != 1).max_by(|x, y| x.0.total_cmp(&y.0)).map(|r| (r.0, fame::said(r.1, translate).to_string())),
            years: years.iter().min().zip(years.iter().max()).map(|(a, b)| (*a, *b)),
        }
    };
    let (x, y) = (of(a), of(b));
    let line = |label: &str, a: String, b: String, ahead: std::cmp::Ordering| Versus { label: label.into(), a: a.into(), b: b.into(), ahead: match ahead { std::cmp::Ordering::Greater => 1, std::cmp::Ordering::Less => 2, _ => 0 } };
    let count = |label: &str, a: usize, b: usize| line(label, a.to_string(), b.to_string(), a.cmp(&b));
    let none = || "—".to_string();
    let mut out = vec![count("الأعمال", x.all, y.all), count("الأفلام", x.films, y.films), count("المسلسلات", x.series, y.series)];
    let tenth = |r: Option<f32>| r.map(|r| (r * 10.0).round() as i32);
    out.push(line("متوسط التقييم", x.mean.map_or_else(none, |r| format!("★ {r:.1}")), y.mean.map_or_else(none, |r| format!("★ {r:.1}")), tenth(x.mean).cmp(&tenth(y.mean))));
    let best = |b: &Option<(f32, String)>| b.as_ref().map_or_else(none, |b| format!("\u{200f}{} · {:.1}", b.1, b.0));
    out.push(line("الأعلى تقييماً", best(&x.best), best(&y.best), tenth(x.best.as_ref().map(|b| b.0)).cmp(&tenth(y.best.as_ref().map(|b| b.0)))));
    let years = |y: Option<(i32, i32)>| y.map_or_else(none, |(a, b)| if a == b { a.to_string() } else { format!("{a} – {b}") });
    let long = |y: Option<(i32, i32)>| y.map(|(a, b)| b - a);
    out.push(line("سنوات المسيرة", years(x.years), years(y.years), long(x.years).cmp(&long(y.years))));
    out
}

impl App {
    fn fame_desk<T>(&self, f: impl FnOnce(Desk) -> T) -> Option<T> {
        self.ui.upgrade().map(|ui| f(ui.global::<Desk>()))
    }

    fn fame_who(&self) -> Option<(Hit, Human)> {
        let h = self.person_now()?.clone();
        let name = self.person_label(&self.person_name().unwrap_or_default());
        Some((Hit { film: h.film?, name, photo: h.photos.first().cloned(), known: String::new() }, h))
    }

    fn fame_rung_of(&self, w: &Work, number: String) -> (Rung, (Goal, Option<String>)) {
        let name = fame::said(w, self.settings.translate).to_string();
        let side = [w.title.year.clone(), w.title.rating.as_ref().map(|r| format!("★ {r}")), (w.title.kind != "movie").then(|| "مسلسل".to_string())].into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
        let t = Title { name: name.clone(), ..w.title.clone() };
        (Rung { number: number.into(), name: name.into(), side: format!("\u{200f}{side}").into(), picture: Image::default(), state: 0, someone: false }, (Goal::Work(t), w.title.poster.clone()))
    }

    /// Someone's page is laid out anew: nothing of the last one stays.
    pub fn fame_clear(&mut self) {
        self.fames.number += 1;
        self.fames.years.clear();
        self.fames.stills.set_vec(Vec::new());
        self.fame_desk(|d| {
            d.set_open(false);
            d.set_seeing(-1);
            d.set_ready(false);
            d.set_years(ModelRc::default());
        });
    }

    /// What the small buttons say, once it is known who it is.
    pub fn fame_state(&mut self) {
        let Some((who, h)) = self.fame_who() else {
            self.fame_desk(|d| d.set_ready(false));
            return;
        };
        let fan = self.diary().fans.into_iter().find(|f| f.film == who.film).unwrap_or_default();
        let scenes = h.works.iter().filter(|w| w.title.background.is_some()).count();
        self.fame_desk(|d| {
            d.set_follow(fan.follow);
            d.set_birthday(fan.birthday);
            d.set_has_day(h.born.as_ref().is_some_and(|b| b.len() == 10) && h.died.is_none());
            d.set_has_quiz(scenes >= 6);
            d.set_ready(true);
        });
    }

    /// The photos of the years, asked for once the page stands.
    pub fn fame_years(&mut self) {
        let Some((_, h)) = self.fame_who() else { return };
        if !self.fames.years.is_empty() || !h.name.is_ascii() && h.name.split_whitespace().count() < 2 {
            return;
        }
        let (net, disk, number, name) = (self.net.clone(), self.pages_disk.clone(), self.persons_number(), h.name.clone());
        self.rt.spawn(async move {
            let key = format!("years:1:{name}");
            let kept = disk.get_newer(&key, MONTH).and_then(|b| serde_json::from_slice::<Vec<Still>>(&b).ok());
            let got = match kept {
                Some(s) => s,
                None => match fame::stills(&net, &crate::person::places(), &name).await {
                    Ok(s) => {
                        disk.put(&key, &serde_json::to_vec(&s).unwrap_or_default());
                        s
                    }
                    Err(e) => return log::info!("no photos of the years: {e}"),
                },
            };
            on_screen(move |app| {
                if app.persons_number() == number && got.len() > 2 {
                    app.fames.stills.set_vec(got.iter().map(|s| Shot { picture: Image::default(), state: 0, name: s.year.as_str().into(), kind: "".into() }).collect::<Vec<_>>());
                    app.fames.years = got;
                }
            });
        });
    }

    fn fame_need_still(&mut self, at: usize) {
        let Some(s) = self.fames.years.get(at).cloned() else { return };
        if self.fames.stills.row_data(at).is_none_or(|x| x.state != 0) {
            return;
        }
        let (w, h) = (self.pixels(142.0), self.pixels(186.0));
        self.ask_picture(vec![s.picture.clone()], w, h, 0.0, move |app, p| {
            let same = app.fames.years.get(at).is_some_and(|x| x.picture == s.picture);
            if let (Some(p), Some(mut x), true) = (p, app.fames.stills.row_data(at), same) {
                (x.picture, x.state) = (p, 1);
                app.fames.stills.set_row_data(at, x);
            }
        });
    }

    fn fame_see(&mut self, at: usize) {
        let Some(s) = self.fames.years.get(at).cloned() else { return };
        self.fame_desk(|d| {
            d.set_large_ready(false);
            d.set_seeing(at as i32);
        });
        let size = self.ui.upgrade().map_or(1280, |ui| ui.window().size().width.clamp(640, 1600));
        let done = Box::new(move |p: Option<mawj_core::picture::Pixels>| {
            on_screen(move |app| {
                app.fame_desk(|d| {
                    if let (Some(p), true) = (p, d.get_seeing() == at as i32) {
                        d.set_large(to_image(p));
                        d.set_large_ready(true);
                    }
                });
            })
        });
        self.pictures.ask(crate::pictures::Job { urls: vec![s.large, s.picture], width: size, height: size, radius: 0.0, whole: true, done });
    }

    // ------------------------------------------------------------ the sheet

    fn fame_open(&mut self, mode: i32, heading: &str, about: &str) {
        self.fames.mode = mode;
        self.fames.number += 1;
        self.fames.goals.clear();
        self.fames.rungs.set_vec(Vec::new());
        self.fame_desk(|d| {
            d.set_mode(mode);
            d.set_heading(heading.into());
            d.set_about(about.into());
            d.set_line("".into());
            d.set_told("".into());
            d.set_button("".into());
            d.set_busy(false);
            d.set_deeper(false);
            d.set_sides(ModelRc::default());
            d.set_lands(ModelRc::default());
            d.set_answers(ModelRc::default());
            d.set_slips(ModelRc::default());
            d.set_visit(d.get_visit() + 1);
            d.set_open(true);
        });
        if mode == SEARCH { self.mate_watch_keyboard() } else { self.keyboard_rest() }
    }

    fn fame_shut(&mut self) {
        self.fames.number += 1;
        self.fame_desk(|d| d.set_open(false));
        self.keyboard_rest();
    }

    fn fame_back(&mut self) {
        if matches!(self.fames.mode, SIDES | WAY) {
            return self.fame_search();
        }
        self.fame_shut();
    }

    fn fame_list(&mut self, list: Vec<(Rung, (Goal, Option<String>))>) {
        let (rungs, goals): (Vec<_>, Vec<_>) = list.into_iter().unzip();
        self.fames.goals = goals;
        self.fames.rungs.set_vec(rungs);
    }

    fn fame_need_rung(&mut self, at: usize) {
        let Some((_, Some(url))) = self.fames.goals.get(at).cloned() else { return };
        let Some(r) = self.fames.rungs.row_data(at).filter(|r| r.state == 0) else { return };
        let (w, h) = if r.someone { (58.0, 58.0) } else { (46.0, 68.0) };
        let (w, h) = (self.pixels(w), self.pixels(h));
        let number = self.fames.number;
        self.ask_picture(vec![url.clone()], w, h, 0.0, move |app, p| {
            let same = app.fames.number == number && app.fames.goals.get(at).is_some_and(|g| g.1.as_ref() == Some(&url));
            if let (Some(p), Some(mut r), true) = (p, app.fames.rungs.row_data(at), same) {
                (r.picture, r.state) = (p, 1);
                app.fames.rungs.set_row_data(at, r);
            }
        });
    }

    fn fame_open_rung(&mut self, at: usize) {
        let Some((goal, _)) = self.fames.goals.get(at).cloned() else { return };
        match goal {
            Goal::Work(t) => {
                self.fame_shut();
                self.open_title(t);
            }
            Goal::Someone(h) if self.fames.mode == SEARCH => self.fame_other(h),
            Goal::Someone(h) => {
                self.fame_shut();
                self.open_person(h.name, h.photo, String::new(), Some(format!("tmdb:{}", h.film)));
            }
            Goal::Nowhere => {}
        }
    }

    fn fame_act(&mut self, what: i32) {
        match what {
            1 => self.fame_follow(),
            2 => self.fame_birthday(),
            3 => self.fame_marathon(),
            4 | 5 => {
                self.fames.aim = if what == 4 { SIDES } else { WAY };
                self.fame_search();
            }
            6 => self.fame_guess(),
            7 => self.fame_lands(),
            _ => self.fame_facts(),
        }
    }

    // ------------------------------------------------------------ following, and the birthday

    fn fan_change(&mut self, who: &Hit, h: &Human, f: impl FnOnce(&mut Fan)) {
        self.diary_change(|d| {
            let at = d.fans.iter().position(|x| x.film == who.film).unwrap_or_else(|| {
                d.fans.push(Fan { film: who.film, ..Default::default() });
                d.fans.len() - 1
            });
            let fan = &mut d.fans[at];
            (fan.name, fan.photo, fan.born) = (who.name.clone(), who.photo.clone(), h.born.clone());
            f(fan);
            d.fans.retain(|f| f.follow || f.birthday);
        });
    }

    fn fame_follow(&mut self) {
        let Some((who, h)) = self.fame_who() else { return };
        let fan = self.diary().fans.into_iter().find(|f| f.film == who.film).unwrap_or_default();
        if fan.follow {
            fan.alarms.iter().for_each(|a| tablet::forget(*a));
            self.fan_change(&who, &h, |f| (f.follow, f.alarms, f.seen, f.looked) = (false, Vec::new(), Vec::new(), String::new()));
            self.toast("أُلغيت المتابعة");
        } else {
            self.fan_change(&who, &h, |f| f.follow = true);
            self.toast(&format!("تتم متابعة {}. يصل تنبيه بكل عمل جديد وفي يوم عرضه.", who.name));
            self.fame_look_for_news(who.film);
        }
        self.fame_state();
    }

    fn fame_birthday(&mut self) {
        let Some((who, h)) = self.fame_who() else { return };
        let id = alarm(&format!("birthday:{}", who.film));
        if self.diary().fans.iter().any(|f| f.film == who.film && f.birthday) {
            tablet::forget(id);
            self.fan_change(&who, &h, |f| (f.birthday, f.birthday_on) = (false, String::new()));
            self.toast("أُلغي التذكير");
        } else {
            let watched = |w: &Work| self.was_watched(&w.title.id);
            let pick = h.works.iter().find(|w| !watched(w)).or(h.works.first()).map(|w| fame::said(w, self.settings.translate).to_string()).unwrap_or_default();
            let Some(day) = h.born.as_deref().and_then(|b| fame::next_birthday(b, &details::today())) else { return };
            if tablet::remind(id, &day, &birthday_words(&who.name, &pick)) {
                self.toast(&format!("سيصل التذكير في {}", arabic::day(&day)));
                self.fan_change(&who, &h, |f| (f.birthday, f.birthday_on, f.pick) = (true, day, pick));
            } else {
                self.toast("تعذّر ضبط التذكير على هذا الجهاز");
            }
        }
        self.fame_state();
    }

    /// Once a day: the birthdays that have passed are set for the next year, and what is new of
    /// those who are followed is looked for.
    fn fame_news(&mut self) {
        let today = details::today();
        for f in self.diary().fans {
            if f.birthday && f.birthday_on < today {
                if let Some(day) = f.born.as_deref().and_then(|b| fame::next_birthday(b, &today)) {
                    if tablet::remind(alarm(&format!("birthday:{}", f.film)), &day, &birthday_words(&f.name, &f.pick)) {
                        self.diary_change(|d| d.fans.iter_mut().filter(|x| x.film == f.film).for_each(|x| x.birthday_on = day.clone()));
                    }
                }
            }
            if f.follow && f.looked != today {
                self.fame_look_for_news(f.film);
            }
        }
    }

    fn fame_look_for_news(&mut self, film: u64) {
        let Some(films) = crate::title::films(self.settings.translate) else { return };
        let net = self.net.clone();
        self.rt.spawn(async move {
            match fame::credits(&net, &films, film).await {
                Ok(list) => on_screen(move |app| app.fame_news_came(film, list)),
                Err(e) => log::info!("no news of someone: {e}"),
            }
        });
    }

    fn fame_news_came(&mut self, film: u64, list: Vec<(Title, Option<String>)>) {
        let Some(f) = self.diary().fans.into_iter().find(|f| f.film == film && f.follow) else { return };
        let today = details::today();
        f.alarms.iter().for_each(|a| tablet::forget(*a));
        let mut alarms = Vec::new();
        // The first look only learns what there is.
        if !f.seen.is_empty() {
            for (t, _) in list.iter().filter(|(t, _)| !f.seen.contains(&t.key())).take(3) {
                tablet::remind(alarm(&format!("new:{film}:{}", t.key())), &today, &format!("عمل جديد لـ«{}»: «{}»", f.name, t.name));
            }
        }
        let mut coming: Vec<(&String, &Title)> = list.iter().filter_map(|(t, d)| Some((d.as_ref().filter(|d| **d > today)?, t))).collect();
        coming.sort_by(|a, b| a.0.cmp(b.0));
        for (day, t) in coming.into_iter().take(6) {
            let id = alarm(&format!("first:{film}:{}", t.key()));
            if tablet::remind(id, day, &format!("يبدأ اليوم عرض «{}»، من أعمال «{}»", t.name, f.name)) {
                alarms.push(id);
            }
        }
        let seen: Vec<String> = list.iter().map(|l| l.0.key()).collect();
        self.diary_change(|d| {
            for x in d.fans.iter_mut().filter(|x| x.film == film) {
                (x.seen, x.alarms, x.looked) = (seen.clone(), alarms.clone(), today.clone());
            }
        });
    }

    // ------------------------------------------------------------ a marathon

    fn fame_marathon(&mut self) {
        let Some((who, h)) = self.fame_who() else { return };
        let list: Vec<Work> = fame::marathon(&h, &|w| self.was_watched(&w.title.id)).into_iter().cloned().collect();
        self.fame_open(MARATHON, &format!("ماراثون {}", who.name), "أفضل ما لم يُشاهَد بعد، من الأقدم إلى الأحدث");
        if list.is_empty() {
            self.fame_desk(|d| d.set_line("لا يوجد ما يكفي لماراثون.".into()));
            return;
        }
        let lines: Vec<_> = list.iter().enumerate().map(|(i, w)| self.fame_rung_of(w, (i + 1).to_string())).collect();
        self.fames.marathon = list.into_iter().map(|w| w.title).collect();
        self.fame_list(lines);
        self.fame_desk(|d| d.set_button(format!("إضافة الكل إلى المكتبة · {}", self.fames.marathon.len()).into()));
    }

    fn fame_press(&mut self) {
        match self.fames.mode {
            MARATHON => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
                // They are kept in the order they are watched in: the first one stands first.
                for (i, t) in self.fames.marathon.clone().iter().rev().enumerate() {
                    if !library::has(&self.me.library, t) {
                        library::add(&mut self.me.library, t, now + i as i64);
                    }
                }
                self.save_me();
                self.show_library();
                self.send_library();
                self.fame_desk(|d| d.set_button("".into()));
                self.toast(&format!("في المكتبة الآن {}", counted(self.fames.marathon.len(), COUNT_WORKS)));
            }
            GUESS if self.fames.round >= self.fames.scenes.len().min(ROUNDS) => self.fame_guess(),
            GUESS => self.fame_scene(),
            _ => {}
        }
    }

    // ------------------------------------------------------------ someone else

    fn fame_search(&mut self) {
        let (heading, about) = if self.fames.aim == SIDES { ("مقارنة ممثلين", "يُكتب اسم من تُراد المقارنة به") } else { ("الدرجات الست", "يُختار ممثل آخر، فيظهر أقصر طريق بينهما عبر الأعمال المشتركة") };
        self.fame_open(SEARCH, heading, about);
        self.fame_desk(|d| d.set_text("".into()));
        // Before anything is written, those often worked with are at hand.
        self.fame_near();
    }

    fn fame_near(&mut self) {
        let Some((_, h)) = self.fame_who() else { return };
        let near: Vec<_> = h
            .friends
            .iter()
            .filter_map(|f| {
                let hit = Hit { film: mawj_core::films::own_number(&f.id)?, name: self.said_name(&f.name), photo: f.photo.clone(), known: String::new() };
                Some((Rung { number: "".into(), name: hit.name.as_str().into(), side: counted(f.works, ["عمل مشترك واحد", "عملان مشتركان", "أعمال مشتركة", "عملاً مشتركاً", "عمل مشترك"]).into(), picture: Image::default(), state: 0, someone: true }, (Goal::Someone(hit.clone()), hit.photo)))
            })
            .collect();
        self.fame_list(near);
    }

    fn fame_look(&mut self, text: String) {
        if self.fames.mode != SEARCH {
            return;
        }
        self.fames.number += 1;
        let number = self.fames.number;
        if text.trim().chars().count() < 2 {
            self.fame_desk(|d| d.set_line("".into()));
            return self.fame_near();
        }
        // It is asked for when the hand rests, not with every letter.
        self.fames.writing.start(TimerMode::SingleShot, Duration::from_millis(380), move || {
            crate::with_app(|app| {
                let Some(films) = crate::title::films(app.settings.translate) else { return };
                let (net, text) = (app.net.clone(), text.clone());
                app.rt.spawn(async move {
                    let got = fame::look(&net, &films, &text).await;
                    on_screen(move |app| {
                        if app.fames.number == number {
                            app.fame_found(got);
                        }
                    });
                });
            })
        });
    }

    fn fame_found(&mut self, got: Result<Vec<Hit>, String>) {
        let own = self.person_now().and_then(|h| h.film);
        let line = match &got {
            Err(_) => "تعذّر البحث الآن. تُرجى المحاولة لاحقاً.",
            Ok(l) if l.iter().all(|h| Some(h.film) == own) => "لا نتائج لهذا الاسم.",
            _ => "",
        };
        let list = got.unwrap_or_default().into_iter().filter(|h| Some(h.film) != own).map(|h| (Rung { number: "".into(), name: h.name.as_str().into(), side: h.known.as_str().into(), picture: Image::default(), state: 0, someone: true }, (Goal::Someone(h.clone()), h.photo))).collect();
        self.fame_list(list);
        self.fame_desk(|d| d.set_line(line.into()));
    }

    /// The other one is chosen: their career is fetched, then what was asked for is laid out.
    fn fame_other(&mut self, other: Hit) {
        let (Some((who, h)), Some(films)) = (self.fame_who(), crate::title::films(self.settings.translate)) else { return };
        let aim = self.fames.aim;
        self.fame_open(aim, if aim == SIDES { "مقارنة ممثلين" } else { "الدرجات الست" }, &format!("\u{200f}{}  ·  {}", who.name, other.name));
        let number = self.fames.number;
        self.fame_desk(|d| {
            d.set_deeper(true);
            d.set_busy(true);
        });
        if aim == SIDES {
            for (first, x) in [(true, who.clone()), (false, other.clone())] {
                let face = Rung { name: x.name.as_str().into(), ..Default::default() };
                self.fame_desk(|d| if first { d.set_one(face) } else { d.set_other(face) });
                let size = self.pixels(92.0);
                self.ask_picture(x.photo.into_iter().collect(), size, size, size as f32 / 2.0, move |app, p| {
                    if let (Some(p), true) = (p, app.fames.number == number) {
                        app.fame_desk(|d| {
                            let mut r = if first { d.get_one() } else { d.get_other() };
                            (r.picture, r.state) = (p, 1);
                            if first { d.set_one(r) } else { d.set_other(r) }
                        });
                    }
                });
            }
        }
        let net = self.net.clone();
        self.rt.spawn(async move {
            let got = person::career(&net, &films, &other.name, Some(&format!("tmdb:{}", other.film))).await;
            let way = match &got {
                Ok(o) if aim == WAY => fame::way(&net, &films, &who, &h.works, &other, &o.works).await,
                _ => Vec::new(),
            };
            on_screen(move |app| {
                if app.fames.number == number {
                    app.fame_desk(|d| d.set_busy(false));
                    match got {
                        Err(_) => {
                            app.fame_desk(|d| d.set_line("تعذّر جمع الأعمال الآن. تُرجى المحاولة لاحقاً.".into()));
                        }
                        Ok(o) if aim == SIDES => app.fame_sides(&h, &o),
                        Ok(_) => app.fame_way(way),
                    }
                }
            });
        });
    }

    fn fame_sides(&mut self, a: &Human, b: &Human) {
        let rows = compare(a, b, self.settings.translate);
        let both: Vec<Work> = fame::shared(&a.works, &b.works).into_iter().cloned().collect();
        let list = both.iter().take(12).map(|w| self.fame_rung_of(w, String::new())).collect();
        self.fame_list(list);
        let told = if both.is_empty() { "لم يجتمعا في أي عمل".to_string() } else { format!("يجمعهما {}", counted(both.len(), COUNT_WORKS)) };
        self.fame_desk(|d| {
            d.set_sides(model(rows));
            d.set_told(told.into());
        });
    }

    fn fame_way(&mut self, way: Vec<Stop>) {
        if way.is_empty() {
            self.fame_desk(|d| {
                d.set_told("الطريق أبعد من درجتين".into());
                d.set_line("لا يوجد من يجمعهما في أشهر أعمالهما. يمكن تجربة ممثل آخر.".into());
            });
            return;
        }
        let degrees = way.iter().filter(|s| matches!(s, Stop::Shared(_))).count();
        let own = self.person_now().and_then(|h| h.film);
        let list = way
            .iter()
            .map(|s| match s {
                Stop::Someone(h) => {
                    let goal = if Some(h.film) == own { Goal::Nowhere } else { Goal::Someone(h.clone()) };
                    (Rung { number: "".into(), name: self.said_name(&h.name).into(), side: "".into(), picture: Image::default(), state: 0, someone: true }, (goal, h.photo.clone()))
                }
                Stop::Shared(w) => self.fame_rung_of(w, String::new()),
            })
            .collect();
        self.fame_list(list);
        self.fame_desk(|d| d.set_told(if degrees == 1 { "درجة واحدة فقط" } else { "درجتان فقط" }.into()));
    }

    // ------------------------------------------------------------ a scene to guess

    fn fame_guess(&mut self) {
        let Some((who, h)) = self.fame_who() else { return };
        let mut scenes: Vec<Title> = h.works.iter().filter(|w| w.title.background.is_some() && w.episodes != 1).take(30).map(|w| Title { name: fame::said(w, self.settings.translate).to_string(), ..w.title.clone() }).collect();
        shuffle(&mut scenes, seed());
        (self.fames.scenes, self.fames.round, self.fames.right) = (scenes, 0, 0);
        self.fame_open(GUESS, "من أي عمل هذه اللقطة؟", &format!("من أعمال {}", who.name));
        self.fame_scene();
    }

    /// The next scene, or how it went when there are no more.
    fn fame_scene(&mut self) {
        let rounds = self.fames.scenes.len().min(ROUNDS);
        let (round, right) = (self.fames.round, self.fames.right);
        if round >= rounds {
            let word = if right == rounds { "إجابات كاملة" } else if right * 2 >= rounds { "نتيجة جيدة" } else { "جولة أخرى قد تكون أفضل" };
            self.fame_desk(|d| {
                d.set_answers(ModelRc::default());
                d.set_told(format!("النتيجة: {right} من {rounds}").into());
                d.set_line(word.into());
                d.set_button("جولة جديدة".into());
            });
            return;
        }
        let Some(answer) = self.fames.scenes.get(round).cloned() else { return };
        let mut others: Vec<Title> = self.fames.scenes.iter().filter(|t| t.name != answer.name).cloned().collect();
        shuffle(&mut others, seed());
        others.truncate(2);
        others.push(answer.clone());
        shuffle(&mut others, seed() ^ 0x5bd1);
        let said = |t: &Title| t.year.as_ref().map_or(t.name.clone(), |y| format!("\u{200f}{}  ({y})", t.name));
        let answers: Vec<Answer> = others.iter().map(|t| Answer { text: said(t).into(), state: 0 }).collect();
        self.fames.choices = others;
        self.fame_desk(|d| {
            d.set_scene_ready(false);
            d.set_told(format!("اللقطة {} من {rounds}", round + 1).into());
            d.set_line("".into());
            d.set_button("".into());
            d.set_answers(model(answers));
        });
        let number = self.fames.number;
        let w = self.pixels(672.0).min(1280);
        self.ask_picture(answer.background.into_iter().collect(), w, w * 9 / 16, 0.0, move |app, p| {
            if let (Some(p), true) = (p, app.fames.number == number && app.fames.round == round) {
                app.fame_desk(|d| {
                    d.set_scene(p);
                    d.set_scene_ready(true);
                });
            }
        });
    }

    fn fame_answer(&mut self, at: usize) {
        let Some(answer) = self.fames.scenes.get(self.fames.round).cloned() else { return };
        let rounds = self.fames.scenes.len().min(ROUNDS);
        let right = self.fames.choices.get(at).is_some_and(|t| t.key() == answer.key());
        self.fames.right += usize::from(right);
        self.fames.round += 1;
        let last = self.fames.round >= rounds;
        let choices = self.fames.choices.clone();
        self.fame_desk(|d| {
            let all: Vec<Answer> = d.get_answers().iter().enumerate().map(|(i, a)| Answer { state: if choices.get(i).is_some_and(|t| t.key() == answer.key()) { 1 } else if i == at { 2 } else { 3 }, ..a }).collect();
            d.set_answers(model(all));
            d.set_told(if right { "إجابة صحيحة" } else { "الإجابة الصحيحة بالأخضر" }.into());
            d.set_button(if last { "النتيجة" } else { "التالية" }.into());
        });
        if last {
            // The next press tells how it went; the one after it begins anew.
            self.fames.scenes.truncate(rounds);
        }
    }

    // ------------------------------------------------------------ the lands, and quick facts

    fn fame_lands(&mut self) {
        let (Some((who, h)), Some(films)) = (self.fame_who(), crate::title::films(self.settings.translate)) else { return };
        self.fame_open(LANDS, "المسيرة حول العالم", &who.name);
        self.fame_desk(|d| d.set_busy(true));
        let (net, number) = (self.net.clone(), self.fames.number);
        self.rt.spawn(async move {
            let lands = fame::lands(&net, &films, &h.works).await;
            on_screen(move |app| {
                if app.fames.number != number {
                    return;
                }
                let most = lands.first().map_or(1, |l| l.1).max(1) as f32;
                let told = match lands.len() {
                    0 => String::new(),
                    n => format!("صُنعت أشهر الأعمال في {}", counted(n, ["دولة واحدة", "دولتين", "دول", "دولة", "دولة"])),
                };
                app.fame_desk(|d| {
                    d.set_busy(false);
                    d.set_line(if lands.is_empty() { "لا تتوفر بيانات الدول الآن." } else { "" }.into());
                    d.set_told(told.into());
                    d.set_lands(model(lands.iter().map(|l| Land { name: l.0.as_str().into(), count: l.1.to_string().into(), part: l.1 as f32 / most }).collect()));
                });
            });
        });
    }

    fn fame_facts(&mut self) {
        let Some((who, h)) = self.fame_who() else { return };
        let born = h.born.as_ref().map(|b| format!(" (مواليد {b})")).unwrap_or_default();
        let ask = format!("اذكر ثماني حقائق موثوقة وممتعة عن {}{born}: البدايات، وأدوار غيّرت المسيرة، ومواقف من التصوير، ومهارات أو اهتمامات معروفة. كل حقيقة في سطر مستقل بلا ترقيم. لا إشاعات ولا تفاصيل من الحياة الخاصة غير المعلنة. اكتب بالعربية الفصحى، بلا تنسيق Markdown ولا رموز نجمية ولا مقدمة.", h.name);
        self.ask_slips("حقائق سريعة", &who.name, ask, "أنت خبير بالأفلام والمسلسلات. لا تذكر إلا ما تثق بصحته.", format!("asked:1:person:{}", who.film), true);
    }

    /// Asks the companion and lays its lines out as slips, once a month for the same question.
    pub fn ask_slips(&mut self, heading: &str, about: &str, ask: String, manner: &'static str, key: String, search: bool) {
        self.fame_open(FACTS, heading, about);
        let slip = |head: &str, text: &str, acts: &[&str]| Slip { head: head.into(), side: "".into(), text: text.into(), arabic: true, acts: model(acts.iter().map(|a| SharedString::from(*a)).collect()) };
        let Some(secret) = self.said.secret() else {
            let s = slip("يلزم مفتاح Gemini", "هذا القسم يعمل بمفتاح Gemini، وهو مجاني من Google، ويُضاف مرة واحدة ويبقى على هذا الجهاز.", &["إضافة المفتاح"]);
            self.fame_desk(|d| d.set_slips(model(vec![s])));
            return;
        };
        self.fame_desk(|d| d.set_busy(true));
        let (net, disk, number) = (self.net.clone(), self.pages_disk.clone(), self.fames.number);
        self.rt.spawn(async move {
            let got = match disk.get_newer(&key, MONTH).and_then(|b| String::from_utf8(b).ok()) {
                Some(t) => Ok(t),
                None => {
                    let q = Question { manner, before: &[], ask: &ask, picture: None, search, json: false };
                    let got = mate::ask(&net, &crate::said::server(), &secret, &q).await;
                    if let Some(t) = got.as_ref().ok().filter(|t| t.chars().count() > 60) {
                        disk.put(&key, t.as_bytes());
                    }
                    got
                }
            };
            on_screen(move |app| {
                if app.fames.number != number {
                    return;
                }
                app.fame_desk(|d| {
                    d.set_busy(false);
                    match got {
                        Ok(t) => {
                            let lines = t.lines().map(|l| l.trim().trim_start_matches(['•', '-', '*', ' ']).trim()).filter(|l| !l.is_empty()).map(|l| slip("", l, &[])).collect();
                            d.set_slips(model(lines));
                            d.set_line("المصدر: Gemini، وقد لا تكون كل المعلومات دقيقة.".into());
                        }
                        Err(e) => d.set_line(crate::mate::says(&e).into()),
                    }
                });
            });
        });
    }

    /// The chips of the years: how many works there are of each, and how old someone was.
    pub fn fame_year_chips(&self, h: &Human) {
        let born: Option<i32> = h.born.as_deref().and_then(|b| b.get(..4)?.parse().ok());
        let died: Option<i32> = h.died.as_deref().and_then(|b| b.get(..4)?.parse().ok());
        let mut years: std::collections::BTreeMap<i32, usize> = Default::default();
        for y in h.works.iter().filter_map(|w| w.title.year.as_deref()?.get(..4)?.parse().ok()) {
            *years.entry(y).or_default() += 1;
        }
        // Laid out from left to right, so the first comes last.
        let mut chips: Vec<Chip> = years
            .iter()
            .map(|(y, n)| {
                let old = born.map(|b| y - b).filter(|a| *a > 0 && died.is_none_or(|d| *y <= d)).map(|a| format!("  ·  بعمر {a}")).unwrap_or_default();
                Chip { label: format!("\u{200f}{y}  ·  {}{old}", counted(*n, COUNT_WORKS)).into(), id: *y }
            })
            .collect();
        chips.push(Chip { label: "كل السنوات".into(), id: 0 });
        self.fame_desk(|d| d.set_years(model(chips)));
    }

    pub fn fame_filters(&self, floor: i32, year: i32) {
        self.fame_desk(|d| {
            d.set_floor(floor);
            d.set_year(year);
        });
    }
}

fn birthday_words(name: &str, pick: &str) -> String {
    if pick.is_empty() { format!("اليوم عيد ميلاد «{name}»") } else { format!("اليوم عيد ميلاد «{name}». اقتراح لهذه الليلة: «{pick}»") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_side_by_side() {
        let w = |kind: &str, name: &str, year: &str, rating: &str| Work { title: Title { kind: kind.into(), name: name.into(), year: Some(year.into()), rating: Some(rating.into()), ..Default::default() }, fame: 100, film: Some(1), ..Default::default() };
        let a = Human { works: vec![w("movie", "A", "1990", "8.0"), w("series", "B", "2020", "6.0")], ..Default::default() };
        let b = Human { works: vec![w("movie", "C", "2010", "7.0")], ..Default::default() };
        let c = compare(&a, &b, true);
        assert_eq!(c.iter().map(|v| v.ahead).collect::<Vec<_>>(), [1, 0, 1, 0, 1, 1]);
        assert_eq!((c[5].a.as_str(), c[5].b.as_str(), c[3].a.as_str()), ("1990 – 2020", "2010", "★ 7.0"));
    }

    #[test]
    fn shuffles_all() {
        let mut l: Vec<u32> = (0..20).collect();
        shuffle(&mut l, 99);
        assert_ne!(l, (0..20).collect::<Vec<_>>());
        l.sort_unstable();
        assert_eq!(l, (0..20).collect::<Vec<_>>());
    }
}
