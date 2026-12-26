//! The profiles of a household: changing one, the profile of the children, and four figures that open.

use crate::halls::card;
use crate::mine::{local, now};
use crate::{later, on_screen, tablet, App, Chip, Dress, HallCard, Kids as Isle, Pad};
use mawj_core::account::{Look, Profile, Trouble, PROFILES};
use mawj_core::family::{self, for_kids, Family, Kids};
use mawj_core::isles::Source;
use mawj_core::model::Title;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

/// The colours of the ring, as the page draws them.
const RINGS: [&str; 8] = ["#D6B36A", "#E0B48A", "#E08A74", "#6FA8C3", "#6FC3A5", "#E6EBF0", "#8E6FC3", "#1E88E5"];
const EXTRA: u32 = 30;

/// Why four figures are asked for.
#[derive(Clone)]
enum Ask {
    Open(Title),
    Leave,
    Desk,
    Extra,
    /// A new code for the children's profile, then the same again.
    New(String),
    Again(String, String),
    KidsOff(String),
    /// The code of a profile itself.
    Pin(i32),
    PinAgain(i32, String),
    PinOff(i32),
    Edit(Profile),
}

#[derive(Default)]
pub struct Household {
    pub all: Family,
    ask: Option<Ask>,
    // ---- the island
    shelf: usize,
    lists: Vec<Source>,
    page: u32,
    more: bool,
    works: Vec<Title>,
    cards: Rc<VecModel<HallCard>>,
    turn: u64,
    /// What is known of the ages; nothing inside means it has no mark.
    ages: HashMap<String, Option<String>>,
    ours: HashSet<String>,
    tick: Option<Instant>,
    kept: Option<Instant>,
    // ---- a profile being changed
    who: Option<i32>,
    look: Look,
    /// Its picture is a file of this tablet: a new one, or the one it had.
    file: Option<std::path::PathBuf>,
    kind: i32,
    pictures: Vec<(Option<String>, String)>,
    faces: Rc<VecModel<HallCard>>,
    gather: u64,
    /// The code for a new profile of a child, until the profile has a number.
    waits: Option<String>,
}

pub fn wire(ui: &crate::MainWindow, app: &mut App) {
    app.home.all = Family::load(&app.dir);
    let k = ui.global::<Isle>();
    k.set_cards(app.home.cards.clone().into());
    // Laid out from left to right, so the first is given last.
    let shelves: Vec<Chip> = family::shelves().iter().enumerate().rev().map(|(i, s)| Chip { id: i as i32, label: s.0.into() }).collect();
    k.set_shelves(ModelRc::new(VecModel::from(shelves)));
    k.on_pick(|i| later(move |app| app.island_pick(i as usize)));
    k.on_need(|i| later(move |app| app.island_need(i as usize)));
    k.on_open(|i| {
        later(move |app| {
            if let Some(t) = app.home.works.get(i as usize).cloned() {
                app.open_title(t);
            }
        })
    });
    k.on_more(|| later(|app| app.island_more()));
    k.on_grown_up(|| later(|app| app.pad(Ask::Desk)));
    k.on_extra(|| later(|app| app.pad(Ask::Extra)));
    k.on_rest(|| {
        later(|app| {
            app.isle(|k| k.set_over(false));
            if app.ui.upgrade().is_some_and(|ui| ui.get_layer() == 5) {
                app.leave_film();
            }
        })
    });
    k.on_set_limit(|m| {
        later(move |app| {
            app.kids_change(|k| k.limit = m as u32);
            app.kids_said();
        })
    });
    k.on_turn_off(|| {
        later(|app| {
            let who = app.who();
            app.kids_off(&who);
        })
    });
    k.on_close_desk(|| later(|app| {
        app.isle(|k| k.set_desk(false));
    }));
    let p = ui.global::<Pad>();
    p.on_typed(|w| later(move |app| app.pad_typed(&w)));
    p.on_back(|| later(|app| app.pad_shut()));
    p.on_touch_finger(|| later(|app| app.pad_finger()));
    let d = ui.global::<Dress>();
    d.set_pictures(app.home.faces.clone().into());
    d.on_back(|| later(|app| {
        app.dress(|d| d.set_open(false));
    }));
    d.on_pick_color(|i| {
        later(move |app| {
            app.home.look.color = RINGS[(i as usize).min(RINGS.len() - 1)].into();
            app.dress(|d| d.set_color(i));
        })
    });
    d.on_pick_kind(|k| later(move |app| app.dress_kind(k)));
    d.on_need(|i| later(move |app| app.dress_need(i as usize)));
    d.on_pick_picture(|i| later(move |app| app.dress_picture(i as usize)));
    d.on_search(|w| later(move |app| app.dress_faces(w.to_string())));
    d.on_flip(|i| later(move |app| app.dress_flip(i)));
    d.on_save(|n| later(move |app| app.dress_save(&n)));
    d.on_drop(|| later(|app| app.dress_drop()));
    ui.on_people_tool(|i| {
        later(move |app| match i {
            0 => {
                if let Some(ui) = app.ui.upgrade() {
                    ui.set_people_editing(!ui.get_people_editing());
                }
            }
            1 => app.dress_open(None),
            _ => app.people_finger(),
        })
    });
}

