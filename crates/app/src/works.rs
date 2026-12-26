//! The rest of a work's page: what can be done about it, its pictures, who made it, and the sheet
//! that opens over it.

use crate::{card, later, on_screen, tablet, to_image, App, Card, Chip, Firm, OwnList, Review, Shot, Slip, Work as Desk};
use mawj_core::addon::encode;
use mawj_core::diary::{self, Diaries, Diary, Opinion, Reminder};
use mawj_core::extras::{self, Extras, Firm as Maker};
use mawj_core::mate::{self, Question};
use mawj_core::model::Title;
use mawj_core::translate::arabic as arabic_text;
use mawj_core::watching::{self, Progress};
use mawj_core::{arabic, details};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const RATE: i32 = 1;
const LISTS: i32 = 2;
const PLAN: i32 = 3;
const MORE: i32 = 4;
const SLIPS: i32 = 5;
const NOTE: i32 = 6;
const ELSEWHERE: i32 = 7;
const POSTERS: i32 = 8;

/// What was found out about a work stays true for a month.
const ANSWERS: Duration = Duration::from_secs(30 * 24 * 3600);
/// A film that was seen somewhere else is told from one that was played here by this length.
const SEEN: i64 = 1000;
const PLACES: [&str; 4] = ["في السينما", "على منصة أخرى", "على التلفزيون", "في رحلة"];
const PLAIN: &str = " اكتب بالعربية الفصحى، بلا تنسيق Markdown ولا رموز نجمية.";

/// What a button in a slip leads to.
#[derive(Clone)]
enum Act {
    Page(String),
    Key,
    Translate(String),
    Uncover,
    Forget(usize),
}

#[derive(Default)]
pub struct Works {
    /// The key of the work they belong to.
    of: String,
    extras: Option<Extras>,
    tab: i32,
    shots: Rc<VecModel<Shot>>,
    firms: Rc<VecModel<Firm>>,
    posters: Rc<VecModel<Card>>,
    titles: Vec<Title>,
    acts: Vec<Vec<Act>>,
    pub diaries: Diaries,
    mode: i32,
    /// It was opened from «المزيد عن العمل», and goes back there.
    deeper: bool,
    stars: i32,
    a_day: usize,
    left: usize,
    minutes: i64,
    /// Tells the answer that is waited for from an older one.
    number: u64,
}

pub fn wire(ui: &crate::MainWindow, app: &mut App) {
    app.works.diaries = Diaries::load(&app.dir);
    let desk = ui.global::<Desk>();
    desk.set_shots(app.works.shots.clone().into());
    desk.set_firms(app.works.firms.clone().into());
    desk.set_posters(app.works.posters.clone().into());
    desk.set_places(ModelRc::new(VecModel::from(PLACES.iter().enumerate().map(|(i, p)| Chip { label: (*p).into(), id: i as i32 }).collect::<Vec<_>>())));
    desk.on_act(|i| later(move |app| app.work_act(i)));
    desk.on_pick_tab(|i| later(move |app| app.work_tab(i)));
    desk.on_need_shot(|i| later(move |app| app.work_need_shot(i as usize)));
    desk.on_open_shot(|i| later(move |app| app.work_open_shot(i as usize)));
    desk.on_need_firm(|i| later(move |app| app.work_need_firm(i as usize)));
    desk.on_open_firm(|i| later(move |app| app.work_open_firm(i as usize)));
    desk.on_open_review(|i| later(move |app| app.work_open_review(i as usize)));
    desk.on_open_story(|i| later(move |app| app.work_open_story(i as usize)));
    desk.on_see(|i| later(move |app| app.work_see(i as usize)));
    desk.on_save(|| later(|app| app.work_save()));
    desk.on_back(|| later(|app| app.work_back()));
    desk.on_star(|i| later(move |app| app.work_star(i)));
    desk.on_keep(|| later(|app| app.work_keep()));
    desk.on_drop(|| later(|app| app.work_drop()));
    desk.on_shelf(|i| later(move |app| app.work_shelf(i as usize)));
    desk.on_shelf_new(|n| later(move |app| app.work_shelf_new(&n)));
    desk.on_shelf_drop(|i| later(move |app| app.work_shelf_drop(i as usize)));
    desk.on_day(|by| later(move |app| app.work_day(by)));
    desk.on_tile(|i| later(move |app| app.work_tile(i)));
    desk.on_slip_act(|i, n| later(move |app| app.work_slip_act(i as usize, n as usize)));
    desk.on_pick_place(|i| later(move |app| app.work_place(i as usize)));
    desk.on_need_poster(|i| later(move |app| app.work_need_poster(i as usize)));
    desk.on_open_poster(|i| later(move |app| app.work_open_poster(i as usize)));
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

fn slip(head: &str, side: &str, text: &str, acts: &[&str]) -> Slip {
    Slip { head: head.into(), side: side.into(), text: text.into(), arabic: arabic_text(text), acts: model(acts.iter().map(|a| SharedString::from(*a)).collect()) }
}

fn works_said(n: usize) -> String {
    match n {
        0 => "فارغة".into(),
        1 => "عمل واحد".into(),
        2 => "عملان".into(),
        3..=10 => format!("{n} أعمال"),
        _ => format!("{n} عملاً"),
    }
}

fn long(minutes: i64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} دقيقة"),
        (h, 0) => format!("{h} س"),
        (h, m) => format!("{h} س {m} د"),
    }
}

/// 2026-12-25 and so many days later.
fn later_day(today: &str, days: usize) -> Option<String> {
    let mut p = today.split('-').map(|x| x.parse::<i64>().ok());
    let (y, m, d) = (p.next()??, p.next()??, p.next()??);
    let (y2, m2) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y2.div_euclid(400);
    let yoe = y2.rem_euclid(400);
    let z = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * m2 + 2) / 5 + d - 1 - 719_468 + days as i64;
    Some(details::day_of(z))
}

impl App {
    pub fn works_reload(&mut self) {
        self.works.diaries = Diaries::load(&self.dir);
    }

