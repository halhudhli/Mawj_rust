//! «قريباً»: what comes in the next two weeks, day by day, and the next episode of what is followed.

use crate::{later, on_screen, tablet, App, Chip, SoonDay, SoonItem};
use mawj_core::diary::Reminder;
use mawj_core::model::Title;
use mawj_core::soon::{self, Coming, DAYS};
use mawj_core::{arabic, details, library, when};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::rc::Rc;

/// Works whose next part is looked for.
const FOLLOWED: usize = 60;
/// Of one day; the page is for looking over a week and not for counting.
const A_DAY: usize = 14;
const CHOICES: &[&str] = &["المتابَعة", "كل الإصدارات", "الأنمي"];

#[derive(Default)]
pub struct Soon {
    pub mine: Vec<Coming>,
    open: Vec<Coming>,
    choice: i32,
    hijri: bool,
    week: i64,
    /// What is on the page, in the order of its numbers, and where each stands.
    shown: Vec<Coming>,
    places: Vec<(usize, usize)>,
    days: Vec<Rc<VecModel<SoonItem>>>,
    /// The day it was asked for, and by which profile.
    asked: Option<(i64, u32)>,
    looked: Option<(i64, u32, usize)>,
    busy: bool,
    turn: u64,
}

/// Seconds between the clock here and that of Greenwich.
pub fn away() -> i64 {
    let at = when::now() as libc::time_t;
    // SAFETY: localtime_r writes only into `t`.
    unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        libc::localtime_r(&at, &mut t);
        t.tm_gmtoff as i64
    }
}

pub fn today() -> i64 {
    (when::now() + away()).div_euclid(86_400)
}

pub fn wire(ui: &crate::MainWindow) {
    let g = ui.global::<crate::Soon>();
    g.on_back(|| later(|app| app.soon_close()));
    g.on_pick(|i| later(move |app| app.soon_pick(i)));
    g.on_flip(|| {
        later(|app| {
            app.soon.hijri = !app.soon.hijri;
            app.soon_show();
        })
    });
    g.on_week(|by| {
        later(move |app| {
            app.soon.week = (app.soon.week + by as i64).clamp(0, DAYS / 7 - 1);
            app.soon_show();
            app.soon_top();
        })
    });
    g.on_need(|i| later(move |app| app.soon_need(i as usize)));
    g.on_look(|i| {
        later(move |app| {
            if let Some(t) = app.soon.shown.get(i as usize).map(|c| c.title.clone()) {
                app.open_title(t);
            }
        })
    });
    g.on_remind(|i| {
        later(move |app| {
            if let Some(c) = app.soon.shown.get(i as usize).cloned() {
                app.soon_remind(&c);
                app.soon_show();
            }
        })
    });
    let i = ui.global::<crate::Isles>();
    i.on_open_soon(|| later(|app| app.soon_open(0)));
    i.on_open_next(|| {
        later(|app| {
            if let Some(c) = app.soon_next().cloned() {
                app.open_title(c.title);
            }
        })
    });
    i.on_remind_next(|| {
        later(|app| {
            if let Some(c) = app.soon_next().cloned() {
                app.soon_remind(&c);
                app.soon_card();
            }
        })
    });
}

fn words(c: &Coming) -> String {
    match c.place {
        Some((s, e)) if s > 0 => format!("تُعرض اليوم الحلقة {e} من الموسم {s} من «{}»", c.title.name),
        Some((_, e)) => format!("تُعرض اليوم الحلقة {e} من «{}»", c.title.name),
        None => format!("يبدأ اليوم عرض «{}»", c.title.name),
    }
}