/// The day it is here, whatever it is elsewhere.
pub fn today_here() -> String {
    let l = local(now());
    format!("{:04}-{:02}-{:02}", l.year, l.month, l.day)
}

fn nearest(hex: &str) -> i32 {
    let read = |h: &str| u32::from_str_radix(h.trim_start_matches('#'), 16).unwrap_or(0x1e88e5);
    let at = read(hex);
    let far = |o: u32| [16, 8, 0].iter().map(|s| (((at >> s) & 255) as i32 - ((o >> s) & 255) as i32).pow(2)).sum::<i32>();
    RINGS.iter().enumerate().min_by_key(|(_, r)| far(read(r))).map_or(0, |r| r.0 as i32)
}

impl App {
    fn isle<T>(&self, f: impl FnOnce(Isle) -> T) -> Option<T> {
        self.ui.upgrade().map(|ui| f(ui.global::<Isle>()))
    }

    fn dress<T>(&self, f: impl FnOnce(Dress) -> T) -> Option<T> {
        self.ui.upgrade().map(|ui| f(ui.global::<Dress>()))
    }

    pub fn home_save(&self) {
        let (all, dir) = (self.home.all.clone(), self.dir.clone());
        self.rt.spawn_blocking(move || {
            if let Err(e) = all.save(&dir) {
                log::error!("family: {e}");
            }
        });
    }

    pub fn room_change(&mut self, who: &str, f: impl FnOnce(&mut family::Room)) {
        f(self.home.all.room(who));
        self.home_save();
    }

    // ------------------------------------------------------------ four figures

    fn pad(&mut self, ask: Ask) {
        let (title, about) = match &ask {
            Ask::Open(_) => ("هذا العمل ليس للأطفال", "يُفتح برمز وليّ الأمر"),
            Ask::Leave => ("الخروج من ملف الأطفال", "رمز وليّ الأمر"),
            Ask::Desk => ("ملف الأطفال", "رمز وليّ الأمر"),
            Ask::Extra => ("نصف ساعة إضافية", "رمز وليّ الأمر"),
            Ask::New(_) => ("رمز وليّ الأمر", "أربعة أرقام لا يعرفها الصغار. به يُفتح غير المناسب ويُضاف الوقت ويُوقف الملف."),
            Ask::Again(..) | Ask::PinAgain(..) => ("الرمز مرة أخرى", "للتأكد من كتابته"),
            Ask::KidsOff(_) => ("إيقاف ملف الأطفال", "رمز وليّ الأمر"),
            Ask::Pin(_) => ("رمز جديد للملف", "أربعة أرقام تُطلب عند فتحه على كل جهاز"),
            Ask::PinOff(_) => ("إزالة رمز الملف", "الرمز الحالي"),
            Ask::Edit(_) => ("الملف مقفل", "رمزه الحالي"),
        };
        let Some(ui) = self.ui.upgrade() else { return };
        let p = ui.global::<Pad>();
        p.set_title(title.into());
        p.set_about(about.into());
        p.set_note("".into());
        p.set_pin("".into());
        p.set_finger(matches!(&ask, Ask::Edit(e) if self.finger_opens(e.profile_index)));
        p.set_open(true);
        self.home.ask = Some(ask);
    }