    fn desk<T>(&self, f: impl FnOnce(Desk) -> T) -> Option<T> {
        self.ui.upgrade().map(|ui| f(ui.global::<Desk>()))
    }

    pub fn diary(&self) -> Diary {
        self.works.diaries.all.get(&self.who()).cloned().unwrap_or_default()
    }

    pub fn diary_change(&mut self, f: impl FnOnce(&mut Diary)) {
        let who = self.who();
        f(self.works.diaries.all.entry(who).or_default());
        let (all, dir) = (self.works.diaries.clone(), self.dir.clone());
        self.rt.spawn_blocking(move || {
            if let Err(e) = all.save(&dir) {
                log::error!("diary: {e}");
            }
        });
    }

    fn work_key(&self) -> String {
        self.title_now().map(Title::key).unwrap_or_default()
    }

    /// Another work is opened: nothing of the last one stays.
    pub fn works_clear(&mut self) {
        self.works.of.clear();
        self.works.extras = None;
        self.works.number += 1;
        self.works.shots.set_vec(Vec::new());
        self.works.firms.set_vec(Vec::new());
        self.desk(|d| {
            d.set_open(false);
            d.set_seeing(-1);
            d.set_tabs(ModelRc::default());
            d.set_reviews(ModelRc::default());
            d.set_why(ModelRc::default());
            d.set_remind("".into());
            d.set_plan("".into());
        });
        self.keyboard_rest();
    }