impl App {
    pub fn soon_open(&mut self, choice: i32) {
        self.soon.week = 0;
        self.soon.choice = choice;
        self.soon_ask();
        self.soon_show();
        self.soon_top();
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<crate::Soon>().set_open(true);
        }
    }

    fn soon_top(&self) {
        if let Some(ui) = self.ui.upgrade() {
            let g = ui.global::<crate::Soon>();
            g.set_visit(g.get_visit() + 1);
        }
    }

    fn soon_close(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<crate::Soon>().set_open(false);
        }
    }

    fn soon_pick(&mut self, i: i32) {
        self.soon.choice = i;
        self.soon_ask();
        self.soon_show();
        self.soon_top();
    }

    /// The works whose next part matters: what is being watched, then the library.
    fn soon_works(&self) -> Vec<Title> {
        let mut seen = std::collections::HashSet::new();
        let going = self.going_works().into_iter().map(|(id, name, series)| Title { id, name, kind: if series { "series" } else { "movie" }.into(), background: None, ..Default::default() });
        let lists = self.links.lists.iter().flat_map(|l| l.2.iter().cloned());
        let mut out: Vec<Title> = Vec::new();
        for mut t in going.chain(library::shown(&self.me.library, None)).chain(lists) {
            if (t.id.starts_with("tt") || t.id.starts_with("tmdb:")) && seen.insert(t.key()) {
                if let Some(p) = self.going_picture(&t.id) {
                    t.background = Some(p);
                }
                out.push(t);
            }
        }
        out.truncate(FOLLOWED);
        out
    }

    /// The next part of everything that is followed; the card in the home page lives on it.
    pub fn soon_followed(&mut self) {
        let Some(f) = crate::title::films(self.settings.translate) else { return };
        let works = self.soon_works();
        let day = today();
        if self.soon.looked == Some((day, self.epoch, works.len())) {
            return;
        }
        self.soon.looked = Some((day, self.epoch, works.len()));
        let (net, disk, turn) = (self.net.clone(), self.pages_disk.clone(), self.epoch);
        self.rt.spawn(async move {
            let got = soon::followed(&net, &disk, &f, works, day).await;
            on_screen(move |app| {
                if app.epoch == turn {
                    app.soon.mine = got;
                    app.soon_card();
                    app.soon_show();
                }
            });
        });
    }

    fn soon_ask(&mut self) {
        self.soon_followed();
        let day = today();
        if self.soon.asked == Some((day, self.epoch)) {
            return;
        }
        self.soon.asked = Some((day, self.epoch));
        self.soon.busy = true;
        self.soon.turn += 1;
        let (net, disk, f, turn) = (self.net.clone(), self.pages_disk.clone(), crate::title::films(self.settings.translate), self.soon.turn);
        self.rt.spawn(async move {
            soon::open(&net, &disk, f.as_ref(), crate::links::trakt_key().as_deref(), day, away(), |all| {
                on_screen(move |app| {
                    if app.soon.turn == turn {
                        app.soon.open = all;
                        app.soon_show();
                    }
                })
            })
            .await;
            on_screen(move |app| {
                if app.soon.turn == turn {
                    app.soon.busy = false;
                    if app.soon.open.is_empty() {
                        app.soon.asked = None;
                    }
                    app.soon_show();
                }
            });
        });
    }

    fn soon_next(&self) -> Option<&Coming> {
        self.soon.mine.iter().find(|c| c.place.is_some()).or(self.soon.mine.first())
    }

    /// «الحلقة القادمة» in the home page.
    pub fn soon_card(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let g = ui.global::<crate::Isles>();
        g.set_has_next(self.soon_next().is_some());
        let Some(c) = self.soon_next() else { return };
        let left = c.day - today();
        let day = arabic::day(&details::day_of(c.day));
        let day = day.rsplit_once(' ').map_or(day.as_str(), |d| d.0).to_string();
        let what = match c.place {
            Some((s, e)) => format!("الحلقة القادمة  ·  الموسم {s}، الحلقة {e}"),
            None => "الفيلم القادم".to_string(),
        };
        g.set_next_over(format!("{what}  ·  {} {day}", when::WEEK[when::weekday(c.day)]).into());
        g.set_next_name(self.said_name(&c.title.name).into());
        let (count, unit) = match left {
            ..=0 => ("اليوم".to_string(), ""),
            1 => ("غداً".into(), ""),
            2..=10 => (left.to_string(), if left == 2 { "يومان" } else { "أيام" }),
            _ => (left.to_string(), "يوماً"),
        };
        g.set_next_count(count.into());
        g.set_next_unit(unit.into());
        g.set_next_told(self.is_reminded(&c.title));
    }

    fn soon_remind(&mut self, c: &Coming) {
        let mut c = c.clone();
        c.title.name = self.said_name(&c.title.name);
        let r = Reminder { title: c.title.clone(), day: details::day_of(c.day), text: words(&c) };
        self.remind_of(&c.title, r);
    }

    pub fn soon_show(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let g = ui.global::<crate::Soon>();
        let s = &self.soon;
        let (from, day) = (today() + s.week * 7, today());
        let mine: std::collections::HashSet<String> = s.mine.iter().map(|c| c.title.name.to_lowercase()).collect();
        let list: Vec<Coming> = match s.choice {
            0 => s.mine.clone(),
            2 => s.open.iter().filter(|c| c.anime).cloned().collect(),
            _ => s.open.clone(),
        };
        let (mut shown, mut places, mut days, mut models) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let old: std::collections::HashMap<String, SoonItem> = s.shown.iter().zip(&s.places).filter_map(|(c, p)| Some((c.title.key(), s.days.get(p.0)?.row_data(p.1)?))).filter(|i| i.1.state == 1).collect();
        for d in from..from + 7 {
            let mut items = Vec::new();
            for c in list.iter().filter(|c| c.day == d).take(A_DAY) {
                let kept = old.get(&c.title.key());
                items.push(SoonItem {
                    id: shown.len() as i32,
                    name: self.said_name(&c.title.name).into(),
                    line: c.line().into(),
                    hour: c.at.map(|a| tablet::clock_at(a - when::now())).unwrap_or_default().into(),
                    picture: kept.map(|k| k.picture.clone()).unwrap_or_default(),
                    state: kept.map_or(0, |k| k.state),
                    told: self.is_reminded(&c.title),
                    followed: s.choice != 0 && (c.followed || mine.contains(&c.title.name.to_lowercase())),
                });
                places.push(((d - from) as usize, items.len() - 1));
                shown.push(c.clone());
            }
            let (number, month) = if s.hijri {
                let (_, m, n) = when::hijri(d);
                (n, when::HIJRI[(m - 1) as usize])
            } else {
                let iso = details::day_of(d);
                (iso[8..].parse().unwrap_or(0), arabic::MONTHS[iso[5..7].parse::<usize>().unwrap_or(1) - 1])
            };
            let model = Rc::new(VecModel::from(items));
            days.push(SoonDay { name: when::WEEK[when::weekday(d)].into(), number: number.to_string().into(), month: month.into(), today: d == day, items: model.clone().into() });
            models.push(model);
        }
        let s = &mut self.soon;
        // Nothing is written anew when it is as it was, so that pictures do not blink.
        let same = s.shown.len() == shown.len() && s.shown.iter().zip(&shown).all(|(a, b)| a == b) && s.places == places && g.get_days().row_count() == 7 && g.get_days().iter().zip(&days).all(|(a, b)| a.number == b.number && a.month == b.month);
        if same {
            for (at, p) in places.iter().enumerate() {
                if let (Some(m), Some(new)) = (s.days.get(p.0), models[p.0].row_data(p.1)) {
                    if m.row_data(p.1).is_some_and(|o| o.told != new.told || o.followed != new.followed || o.name != new.name) {
                        m.set_row_data(p.1, SoonItem { id: at as i32, ..new });
                    }
                }
            }
        } else {
            (s.shown, s.places, s.days) = (shown, places, models);
            g.set_days(ModelRc::new(VecModel::from(days)));
        }
        let s = &self.soon;
        g.set_over(if s.week == 0 { "جدول المدّ" } else { "جدول المدّ · ما بعده" }.into());
        g.set_title(if s.week == 0 { "هذا الأسبوع" } else { "الأسبوع التالي" }.into());
        g.set_choices(ModelRc::new(VecModel::from(CHOICES.iter().enumerate().rev().map(|(i, c)| Chip { id: i as i32, label: (*c).into() }).collect::<Vec<_>>())));
        g.set_choice(s.choice);
        g.set_hijri(s.hijri);
        g.set_first_week(s.week == 0);
        g.set_last_week(s.week == DAYS / 7 - 1);
        g.set_busy(s.busy && s.choice != 0);
        g.set_note(if s.shown.is_empty() && !(s.busy && s.choice != 0) {
            match (s.choice, s.mine.iter().find(|c| c.day >= from + 7)) {
                (0, Some(c)) => format!("لا جديد في هذه الأيام. الأقرب: «{}» {}", c.title.name, when::until(c.day - day)),
                (0, None) => "لا جديد معروف لما يُتابَع. يظهر هنا ما في المكتبة وما يُشاهد.".into(),
                _ => "لم يصل شيء من مصادر الجدول. يُتحقق من الاتصال.".into(),
            }
        } else if s.shown.is_empty() {
            String::new()
        } else {
            "بالضغط المطوّل يُضبط تذكير".into()
        }.into());
    }

    fn soon_need(&mut self, i: usize) {
        let (Some(c), Some(&(d, n))) = (self.soon.shown.get(i).cloned(), self.soon.places.get(i)) else { return };
        if self.soon.days[d].row_data(n).is_none_or(|x| x.state != 0) {
            return;
        }
        let w = self.pixels(220.0);
        let urls: Vec<String> = [c.title.background.clone(), c.title.poster.clone()].into_iter().flatten().collect();
        self.ask_picture(urls, w, w * 9 / 16, 0.0, move |app, p| {
            let (Some(p), true) = (p, app.soon.shown.get(i).map(|x| x.title.key()) == Some(c.title.key())) else { return };
            let Some(&(d, n)) = app.soon.places.get(i) else { return };
            if let Some(mut x) = app.soon.days[d].row_data(n) {
                (x.picture, x.state) = (p, 1);
                app.soon.days[d].set_row_data(n, x);
            }
        });
    }

    pub fn soon_forget(&mut self) {
        self.soon = Soon::default();
        self.soon_card();
    }
}