    fn pad_shut(&mut self) {
        self.home.ask = None;
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<Pad>().set_open(false);
            ui.global::<Pad>().set_pin("".into());
        }
    }

    fn pad_no(&self, why: &str) {
        self.sound(crate::touches::WRONG);
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<Pad>().set_note(why.into());
            ui.global::<Pad>().set_pin("".into());
        }
    }

    fn pad_typed(&mut self, pin: &str) {
        let Some(ask) = self.home.ask.clone() else { return };
        let who = self.who();
        let grown = |app: &App, who: &str| app.home.all.kids(who).is_some_and(|k| k.opens(pin));
        match ask {
            Ask::New(w) => self.pad(Ask::Again(w, pin.into())),
            Ask::Pin(n) => self.pad(Ask::PinAgain(n, pin.into())),
            Ask::Again(w, first) if first != pin => {
                self.pad(Ask::New(w));
                self.pad_no("لم يتطابق الرمزان، ويُكتب من جديد");
            }
            Ask::PinAgain(n, first) if first != pin => {
                self.pad(Ask::Pin(n));
                self.pad_no("لم يتطابق الرمزان، ويُكتب من جديد");
            }
            Ask::Again(w, _) => {
                self.pad_shut();
                if w.is_empty() {
                    // The profile has no number yet.
                    self.home.waits = Some(pin.into());
                } else {
                    self.room_change(&w, |r| r.kids = Some(Kids::new(pin)));
                    self.kids_sync();
                    if w == who {
                        if let Some(ui) = self.ui.upgrade().filter(|ui| !ui.global::<Dress>().get_open()) {
                            ui.set_layer(0);
                            self.home_doors_shut();
                            self.mine_close();
                        }
                    }
                }
                self.dress(|d| d.set_kids(true));
                self.toast("ملف الأطفال يعمل");
            }
            Ask::PinAgain(n, _) => self.pin_send(n, Some(pin.into()), None),
            Ask::PinOff(n) => self.pin_send(n, None, Some(pin.into())),
            Ask::Edit(p) => self.pin_try(p, pin.into()),
            Ask::KidsOff(w) => {
                if !grown(self, &w) {
                    return self.pad_no("الرمز غير صحيح");
                }
                self.pad_shut();
                self.room_change(&w, |r| r.kids = None);
                self.dress(|d| d.set_kids(false));
                self.kids_sync();
            }
            _ if !grown(self, &who) => self.pad_no("الرمز غير صحيح"),
            Ask::Open(t) => {
                self.pad_shut();
                self.kids_change(|k| k.opened.push(t.id.clone()));
                self.open_title(t);
            }
            Ask::Leave => {
                self.pad_shut();
                self.kids_leave();
            }
            Ask::Desk => {
                self.pad_shut();
                self.kids_said();
                self.isle(|k| k.set_desk(true));
            }
            Ask::Extra => {
                self.pad_shut();
                self.kids_change(|k| k.more(&today_here(), EXTRA));
                self.kids_said();
                self.isle(|k| k.set_over(false));
                self.film_send(mawj_player::Command::Pause(false));
            }
        }
    }

    fn pad_finger(&mut self) {
        let Some(Ask::Edit(p)) = self.home.ask.clone() else { return };
        self.finger(&p.name.clone(), move |app| {
            app.pad_shut();
            app.dress_open(Some(p));
        });
    }

    /// The code of a profile is the account's to know.
    fn pin_try(&mut self, p: Profile, pin: String) {
        let account = self.account.clone();
        self.rt.spawn(async move {
            let got = account.check_pin(p.profile_index, &pin).await;
            on_screen(move |app| match got {
                Ok((true, _)) => {
                    app.pad_shut();
                    app.dress_open(Some(p));
                }
                Ok((false, wait)) if wait > 0 => app.pad_no(&format!("محاولات كثيرة. تُتاح المحاولة بعد {wait} ثانية.")),
                Ok(_) => app.pad_no("الرمز غير صحيح"),
                Err(_) => app.pad_no("تعذّر الوصول إلى خدمة الحساب"),
            });
        });
    }

    fn pin_send(&mut self, n: i32, new: Option<String>, old: Option<String>) {
        let account = self.account.clone();
        self.rt.spawn(async move {
            let on = new.is_some();
            // A wrong code must not count as a removal.
            let right = match &old {
                Some(o) => account.check_pin(n, o).await.map(|r| r.0),
                None => Ok(true),
            };
            let got = match right {
                Ok(true) => account.set_pin(n, new.as_deref(), old.as_deref()).await.map(|_| true),
                other => other,
            };
            on_screen(move |app| match got {
                Ok(true) => {
                    app.pad_shut();
                    app.dress(|d| d.set_locked(on));
                    if !on {
                        app.room_change(&n.to_string(), |r| r.finger = false);
                        app.dress(|d| d.set_finger(false));
                    }
                    if let Some(p) = app.me.profile.as_mut().filter(|p| p.profile_index == n) {
                        p.pin_enabled = on;
                        app.save_me();
                    }
                    app.toast(if on { "للملف رمز الآن" } else { "أُزيل رمز الملف" });
                    app.people_again();
                }
                Ok(false) => app.pad_no("الرمز غير صحيح"),
                Err(Trouble::SignedOut) => {
                    app.pad_shut();
                    app.toast("انتهت الجلسة. يُرجى تسجيل الدخول من جديد.");
                }
                Err(_) => app.pad_no("تعذّر الحفظ. يُرجى التحقق من الاتصال."),
            });
        });
    }

    // ------------------------------------------------------------ by finger

    pub fn finger_opens(&self, n: i32) -> bool {
        self.home.all.rooms.get(&n.to_string()).is_some_and(|r| r.finger) && tablet::has_finger()
    }

    /// `then` runs only when the tablet knows the finger.
    pub fn finger(&mut self, name: &str, then: impl FnOnce(&mut App) + 'static) {
        if !tablet::ask_finger(&format!("فتح ملف {name}")) {
            return self.toast("لا تعمل البصمة على هذا الجهاز الآن");
        }
        let mut then = Some(then);
        self.finger_wait.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(200), move || {
            let Some(yes) = tablet::finger_said() else { return };
            let then = then.take();
            crate::with_app(|app| {
                app.finger_wait.stop();
                if let (true, Some(then)) = (yes, then) {
                    then(app);
                }
            });
        });
    }

    // ------------------------------------------------------------ the children

    pub fn kids_on(&self) -> bool {
        self.home.all.kids(&self.who()).is_some()
    }

    fn kids_change(&mut self, f: impl FnOnce(&mut Kids)) {
        let who = self.who();
        if let Some(k) = self.home.all.room(&who).kids.as_mut() {
            f(k);
        }
        self.home_save();
    }

    /// Another profile was entered, or this one became the children's, or is so no more.
    pub fn kids_sync(&mut self) {
        let on = self.kids_on();
        let was = self.isle(|k| k.get_on()).unwrap_or(false);
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<crate::Options>().set_simple(on);
        }
        self.isle(|k| {
            k.set_on(on);
            k.set_desk(false);
            k.set_over(false);
        });
        self.kids_said();
        if on {
            if let Some(ui) = self.ui.upgrade().filter(|ui| !matches!(ui.get_tab(), 0 | 3 | 4)) {
                ui.set_tab(0);
            }
            if self.home.works.is_empty() || !was {
                self.island_pick(0);
            }
        }
    }

    fn kids_said(&self) {
        let k = self.home.all.kids(&self.who());
        let left = k.and_then(|k| k.left(&today_here())).map(|s| {
            let m = s.div_ceil(60) as usize;
            if m == 0 { "انتهى وقت اليوم".to_string() } else { format!("يتبقى {} اليوم", crate::person::counted(m, ["دقيقة واحدة", "دقيقتان", "دقائق", "دقيقة", "دقيقة"])) }
        });
        self.isle(|g| {
            g.set_left(left.unwrap_or_default().into());
            g.set_limit(k.map_or(0, |k| k.limit as i32));
        });
    }

    /// The door of «حسابي», and the switch of the page of a profile.
    pub fn kids_door(&mut self) {
        let who = self.who();
        if self.kids_on() { self.pad(Ask::Desk) } else { self.pad(Ask::New(who)) }
    }

    fn kids_off(&mut self, who: &str) {
        // From its own page the code was given a moment ago.
        self.room_change(who, |r| r.kids = None);
        self.kids_sync();
        self.load(crate::HOME, false);
        self.toast("أُوقف ملف الأطفال");
    }

    pub fn kids_way_out(&mut self) {
        self.pad(Ask::Leave);
    }

    fn kids_leave(&mut self) {
        if self.account.signed_in_now() { self.show_people() } else { self.kids_off(&self.who()) }
    }

    /// Whether a work may be opened now. Otherwise its age is asked for, or a grown-up is.
    pub fn kids_allow(&mut self, t: &Title) -> bool {
        let Some(k) = self.home.all.kids(&self.who()) else { return true };
        if k.opened.contains(&t.id) {
            return true;
        }
        match self.home.ages.get(&t.id) {
            Some(Some(age)) if for_kids(age) => true,
            // What the island itself offers may have no mark at all.
            Some(None) if self.home.ours.contains(&t.id) => true,
            Some(_) => {
                self.pad(Ask::Open(t.clone()));
                false
            }
            None => {
                let Some(f) = crate::title::films(self.settings.translate) else {
                    self.home.ages.insert(t.id.clone(), None);
                    return self.kids_allow(t);
                };
                let (net, disk, t) = (self.net.clone(), self.pages_disk.clone(), t.clone());
                self.rt.spawn(async move {
                    let got = f.work(&net, &disk, &t.id, t.kind != "movie").await;
                    on_screen(move |app| match got {
                        Ok(w) => {
                            app.home.ages.insert(t.id.clone(), w.age);
                            app.open_title(t);
                        }
                        Err(_) => app.pad(Ask::Open(t)),
                    });
                });
                false
            }
        }
    }

    /// The page of a work has come, and it may tell an age that nobody else knew.
    pub fn kids_page(&mut self) {
        let Some(k) = self.home.all.kids(&self.who()) else { return };
        let Some(d) = self.title.details.as_ref() else { return };
        let (t, age) = (d.title.clone(), d.age.clone());
        let known = matches!(self.home.ages.get(&t.id), Some(Some(_)));
        if let Some(age) = age.filter(|a| !known && !for_kids(a) && !k.opened.contains(&t.id)) {
            self.home.ages.insert(t.id.clone(), Some(age));
            self.title_back();
            self.pad(Ask::Open(t));
        }
    }

    /// Told of the film again and again: counts the time of the children, and ends it.
    pub fn kids_tick(&mut self) {
        let last = self.home.tick.take();
        if !self.kids_on() {
            return;
        }
        let n = &self.cinema.news;
        if !n.loaded || n.paused || n.ended {
            return;
        }
        let at = Instant::now();
        let Some(gone) = last.map(|l| at - l).filter(|g| g.as_secs() < 20) else {
            self.home.tick = Some(at);
            return self.kids_check();
        };
        if gone.as_secs() < 1 {
            self.home.tick = last;
            return;
        }
        self.home.tick = Some(at);
        let (who, day) = (self.who(), today_here());
        if let Some(k) = self.home.all.room(&who).kids.as_mut() {
            k.watched(&day, gone.as_secs_f32().round() as u32);
        }
        if self.home.kept.is_none_or(|k| k.elapsed().as_secs() > 20) {
            self.home.kept = Some(at);
            self.home_save();
        }
        self.kids_check();
    }

    fn kids_check(&mut self) {
        if self.home.all.kids(&self.who()).and_then(|k| k.left(&today_here())) == Some(0) {
            self.film_send(mawj_player::Command::Pause(true));
            self.home.tick = None;
            self.home_save();
            self.isle(|k| k.set_over(true));
        }
        self.kids_said();
    }

    // ------------------------------------------------------------ the island

    fn island_pick(&mut self, at: usize) {
        let h = &mut self.home;
        h.shelf = at.min(3);
        h.lists = family::shelves()[h.shelf].1.clone();
        (h.page, h.more) = (0, true);
        h.turn += 1;
        h.works.clear();
        h.cards.set_vec(Vec::new());
        let shelf = h.shelf as i32;
        self.isle(|k| {
            k.set_shelf(shelf);
            k.set_note("".into());
        });
        self.island_more();
    }

    fn island_more(&mut self) {
        if !self.home.more || self.isle(|k| k.get_busy()) == Some(true) && self.home.page > 0 {
            return;
        }
        if crate::title::films(true).is_none() {
            self.isle(|k| k.set_note("تعمل الجزيرة بمفتاح TMDB، وهو غير موجود في هذه النسخة. ويبقى البحث والمكتبة.".into()));
            return;
        }
        self.home.more = false;
        self.home.page += 1;
        self.isle(|k| k.set_busy(true));
        let (askers, lists, page, turn) = (self.askers(), self.home.lists.clone(), self.home.page, self.home.turn);
        self.rt.spawn(async move {
            let all: Vec<Result<(Vec<Title>, bool), String>> = match lists.as_slice() {
                [a, b, ..] => {
                    let (a, b) = tokio::join!(askers.page(a, page, 0), askers.page(b, page, 0));
                    vec![a, b]
                }
                [a] => vec![askers.page(a, page, 0).await],
                [] => Vec::new(),
            };
            on_screen(move |app| {
                if app.home.turn != turn {
                    return;
                }
                app.isle(|k| k.set_busy(false));
                let heard = all.iter().any(|r| r.is_ok());
                app.home.more = all.iter().any(|r| r.as_ref().is_ok_and(|p| p.1)) && page < 12;
                // One of each in turn, so that films and series stand among each other.
                let mut lists: Vec<_> = all.into_iter().filter_map(Result::ok).map(|p| p.0.into_iter()).collect();
                loop {
                    let one: Vec<Title> = lists.iter_mut().filter_map(Iterator::next).collect();
                    if one.is_empty() {
                        break;
                    }
                    for t in one {
                        if app.home.works.iter().all(|w| w.id != t.id) {
                            app.home.ours.insert(t.id.clone());
                            app.home.cards.push(HallCard { name: t.name.as_str().into(), ..Default::default() });
                            app.home.works.push(t);
                        }
                    }
                }
                if app.home.works.is_empty() {
                    app.isle(|k| k.set_note(if heard { "لا شيء في هذا الرف الآن." } else { "تعذّر الوصول إلى الجزيرة. يُرجى التحقق من الاتصال، ثم يُختار الرف من جديد." }.into()));
                }
            });
        });
    }

    fn island_need(&mut self, at: usize) {
        let Some(t) = self.home.works.get(at).cloned() else { return };
        let (w, h) = (self.pixels(290.0), self.pixels(212.0));
        self.ask_picture(t.background.into_iter().chain(t.poster).collect(), w, h, 0.0, move |app, p| {
            if app.home.works.get(at).is_some_and(|x| x.id == t.id) {
                card(&app.home.cards, at, p);
            }
        });
    }

    // ------------------------------------------------------------ changing a profile

    /// The picture a profile wears here.
    pub fn portrait(&self, p: &Profile) -> Option<String> {
        let own = self.home.all.rooms.get(&p.profile_index.to_string()).is_some_and(|r| r.face);
        if own { Some(format!("file:{}", self.portrait_file(p.profile_index).display())) } else { p.avatar_url.clone() }
    }

    fn portrait_file(&self, n: i32) -> std::path::PathBuf {
        self.dir.join("portraits").join(n.to_string())
    }

    /// A touch on a profile while they are being changed.
    pub fn dress_ask(&mut self, p: Profile) {
        if p.pin_enabled { self.pad(Ask::Edit(p)) } else { self.dress_open(Some(p)) }
    }

    pub fn dress_open(&mut self, p: Option<Profile>) {
        let fresh = p.is_none();
        let p = p.unwrap_or(Profile { avatar_color_hex: RINGS[0].into(), ..Default::default() });
        let room = self.home.all.rooms.get(&p.profile_index.to_string()).cloned().unwrap_or_default();
        let n = p.profile_index;
        let h = &mut self.home;
        h.who = (!fresh).then_some(n);
        // A ready-made picture is told by its number, and its address is not sent back.
        h.look = Look { name: p.name.clone(), color: p.avatar_color_hex.clone(), avatar: p.avatar_id.clone(), url: p.avatar_url.clone().filter(|_| p.avatar_id.is_none()), primary_addons: p.uses_primary_addons };
        h.file = room.face.then(|| self.dir.join("portraits").join(n.to_string()));
        h.kind = if room.face { 3 } else if p.avatar_id.is_some() { 1 } else if p.avatar_url.is_some() { 2 } else { 0 };
        h.waits = None;
        h.pictures.clear();
        h.faces.set_vec(Vec::new());
        let kind = h.kind;
        let last = self.people.count() <= 1;
        let can_finger = tablet::has_finger();
        self.dress(|d| {
            d.set_fresh(fresh);
            d.set_name(p.name.as_str().into());
            d.set_color(nearest(&p.avatar_color_hex));
            d.set_initial(crate::me::initial(&p.name).into());
            d.set_kind(kind);
            d.set_words("".into());
            d.set_locked(p.pin_enabled);
            d.set_can_finger(can_finger);
            d.set_finger(room.finger);
            d.set_kids(room.kids.is_some());
            d.set_shares(p.uses_primary_addons);
            d.set_can_share(n != 1);
            d.set_can_drop(!fresh && n != 1 && !last);
            d.set_busy(false);
            d.set_note("".into());
            d.set_open(true);
        });
        self.mate_watch_keyboard();
        let url = self.home.file.as_ref().map(|f| format!("file:{}", f.display())).or(p.avatar_url);
        self.dress_wear(url);
        if kind == 1 || kind == 2 {
            self.dress_gather();
        }
    }

    /// Shows the picture that was chosen, or the letter.
    fn dress_wear(&mut self, url: Option<String>) {
        self.dress(|d| d.set_picture_ready(false));
        let Some(url) = url else { return };
        let size = self.pixels(188.0);
        self.home.gather += 1;
        let turn = self.home.gather;
        self.ask_picture(vec![url], size, size, size as f32 / 2.0, move |app, p| {
            if let (Some(p), true) = (p, app.home.gather == turn) {
                app.dress(|d| {
                    d.set_picture(p);
                    d.set_picture_ready(true);
                });
            }
        });
    }

    fn dress_kind(&mut self, kind: i32) {
        if kind == 3 {
            return self.pick_then("image", |app, file| {
                let Some(file) = file else { return };
                let place = app.dir.join("portraits").join("new");
                let made = std::fs::read(&file).ok().and_then(|b| mawj_core::picture::small(&b, 600).ok()).is_some_and(|b| {
                    let _ = std::fs::create_dir_all(app.dir.join("portraits"));
                    std::fs::write(&place, b).is_ok()
                });
                if !made {
                    return app.toast("تعذّرت قراءة هذه الصورة");
                }
                app.home.kind = 3;
                app.home.file = Some(place.clone());
                app.dress(|d| d.set_kind(3));
                app.dress_wear(Some(format!("file:{}", place.display())));
            });
        }
        self.home.kind = kind;
        self.home.pictures.clear();
        self.home.faces.set_vec(Vec::new());
        self.dress(|d| d.set_kind(kind));
        if kind == 0 {
            (self.home.look.avatar, self.home.look.url, self.home.file) = (None, None, None);
            self.home.gather += 1;
            self.dress(|d| d.set_picture_ready(false));
        } else {
            self.dress_gather();
        }
    }

    fn dress_gather(&mut self) {
        if self.home.kind == 2 {
            return self.dress_faces(String::new());
        }
        self.dress(|d| d.set_gathering(true));
        let account = self.account.clone();
        self.rt.spawn(async move {
            let got = account.avatars().await.unwrap_or_default();
            on_screen(move |app| app.dress_came(1, got.into_iter().map(|a| (Some(a.id), a.name, a.url)).collect()));
        });
    }

    fn dress_faces(&mut self, words: String) {
        let Some(f) = crate::title::films(true) else { return self.dress_came(2, Vec::new()) };
        self.home.faces.set_vec(Vec::new());
        self.dress(|d| d.set_gathering(true));
        // Those most seen come first when nothing is asked for.
        let near: Vec<(Option<String>, String, String)> = if words.trim().is_empty() { self.mine_faces().into_iter().map(|(n, u)| (None, n, u)).collect() } else { Vec::new() };
        let net = self.net.clone();
        self.rt.spawn(async move {
            let got = f.portraits(&net, &words).await.unwrap_or_default();
            on_screen(move |app| {
                let mut all = near;
                for (n, u) in got {
                    if all.iter().all(|a| a.1 != n) {
                        all.push((None, n, u));
                    }
                }
                app.dress_came(2, all);
            });
        });
    }

    fn dress_came(&mut self, kind: i32, all: Vec<(Option<String>, String, String)>) {
        if self.home.kind != kind {
            return;
        }
        let look = &self.home.look;
        let worn = |a: &(Option<String>, String, String)| if kind == 1 { a.0.is_some() && a.0 == look.avatar } else { look.url.as_ref() == Some(&a.2) };
        let cards: Vec<HallCard> = all.iter().map(|a| HallCard { name: a.1.as_str().into(), on: worn(a), ..Default::default() }).collect();
        self.home.pictures = all.into_iter().map(|a| (a.0, a.2)).collect();
        self.home.faces.set_vec(cards);
        self.dress(|d| d.set_gathering(false));
    }

    fn dress_need(&mut self, at: usize) {
        let Some((_, url)) = self.home.pictures.get(at).cloned() else { return };
        let size = self.pixels(80.0);
        self.ask_picture(vec![url.clone()], size, size, size as f32 / 2.0, move |app, p| {
            if app.home.pictures.get(at).is_some_and(|x| x.1 == url) {
                card(&app.home.faces, at, p);
            }
        });
    }

    fn dress_picture(&mut self, at: usize) {
        let Some((id, url)) = self.home.pictures.get(at).cloned() else { return };
        for (i, mut c) in self.home.faces.iter().enumerate() {
            if c.on != (i == at) {
                c.on = i == at;
                self.home.faces.set_row_data(i, c);
            }
        }
        self.home.file = None;
        self.home.look.url = id.is_none().then(|| url.clone());
        self.home.look.avatar = id;
        self.dress_wear(Some(url));
    }

    fn dress_flip(&mut self, what: i32) {
        let on = |f: fn(&Dress) -> bool| self.dress(|d| f(&d)).unwrap_or(false);
        let who = self.home.who;
        match (what, who) {
            (0, Some(n)) => self.pad(if on(|d| d.get_locked()) { Ask::PinOff(n) } else { Ask::Pin(n) }),
            (1, _) => {
                let w = who.map(|n| n.to_string()).unwrap_or_default();
                match (on(|d| d.get_kids()), w.is_empty()) {
                    (true, true) => {
                        self.home.waits = None;
                        self.dress(|d| d.set_kids(false));
                    }
                    (true, false) => self.pad(Ask::KidsOff(w)),
                    (false, _) => self.pad(Ask::New(w)),
                }
            }
            (2, _) => {
                self.home.look.primary_addons ^= true;
                let now = self.home.look.primary_addons;
                self.dress(|d| d.set_shares(now));
            }
            (3, Some(n)) => {
                if on(|d| d.get_finger()) {
                    self.room_change(&n.to_string(), |r| r.finger = false);
                    self.dress(|d| d.set_finger(false));
                } else {
                    let name = self.home.look.name.clone();
                    self.finger(&name, move |app| {
                        app.room_change(&n.to_string(), |r| r.finger = true);
                        app.dress(|d| d.set_finger(true));
                    });
                }
            }
            _ => {}
        }
    }

    fn dress_save(&mut self, name: &str) {
        let name = name.trim().to_string();
        if name.is_empty() {
            self.dress(|d| d.set_note("يُكتب اسم للملف أولاً".into()));
            return;
        }
        if self.dress(|d| d.get_busy()) == Some(true) {
            return;
        }
        self.home.look.name = name;
        let (account, who, look) = (self.account.clone(), self.home.who, self.home.look.clone());
        self.dress(|d| {
            d.set_busy(true);
            d.set_note("".into());
        });
        self.rt.spawn(async move {
            let got = account.dress(who, &look).await;
            on_screen(move |app| {
                app.dress(|d| d.set_busy(false));
                match got {
                    Ok(n) => app.dress_done(n, look),
                    Err(Trouble::Refused(_)) => {
                        app.dress(|d| d.set_note(format!("بلغت الملفات حدّها، وهو {PROFILES}.").into()));
                    }
                    Err(_) => {
                        app.dress(|d| d.set_note("تعذّر الحفظ. يُرجى التحقق من الاتصال ثم المحاولة من جديد.".into()));
                    }
                }
            });
        });
    }

    fn dress_done(&mut self, n: i32, look: Look) {
        let place = self.portrait_file(n);
        let face = match self.home.file.take() {
            Some(f) if f == place => true,
            Some(f) => std::fs::rename(f, &place).is_ok(),
            None => false,
        };
        let waits = self.home.waits.take();
        self.room_change(&n.to_string(), |r| {
            r.face = face;
            if let Some(pin) = waits {
                r.kids = Some(Kids::new(&pin));
            }
        });
        if let Some(p) = self.me.profile.as_mut().filter(|p| p.profile_index == n) {
            (p.name, p.avatar_color_hex, p.uses_primary_addons) = (look.name, look.color, look.primary_addons);
            (p.avatar_url, p.avatar_id) = (look.url, look.avatar);
            self.save_me();
        }
        self.dress(|d| d.set_open(false));
        self.toast("حُفظ الملف");
        self.people_again();
    }

    fn dress_drop(&mut self) {
        let Some(n) = self.home.who.filter(|n| *n != 1) else { return };
        let account = self.account.clone();
        self.dress(|d| d.set_busy(true));
        self.rt.spawn(async move {
            let got = account.drop_profile(n).await;
            on_screen(move |app| {
                app.dress(|d| d.set_busy(false));
                if got.is_err() {
                    app.dress(|d| d.set_note("تعذّر الحذف. يُرجى التحقق من الاتصال.".into()));
                    return;
                }
                app.home.all.rooms.remove(&n.to_string());
                app.home_save();
                let _ = std::fs::remove_file(app.portrait_file(n));
                app.dress(|d| d.set_open(false));
                app.toast("حُذف الملف");
                if app.me.profile.as_ref().is_some_and(|p| p.profile_index == n) {
                    app.me.profile = None;
                    app.save_me();
                    return app.show_people();
                }
                app.people_again();
            });
        });
    }

    /// The faces seen most in what was watched, for a picture.
    fn mine_faces(&self) -> Vec<(String, String)> {
        self.mine.known_faces()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_finds_its_ring() {
        assert_eq!((nearest("#D6B36A"), nearest("#1E88E5"), nearest("#1E85E0"), nearest("")), (0, 7, 7, 7));
        assert_eq!(today_here().len(), 10);
    }
}