    /// The page has its details: what follows from them, and the rest that is asked for.
    pub fn works_show(&mut self) {
        let Some(d) = self.title.details.as_ref() else { return };
        let (key, film, series) = (d.title.key(), d.film, d.title.kind != "movie");
        let why: Vec<SharedString> = extras::reasons(&self.in_words(d)).into_iter().map(Into::into).collect();
        self.desk(|d| d.set_why(model(why)));
        self.work_state();
        let (Some(film), Some(f)) = (film, crate::title::films(self.settings.translate)) else { return };
        if self.works.of == key {
            return;
        }
        self.works.of = key.clone();
        let country = Some(tablet::country()).filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase())).unwrap_or("SA".into());
        let (net, disk) = (self.net.clone(), self.pages_disk.clone());
        self.rt.spawn(async move {
            match f.extras(&net, &disk, film, series, &country).await {
                Ok(e) => on_screen(move |app| app.works_came(&key, film, e)),
                Err(e) => log::info!("no extras: {e}"),
            }
        });
    }

    fn works_came(&mut self, key: &str, film: u64, e: Extras) {
        if self.works.of != key {
            return;
        }
        let trailers = e.clips.iter().filter(|c| c.trailer).count();
        let have = [("الإعلانات", trailers, 0), ("الخلفيات", e.scenes.len(), 1), ("الملصقات", e.posters.len(), 2), ("الشعارات", e.logos.len(), 3), ("فيديوهات", e.clips.len() - trailers, 4)];
        let have: Vec<_> = have.into_iter().filter(|h| h.1 > 0).collect();
        let first = have.first().map_or(0, |h| h.2);
        // Laid out from left to right, so the first comes last.
        let tabs: Vec<Chip> = have.iter().rev().map(|h| Chip { label: format!("{} · {}", h.0, h.1).into(), id: h.2 }).collect();
        self.works.firms.set_vec(e.firms.iter().map(|f| Firm { name: f.name.as_str().into(), kind: if f.channel { "قناة أو منصة" } else { "شركة إنتاج" }.into(), logo: Image::default(), state: 0 }).collect::<Vec<_>>());
        let reviews: Vec<Review> = e.reviews.iter().map(|r| Review { who: r.who.as_str().into(), score: r.score.map(|s| format!("★ {s} من 10")).unwrap_or_default().into(), text: r.text.as_str().into(), arabic: arabic_text(&r.text) }).collect();
        self.desk(|d| {
            d.set_tabs(model(tabs));
            d.set_reviews(model(reviews));
        });
        let own = format!("tmdb:{film}");
        if e.parts.len() > 1 {
            let at = e.parts.iter().position(|t| t.id == own).map(|i| format!("  ·  الجزء {} من {}", i + 1, e.parts.len())).unwrap_or_default();
            self.title_row("saga", &format!("سلسلة «{}»{at}", e.saga), e.parts.clone(), 0);
        }
        if e.similar.len() >= 3 {
            self.title_row("near", "أعمال مشابهة", e.similar.clone(), usize::from(e.parts.len() > 1));
        }
        self.works.extras = Some(e);
        self.work_tab(first);
        self.work_state();
    }

    /// What the small buttons say.
    fn work_state(&mut self) {
        let Some(t) = self.title_now().cloned() else { return };
        let (key, diary) = (t.key(), self.diary());
        let score = diary.opinions.get(&key).filter(|o| o.score > 0).map(|o| format!("★ {}", diary::stars(o.score))).unwrap_or_default();
        let listed = diary.listed(&key) as i32;
        let (left, _) = self.work_left();
        let remind = self.work_reminder().map(|r| if t.kind == "movie" { if r.text.contains("المنزل") { "تنبيه عند نزوله رقمياً" } else { "تنبيه عند عرضه" } } else { "تنبيه بالحلقة القادمة" }).unwrap_or_default();
        let set = diary.reminders.iter().any(|r| r.title.key() == key && r.day >= details::today());
        self.desk(|d| {
            d.set_score(score.into());
            d.set_listed(listed);
            d.set_plan(if left > 1 { "خطة الإنهاء".into() } else { "".into() });
            d.set_remind(remind.into());
            d.set_reminded(set);
        });
    }

    fn work_act(&mut self, what: i32) {
        let Some(t) = self.title_now().cloned() else { return };
        match what {
            RATE => {
                let o = self.diary().opinions.get(&t.key()).cloned().unwrap_or_default();
                self.works.stars = i32::from(o.score);
                self.desk(|d| {
                    d.set_stars(i32::from(o.score));
                    d.set_rated(o.score > 0);
                    d.set_text(o.note.as_str().into());
                });
                self.work_open(RATE, "تقييمي", "");
            }
            LISTS => {
                self.desk(|d| d.set_text("".into()));
                self.work_open(LISTS, "القوائم", "");
                self.work_shelves();
            }
            3 => self.work_share(&t),
            4 => self.work_remind(&t),
            5 => {
                (self.works.left, self.works.minutes) = self.work_left();
                self.works.a_day = self.works.a_day.max(2);
                self.work_day(0);
                self.work_open(PLAN, "خطة الإنهاء", "");
            }
            _ => self.work_more(),
        }
    }

    // ------------------------------------------------------------ the sheet

    fn work_open(&mut self, mode: i32, heading: &str, line: &str) {
        let about = self.title.details.as_ref().map(|d| self.in_words(d).title).map(|t| [Some(t.name), t.year.as_deref().map(arabic::years)].into_iter().flatten().collect::<Vec<_>>().join(" · ")).unwrap_or_default();
        if mode == MORE || !matches!(mode, SLIPS | NOTE | ELSEWHERE) {
            self.works.deeper = false;
        }
        self.works.mode = mode;
        self.works.number += 1;
        let deeper = self.works.deeper;
        self.desk(|d| {
            d.set_mode(mode);
            d.set_heading(heading.into());
            d.set_about(about.into());
            d.set_line(line.into());
            d.set_busy(false);
            d.set_deeper(deeper);
            d.set_visit(d.get_visit() + 1);
            d.set_open(true);
        });
        if matches!(mode, RATE | LISTS | NOTE) { self.mate_watch_keyboard() } else { self.keyboard_rest() }
    }

    fn work_back(&mut self) {
        self.works.number += 1;
        if self.works.deeper {
            return self.work_more();
        }
        self.desk(|d| d.set_open(false));
        self.keyboard_rest();
    }

    fn work_shut(&mut self) {
        self.works.deeper = false;
        self.work_back();
    }

    // ------------------------------------------------------------ a rating

    fn work_star(&mut self, at: i32) {
        let whole = 2 * (at + 1);
        self.works.stars = if self.works.stars == whole { whole - 1 } else { whole };
        let n = self.works.stars;
        self.desk(|d| {
            d.set_stars(n);
            d.set_line("".into());
        });
    }

    fn work_keep(&mut self) {
        let Some(t) = self.title_now().cloned() else { return };
        let text = self.desk(|d| d.get_text().trim().to_string()).unwrap_or_default();
        if self.works.mode == NOTE {
            self.diary_change(|d| {
                if text.is_empty() { d.notes.remove(&t.key()); } else { d.notes.insert(t.key(), text); }
            });
            self.toast("حُفظت الملاحظة");
            return self.work_back();
        }
        let score = self.works.stars as u8;
        if score == 0 {
            self.desk(|d| d.set_line("يلزم اختيار عدد النجوم أولاً".into()));
            return;
        }
        self.links_rate(&t, score);
        self.diary_change(|d| {
            d.opinions.insert(t.key(), Opinion { title: t, score, note: text, at: now() });
        });
        self.toast("حُفظ التقييم");
        self.work_shut();
        self.work_state();
    }

    fn work_drop(&mut self) {
        let key = self.work_key();
        self.diary_change(|d| {
            d.opinions.remove(&key);
        });
        self.toast("حُذف التقييم");
        self.work_shut();
        self.work_state();
    }

    // ------------------------------------------------------------ the owner's lists

    fn work_shelves(&self) {
        let (key, diary) = (self.work_key(), self.diary());
        let list: Vec<OwnList> = diary.lists.iter().map(|l| OwnList { name: l.name.as_str().into(), count: works_said(l.items.len()).into(), on: l.items.iter().any(|t| t.key() == key) }).collect();
        let empty = list.is_empty();
        self.desk(|d| {
            d.set_shelves(model(list));
            d.set_line(if empty { "لا توجد قوائم بعد. تُكتب أول قائمة هنا، وتظهر بعدها في صفحة المكتبة." } else { "" }.into());
        });
    }

    fn work_shelf(&mut self, at: usize) {
        let Some(t) = self.title_now().cloned() else { return };
        self.diary_change(|d| {
            d.toggle(at, &t);
        });
        self.work_shelves();
        self.work_state();
        self.show_library();
    }

    fn work_shelf_new(&mut self, name: &str) {
        let Some(t) = self.title_now().cloned() else { return };
        let mut made = false;
        self.diary_change(|d| {
            if let Some(at) = d.new_list(name) {
                made = d.toggle(at, &t);
            }
        });
        if made {
            self.desk(|d| d.set_text("".into()));
            self.work_shelves();
            self.work_state();
            self.show_library();
        } else {
            self.desk(|d| d.set_line(if name.trim().is_empty() { "يُكتب اسم القائمة أولاً" } else { "توجد قائمة بهذا الاسم" }.into()));
        }
    }

    fn work_shelf_drop(&mut self, at: usize) {
        let mut name = String::new();
        self.diary_change(|d| {
            if at < d.lists.len() {
                name = d.lists.remove(at).name;
            }
        });
        self.toast(&format!("حُذفت قائمة «{name}»"));
        self.work_shelves();
        self.work_state();
        self.show_library();
    }

    /// For the library's page: a row for each list that has something in it.
    pub fn own_lists(&self) -> Vec<mawj_core::model::Section> {
        self.diary().lists.into_iter().filter(|l| !l.items.is_empty()).map(|l| mawj_core::model::Section { key: format!("own:{}", l.id), title: l.name, kind: String::new(), items: l.items }).collect()
    }

    // ------------------------------------------------------------ the plan

    /// How many episodes are left of those that were shown, and how long one of them is.
    fn work_left(&self) -> (usize, i64) {
        let Some(d) = self.title.details.as_ref().filter(|d| !d.episodes.is_empty()) else { return (0, 0) };
        let today = details::today();
        let own: Vec<&Progress> = self.me.progress.iter().filter(|p| p.content_id == d.title.id).collect();
        // Whoever is at the fifth episode has the first four behind them.
        let far = own.iter().filter_map(|p| Some((p.season?, p.episode?))).max();
        let list: Vec<_> = d.episodes.iter().filter(|e| e.season > 0 && e.is_out(&today)).collect();
        let left = list.iter().filter(|e| {
            let at = (e.season, e.number);
            far.is_none_or(|f| at >= f) && !own.iter().any(|p| (p.season, p.episode) == (Some(e.season), Some(e.number)) && p.done())
        });
        let known: Vec<i64> = list.iter().filter_map(|e| e.minutes).collect();
        let each = if known.is_empty() { d.title.runtime.as_deref().and_then(|r| r.split(|c: char| !c.is_ascii_digit()).find_map(|n| n.parse().ok())).unwrap_or(45) } else { known.iter().sum::<i64>() / known.len() as i64 };
        (left.count(), each.max(1))
    }

    fn work_day(&mut self, by: i32) {
        let w = &mut self.works;
        w.a_day = (w.a_day as i32 + by).clamp(1, 24) as usize;
        let (left, minutes, a_day) = (w.left, w.minutes, w.a_day);
        let (days, each) = diary::plan(left, minutes, a_day);
        let counted = match days { 1 => "يوم واحد".to_string(), 2 => "يومين".into(), 3..=10 => format!("{days} أيام"), _ => format!("{days} يوماً") };
        let end = later_day(&details::today(), days.saturating_sub(1)).map(|d| arabic::day(&d)).unwrap_or_default();
        let told: Vec<SharedString> = vec![format!("ينتهي خلال {counted}").into(), format!("آخر حلقة في {end}، بمعدل {} كل يوم.", long(each)).into(), format!("المتبقي {left} من الحلقات المعروضة، ومدتها معاً نحو {}.", long(left as i64 * minutes)).into()];
        self.desk(|d| {
            d.set_a_day(a_day as i32);
            d.set_told(model(told));
        });
    }

    // ------------------------------------------------------------ sharing and reminding

    fn work_share(&mut self, t: &Title) {
        let Some(d) = self.title.details.as_ref() else { return };
        let shown = self.in_words(d).title;
        let mut text = shown.name.clone();
        if shown.name != t.name {
            text += &format!(" ({})", t.name);
        }
        if let Some(y) = &t.year {
            text += &format!(" · {y}");
        }
        if let Some(r) = &t.rating {
            text += &format!(" · ★ {r}");
        }
        if let Some(a) = &shown.description {
            let short: String = a.chars().take(240).collect();
            text += &format!("\n\n{short}{}", if a.chars().count() > 240 { "…" } else { "" });
        }
        if let Some(id) = &d.imdb {
            text += &format!("\n\nhttps://www.imdb.com/title/{id}/");
        }
        if !tablet::share(&text) {
            self.toast("تعذّرت المشاركة من هذا الجهاز");
        }
    }

    /// What there is to be told of: the day a film is shown or can be seen at home, or the next episode.
    fn work_reminder(&self) -> Option<Reminder> {
        let (e, t) = (self.works.extras.as_ref()?, self.title_now()?.clone());
        let name = self.title.details.as_ref().map(|d| self.in_words(d).title.name).unwrap_or(t.name.clone());
        let today = details::today();
        let coming = |d: &&String| **d > today;
        if t.kind == "movie" {
            if let Some(day) = e.release.as_ref().filter(coming) {
                return Some(Reminder { day: day.clone(), text: format!("يبدأ اليوم عرض «{name}»"), title: t });
            }
            let day = e.home.as_ref().filter(coming)?;
            return Some(Reminder { day: day.clone(), text: format!("أصبح «{name}» متاحاً للمشاهدة في المنزل"), title: t });
        }
        let (day, s, n) = e.next.as_ref().filter(|n| n.0 >= today)?;
        Some(Reminder { day: day.clone(), text: format!("تُعرض اليوم الحلقة {n} من الموسم {s} من «{name}»"), title: t })
    }

    fn work_remind(&mut self, t: &Title) {
        let Some(r) = self.work_reminder() else { return };
        self.remind_of(t, r);
        self.work_state();
    }

    pub fn is_reminded(&self, t: &Title) -> bool {
        let (key, today) = (t.key(), details::today());
        self.diary().reminders.iter().any(|x| x.title.key() == key && x.day >= today)
    }

    /// Sets a reminder for a work, or takes back the one it has.
    pub fn remind_of(&mut self, t: &Title, r: Reminder) {
        let key = t.key();
        let had = self.diary().reminders.iter().any(|x| x.title.key() == key && x.day >= details::today());
        self.diary_change(|d| d.reminders.retain(|x| x.title.key() != key && x.day >= details::today()));
        let id = key.bytes().fold(7i32, |h, b| h.wrapping_mul(31).wrapping_add(i32::from(b)));
        if had {
            tablet::forget(id);
            self.toast("أُلغي التنبيه");
        } else if tablet::remind(id, &r.day, &r.text) {
            self.toast(&format!("سيصل التنبيه في {}", arabic::day(&r.day)));
            self.diary_change(|d| d.reminders.push(r));
        } else {
            self.toast("تعذّر ضبط التنبيه على هذا الجهاز");
        }
    }

    // ------------------------------------------------------------ pictures and clips

    fn work_tab(&mut self, tab: i32) {
        self.works.tab = tab;
        let Some(e) = &self.works.extras else { return };
        let shot = |name: &str, kind: &str| Shot { picture: Image::default(), state: 0, name: name.into(), kind: kind.into() };
        let list: Vec<Shot> = match tab {
            1 => e.scenes.iter().map(|_| shot("", "")).collect(),
            2 => e.posters.iter().map(|_| shot("", "")).collect(),
            3 => e.logos.iter().map(|_| shot("", "")).collect(),
            _ => e.clips.iter().filter(|c| c.trailer == (tab == 0)).map(|c| shot(&c.name, &c.kind)).collect(),
        };
        // The width of a card follows the tab, so the tab comes first.
        self.desk(|d| {
            d.set_seeing(-1);
            d.set_tab(tab);
        });
        self.works.shots.set_vec(list);
    }

    fn work_shot(&self, at: usize) -> Option<String> {
        let e = self.works.extras.as_ref()?;
        match self.works.tab {
            1 => e.scenes.get(at).cloned(),
            2 => e.posters.get(at).cloned(),
            3 => e.logos.get(at).cloned(),
            t => e.clips.iter().filter(|c| c.trailer == (t == 0)).nth(at).map(|c| c.key.clone()),
        }
    }

    fn work_need_shot(&mut self, at: usize) {
        let (Some(path), tab, Some(f)) = (self.work_shot(at), self.works.tab, crate::title::films(self.settings.translate)) else { return };
        if self.works.shots.row_data(at).is_none_or(|s| s.state != 0) {
            return;
        }
        let (url, w, h) = match tab {
            1 => (f.picture(Some(path.clone()), "w780"), 290.0, 163.0),
            2 => (f.picture(Some(path.clone()), "w342"), 132.0, 198.0),
            3 => (f.picture(Some(path.clone()), "w500"), 0.0, 0.0),
            _ => (Some(format!("https://i.ytimg.com/vi/{path}/mqdefault.jpg")), 290.0, 163.0),
        };
        let done = move |app: &mut App, p: Option<Image>| {
            if let (true, Some(mut s)) = (app.works.tab == tab && app.work_shot(at).as_deref() == Some(path.as_str()), app.works.shots.row_data(at)) {
                s.state = if p.is_some() { 1 } else { 2 };
                s.picture = p.unwrap_or_default();
                app.works.shots.set_row_data(at, s);
            }
        };
        if tab == 3 {
            return self.whole_picture(url.into_iter().collect(), 500, done);
        }
        let (w, h) = (self.pixels(w), self.pixels(h));
        self.ask_picture(url.into_iter().collect(), w, h, 0.0, done);
    }

    /// A picture as it is, with nothing cut away.
    fn whole_picture(&self, urls: Vec<String>, size: u32, done: impl FnOnce(&mut App, Option<Image>) + Send + 'static) {
        let done = Box::new(move |p: Option<mawj_core::picture::Pixels>| on_screen(move |app| done(app, p.map(to_image))));
        self.pictures.ask(crate::pictures::Job { urls, width: size, height: size, radius: 0.0, whole: true, done });
    }

    fn work_open_shot(&mut self, at: usize) {
        if matches!(self.works.tab, 1..=3) {
            return self.work_see(at);
        }
        let Some(key) = self.work_shot(at) else { return };
        if !tablet::open_page(&format!("https://www.youtube.com/watch?v={key}")) {
            self.toast("تعذّر فتح الفيديو");
        }
    }

    fn work_see(&mut self, at: usize) {
        let (Some(path), Some(f), Some(ui)) = (self.work_shot(at), crate::title::films(self.settings.translate), self.ui.upgrade()) else { return };
        self.desk(|d| {
            d.set_large_ready(false);
            d.set_seeing(at as i32);
        });
        let size = ui.window().size().width.clamp(640, 1920);
        let url = f.picture(Some(path.clone()), if self.works.tab == 1 { "w1280" } else { "w780" });
        self.whole_picture(url.into_iter().collect(), size, move |app, p| {
            let same = app.desk(|d| d.get_seeing()) == Some(at as i32) && app.work_shot(at).as_deref() == Some(path.as_str());
            if let (true, Some(p)) = (same, p) {
                app.desk(|d| {
                    d.set_large(p);
                    d.set_large_ready(true);
                });
            }
        });
    }

    fn work_save(&mut self) {
        let at = self.desk(|d| d.get_seeing()).unwrap_or(-1);
        let (Some(path), Some(f)) = (usize::try_from(at).ok().and_then(|at| self.work_shot(at)), crate::title::films(self.settings.translate)) else { return };
        let (Some(folder), Some(url)) = (tablet::gallery(), f.picture(Some(path.clone()), "original")) else { return self.toast("تعذّر الوصول إلى مجلد الصور") };
        self.toast("تُحفظ الصورة…");
        let net = self.net.clone();
        self.rt.spawn(async move {
            let done = match net.get(&url, 60 << 20).await {
                Ok(b) => std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(folder.join(format!("Mawj-{}", path.trim_start_matches('/'))), b)).is_ok(),
                Err(_) => false,
            };
            on_screen(move |app| app.toast(if done { "حُفظت الصورة في معرض الصور" } else { "تعذّر حفظ الصورة" }));
        });
    }

    // ------------------------------------------------------------ who is behind it

    fn work_need_firm(&mut self, at: usize) {
        let Some(m) = self.works.extras.as_ref().and_then(|e| e.firms.get(at)).cloned() else { return };
        let Some(url) = m.logo.clone().filter(|_| self.works.firms.row_data(at).is_some_and(|f| f.state == 0)) else { return };
        self.whole_picture(vec![url], 300, move |app, p| {
            let same = app.works.extras.as_ref().and_then(|e| e.firms.get(at)) == Some(&m);
            if let (true, Some(p), Some(mut f)) = (same, p, app.works.firms.row_data(at)) {
                (f.logo, f.state) = (p, 1);
                app.works.firms.set_row_data(at, f);
            }
        });
    }

    fn work_open_firm(&mut self, at: usize) {
        let (Some(m), Some(f)) = (self.works.extras.as_ref().and_then(|e| e.firms.get(at)).cloned(), crate::title::films(self.settings.translate)) else { return };
        let series = m.channel || self.title_now().is_some_and(|t| t.kind != "movie");
        self.works.titles.clear();
        self.works.posters.set_vec(Vec::new());
        let Maker { id, name, channel, .. } = m;
        self.work_open(POSTERS, &name, "");
        let number = self.works.number;
        self.desk(|d| {
            d.set_busy(true);
            d.set_about(if channel { "أشهر ما عرضته" } else { "أشهر أعمالها" }.into());
        });
        let net = self.net.clone();
        self.rt.spawn(async move {
            let got = f.made_by(&net, id, channel, series).await;
            on_screen(move |app| {
                if app.works.number != number {
                    return;
                }
                let list = got.unwrap_or_default();
                app.desk(|d| {
                    d.set_busy(false);
                    d.set_line(if list.is_empty() { "تعذّر جلب الأعمال الآن. تُرجى المحاولة لاحقاً." } else { "" }.into());
                });
                app.works.posters.set_vec(list.iter().map(card).collect::<Vec<_>>());
                app.works.titles = list;
            });
        });
    }

    fn work_need_poster(&mut self, at: usize) {
        let Some(t) = self.works.titles.get(at) else { return };
        if self.works.posters.row_data(at).is_none_or(|c| c.state != 0) {
            return;
        }
        let id = t.key();
        let width = self.pixels(self.ui.upgrade().map_or(150.0, |ui| ui.get_card_width()));
        self.ask_picture(crate::poster_urls(t), width, width * 3 / 2, 14.0, move |app, p| {
            if let (true, Some(mut c)) = (app.works.titles.get(at).map(Title::key) == Some(id), app.works.posters.row_data(at)) {
                c.state = if p.is_some() { 1 } else { 2 };
                c.poster = p.unwrap_or_default();
                app.works.posters.set_row_data(at, c);
            }
        });
    }

    fn work_open_poster(&mut self, at: usize) {
        let Some(t) = self.works.titles.get(at).cloned() else { return };
        self.work_shut();
        self.open_title(t);
    }

    // ------------------------------------------------------------ slips

    fn work_slips(&mut self, heading: &str, slips: Vec<Slip>, acts: Vec<Vec<Act>>, line: &str) {
        self.works.acts = acts;
        self.desk(|d| d.set_slips(model(slips)));
        self.work_open(SLIPS, heading, line);
    }

    fn work_open_review(&mut self, at: usize) {
        let Some(r) = self.works.extras.as_ref().and_then(|e| e.reviews.get(at)).cloned() else { return };
        let side = [r.score.map(|s| format!("★ {s} من 10")), Some(arabic::day(&r.day))].into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
        self.works.deeper = false;
        let own = arabic_text(&r.text);
        let acts: &[&str] = if own { &[] } else { &["ترجمة"] };
        self.work_slips("رأي مشاهد", vec![slip(&r.who, &side, &r.text, acts)], vec![if own { Vec::new() } else { vec![Act::Translate(r.text.clone())] }], "قد يكشف الرأي أحداثاً من العمل. المصدر: TMDB");
    }

    fn work_open_story(&mut self, at: usize) {
        let Some((e, d)) = self.title.episode(at).zip(self.title.details.as_ref()) else { return };
        let side = [e.rating.map(|r| format!("★ {r:.1}")), e.minutes.map(|m| format!("{m} دقيقة")), e.released.as_deref().and_then(|r| r.get(..10)).map(arabic::day)].into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
        let text = e.overview.clone().unwrap_or("لا تتوفر قصة لهذه الحلقة.".into());
        let foreign = e.overview.is_some() && !arabic_text(&text) && self.settings.translate;
        let _ = d;
        let heading = format!("الموسم {} · الحلقة {}", e.season, e.number);
        let head = self.said_name(&e.title);
        self.works.deeper = false;
        let acts: &[&str] = if foreign { &["ترجمة"] } else { &[] };
        self.work_slips(&heading, vec![slip(&head, &side, &text, acts)], vec![if foreign { vec![Act::Translate(text.clone())] } else { Vec::new() }], "");
    }

    fn work_slip_act(&mut self, at: usize, n: usize) {
        let Some(a) = self.works.acts.get(at).and_then(|a| a.get(n)).cloned() else { return };
        match a {
            Act::Page(p) => {
                if !tablet::open_page(&p) {
                    self.toast("تعذّر فتح الصفحة");
                }
            }
            Act::Key => {
                self.work_shut();
                if let Some(ui) = self.ui.upgrade() {
                    ui.invoke_to_key();
                }
            }
            Act::Uncover => self.work_book(true),
            Act::Forget(i) => self.work_forget_mark(i),
            Act::Translate(text) => {
                let Some(secret) = self.said.secret() else { return self.work_needs_key() };
                self.desk(|d| d.set_busy(true));
                let (net, number) = (self.net.clone(), self.works.number);
                self.rt.spawn(async move {
                    let ask = format!("ترجم هذا النص إلى العربية الفصحى ترجمة أمينة، وأعد الترجمة وحدها:\n{text}");
                    let q = Question { manner: "أنت مترجم.", before: &[], ask: &ask, picture: None, search: false, json: false };
                    let got = mate::ask(&net, &crate::said::server(), &secret, &q).await;
                    on_screen(move |app| {
                        if app.works.number != number {
                            return;
                        }
                        let slips = app.desk(|d| {
                            d.set_busy(false);
                            d.get_slips()
                        });
                        match (got, slips) {
                            (Ok(told), Some(slips)) => {
                                if let Some(mut s) = slips.row_data(at) {
                                    s.text = told.trim().into();
                                    s.arabic = true;
                                    s.acts = ModelRc::default();
                                    slips.set_row_data(at, s);
                                }
                            }
                            (Err(t), _) => app.toast(&crate::mate::says(&t)),
                            _ => {}
                        }
                    });
                });
            }
        }
    }

    fn work_needs_key(&mut self) {
        let deeper = self.works.deeper;
        self.work_slips("المزيد عن العمل", vec![slip("يلزم مفتاح Gemini", "", "هذا القسم يعمل بمفتاح Gemini، وهو مجاني من Google، ويُضاف مرة واحدة ويبقى على هذا الجهاز.", &["إضافة المفتاح"])], vec![vec![Act::Key]], "");
        self.works.deeper = deeper;
    }

    // ------------------------------------------------------------ more about the work

    fn work_more(&mut self) {
        let marks = self.title_now().map(|t| self.cinema.tools.marks.iter().filter(|m| m.content_id == t.id).count()).unwrap_or(0);
        let mut tiles = vec![("الموسيقى التصويرية", 0), ("مواقع التصوير", 1), ("هل تعلم؟", 2), ("بين الكتاب والشاشة", 3), ("أين يُعرض رسمياً؟", 4), ("دليل المحتوى للأهل", 5), ("ملاحظاتي", 6), ("شوهد خارج موج", 7)];
        if marks > 0 {
            tiles.push(("العلامات المحفوظة", 8));
        }
        self.desk(|d| d.set_tiles(model(tiles.into_iter().map(|t| Chip { label: t.0.into(), id: t.1 }).collect())));
        self.work_open(MORE, "المزيد عن العمل", "بعض الأقسام يجيب عنها Gemini، وقد لا تكون دقيقة دائماً.");
    }

    /// The work as a question names it.
    fn work_line(&self) -> String {
        let Some(t) = self.title_now() else { return String::new() };
        format!("«{}»{}{}", t.name, t.year.as_deref().map(|y| format!(" ({y})")).unwrap_or_default(), if t.kind == "movie" { "، فيلم" } else { "، مسلسل" })
    }

    fn work_tile(&mut self, id: i32) {
        self.works.deeper = true;
        let w = self.work_line();
        let Some(t) = self.title_now().cloned() else { return };
        match id {
            0 => self.work_ask("ost", "الموسيقى التصويرية", format!("اذكر الأغاني والمقطوعات المعروفة في {w} (الأغاني المرخّصة والموسيقى الرئيسية). أعد كل أغنية في سطر بهذا الشكل فقط: اسم الأغنية | الفنان | متى تُسمع (وصف قصير بلا حرق). حتى 20 سطراً، بلا مقدمة ولا خاتمة. إن لم تتوفر معلومات موثوقة فاكتب: لا تتوفر معلومات.")),
            1 => self.work_ask("places", "مواقع التصوير", format!("اذكر مواقع تصوير {w} الحقيقية. أعد كل موقع في سطر بهذا الشكل فقط: اسم المكان | المدينة، الدولة | ما الذي صُوّر فيه (بلا حرق). حتى 15 سطراً بلا مقدمة. اكتب اسم المكان كما يُبحث عنه في الخرائط. إن لم تتوفر معلومات موثوقة فاكتب: لا تتوفر معلومات.")),
            2 => self.work_ask("trivia", "هل تعلم؟", format!("اذكر ثماني معلومات ممتعة وموثوقة من خلف كواليس {w}: التصوير، الممثلون، الأرقام، المواقف. كل معلومة في سطر يبدأ بـ «• ». بدون حرق لأحداث القصة.{PLAIN}")),
            3 => self.work_book(false),
            4 => self.work_offers(),
            5 => self.work_ask("family", "دليل المحتوى للأهل", format!("قدّم دليلاً مختصراً للأهل عن محتوى {w}. لكل بند سطر يبدأ بـ «• » فيه المستوى (لا يوجد، خفيف، متوسط، شديد) مع توضيح قصير بلا حرق: العنف والدماء، الألفاظ، المشاهد غير اللائقة والإيحاءات، المشاهد المخيفة، التدخين والكحول والمخدرات. ثم سطر أخير: العمر المناسب المقترح.{PLAIN}")),
            6 => {
                let text = self.diary().notes.get(&t.key()).cloned().unwrap_or_default();
                self.desk(|d| d.set_text(text.into()));
                self.work_open(NOTE, "ملاحظاتي", "تُحفظ على هذا الجهاز وحده.");
            }
            7 => {
                let at = self.diary().elsewhere.get(&t.key()).and_then(|p| PLACES.iter().position(|x| x == p)).map_or(-1, |i| i as i32);
                self.desk(|d| d.set_place(at));
                self.work_open(ELSEWHERE, "شوهد خارج موج", if t.kind == "movie" { "يُسجَّل الفيلم مشاهَداً مع مكان مشاهدته. وضغطة ثانية على المكان نفسه تلغي التسجيل." } else { "يُسجَّل مكان مشاهدة المسلسل. وضغطة ثانية على المكان نفسه تلغي التسجيل." });
            }
            _ => self.work_marks(),
        }
    }

    fn work_book(&mut self, sure: bool) {
        let w = self.work_line();
        if !sure {
            return self.work_slips("بين الكتاب والشاشة", vec![slip("قد يكشف هذا القسم أحداثاً من القصة", "", "يذكر الفروق بين الكتاب والعمل المصوَّر، ومنها ما يتعلق بالنهاية.", &["عرض المقارنة"])], vec![vec![Act::Uncover]], "");
        }
        self.work_ask("book", "بين الكتاب والشاشة", format!("هل {w} مقتبس من رواية أو كتاب أو قصة مصوّرة؟ إن لم يكن مقتبساً فاكتب سطراً واحداً: «العمل ليس مقتبساً من كتاب». وإن كان مقتبساً: اذكر اسم الكتاب ومؤلفه وسنة نشره، ثم أهم الفروق بين الكتاب والعمل المصوَّر في نقاط تبدأ بـ «• » (الشخصيات، الأحداث، النهاية)، ثم سطراً عن أيهما يُنصح به أولاً.{PLAIN}"));
    }

    fn work_offers(&mut self) {
        let Some(e) = &self.works.extras else {
            return self.work_slips("أين يُعرض رسمياً؟", Vec::new(), Vec::new(), "لم تصل معلومات العمل بعد. تُرجى المحاولة بعد قليل.");
        };
        let slips: Vec<Slip> = e.offers.iter().map(|(how, who)| slip(&who.join("، "), how, "", &[])).collect();
        let line = if slips.is_empty() { "لا تتوفر معلومات عن عرضه رسمياً في هذا البلد حالياً." } else { "المصدر: TMDB و JustWatch، بحسب بلد الجهاز." };
        self.work_slips("أين يُعرض رسمياً؟", slips, Vec::new(), line);
    }

    /// One question about the work. An answer is kept, so it is asked once.
    fn work_ask(&mut self, what: &str, heading: &str, ask: String) {
        let Some(secret) = self.said.secret() else { return self.work_needs_key() };
        self.work_slips(heading, Vec::new(), Vec::new(), "");
        let number = self.works.number;
        self.desk(|d| d.set_busy(true));
        let (key, what) = (format!("asked:1:{what}:{}", self.work_key()), what.to_string());
        let (net, disk) = (self.net.clone(), self.pages_disk.clone());
        self.rt.spawn(async move {
            let kept = disk.get_newer(&key, ANSWERS).and_then(|b| String::from_utf8(b).ok());
            let got = match kept {
                Some(t) => Ok(t),
                None => {
                    let q = Question { manner: "أنت خبير بالأفلام والمسلسلات. لا تذكر إلا ما تثق بصحته.", before: &[], ask: &ask, picture: None, search: true, json: false };
                    let got = mate::ask(&net, &crate::said::server(), &secret, &q).await;
                    if let Ok(t) = &got {
                        if t.chars().count() > 40 {
                            disk.put(&key, t.as_bytes());
                        }
                    }
                    got
                }
            };
            on_screen(move |app| {
                if app.works.number == number {
                    app.work_told(&what, got.map_err(|t| crate::mate::says(&t)));
                }
            });
        });
    }

    fn work_told(&mut self, what: &str, got: Result<String, String>) {
        let mut acts: Vec<Vec<Act>> = Vec::new();
        let (slips, line) = match got {
            Err(e) => (Vec::new(), e),
            Ok(t) => {
                let lines: Vec<&str> = t.lines().map(|l| l.trim().trim_start_matches(['•', '-', '*', ' ']).trim()).filter(|l| !l.is_empty()).collect();
                let split: Vec<Vec<&str>> = lines.iter().filter(|l| l.contains('|')).map(|l| l.split('|').map(str::trim).collect()).collect();
                let slips = if matches!(what, "ost" | "places") && !split.is_empty() {
                    split
                        .iter()
                        .map(|p| {
                            let part = |i: usize| p.get(i).copied().unwrap_or("");
                            let q = encode(format!("{} {}", part(0), part(1)).trim());
                            if what == "ost" {
                                acts.push(vec![Act::Page(format!("https://play.anghami.com/search/{q}")), Act::Page(format!("https://open.spotify.com/search/{q}")), Act::Page(format!("https://www.youtube.com/results?search_query={q}"))]);
                                slip(part(0), part(1), part(2), &["أنغامي", "سبوتيفاي", "يوتيوب"])
                            } else {
                                acts.push(vec![Act::Page(format!("https://www.google.com/maps/search/?api=1&query={q}"))]);
                                slip(part(0), part(1), part(2), &["على الخريطة"])
                            }
                        })
                        .collect()
                } else {
                    lines.iter().map(|l| slip("", "", l, &[])).collect()
                };
                (slips, "المصدر: Gemini، وقد لا تكون كل المعلومات دقيقة.".to_string())
            }
        };
        self.works.acts = acts;
        self.desk(|d| {
            d.set_busy(false);
            d.set_slips(model(slips));
            d.set_line(line.into());
        });
    }

    fn work_place(&mut self, at: usize) {
        let (Some(t), Some(place)) = (self.title_now().cloned(), PLACES.get(at)) else { return };
        let key = t.key();
        let same = self.diary().elsewhere.get(&key).is_some_and(|p| p == place);
        self.diary_change(|d| {
            if same { d.elsewhere.remove(&key); } else { d.elsewhere.insert(key, place.to_string()); }
        });
        if t.kind == "movie" {
            self.me.progress.retain(|p| !(p.content_id == t.id && p.duration == SEEN));
            if !same {
                watching::record(&mut self.me.progress, Progress { content_id: t.id.clone(), content_type: t.kind.clone(), video_id: t.id.clone(), position: SEEN, duration: SEEN, last_watched: now(), ..Default::default() });
            }
            self.save_me();
            self.build_going();
        }
        self.desk(|d| d.set_place(if same { -1 } else { at as i32 }));
        self.toast(if same { "أُلغي التسجيل" } else { "سُجّلت المشاهدة" });
    }

    fn work_marks(&mut self) {
        let id = self.title_now().map(|t| t.id.clone()).unwrap_or_default();
        let list: Vec<(usize, &mawj_core::marks::Mark)> = self.cinema.tools.marks.iter().enumerate().filter(|m| m.1.content_id == id).collect();
        let slips = list.iter().map(|(_, m)| slip(if m.line.is_empty() { "علامة" } else { &m.line }, &format!("{}  ·  {}", m.title, crate::cinema::time_label(m.at)), "", &["حذف"])).collect();
        let acts = list.iter().map(|(i, _)| vec![Act::Forget(*i)]).collect();
        let line = if list.is_empty() { "لا توجد علامات محفوظة" } else { "الرجوع إلى أي علامة يكون من أدوات موج في المشغل." };
        self.work_slips("العلامات المحفوظة", slips, acts, line);
    }

    fn work_forget_mark(&mut self, at: usize) {
        if at < self.cinema.tools.marks.len() {
            self.cinema.tools.marks.remove(at);
            self.save_marks();
        }
        self.work_marks();
    }
}


#[cfg(test)]
mod tests {
    #[test]
    fn days_go_on() {
        assert_eq!(super::later_day("2026-12-25", 0).as_deref(), Some("2026-12-25"));
        assert_eq!(super::later_day("2026-12-25", 10).as_deref(), Some("2027-01-04"));
        assert_eq!(super::later_day("2028-02-28", 1).as_deref(), Some("2028-02-29"));
    }
}
