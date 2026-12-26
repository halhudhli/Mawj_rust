//! «أدوات موج»: what the player can do besides playing — sound and colours, skipping, marks, the
//! sleep timer, timing subtitles by ear, and the lists these need.

use crate::cinema::{Request, Shown, ADDED};
use crate::{later, on_screen, tablet, App, Choice};
use mawj_core::details;
use mawj_core::marks::{self, Mark};
use mawj_core::settings::LOOKS;
use mawj_core::skip::{self, Part, Segment};
use mawj_core::subtitles::ENCODINGS;
use mawj_player::{Command, Picture};
use slint::{ModelRc, SharedString, VecModel};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum List {
    #[default]
    None,
    Encoding,
    Picture,
    Sound,
    Marks,
    Chapters,
    Episodes,
    Sleep,
    Screens,
    Wallpaper,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Sleep {
    In(Duration, Instant),
    AtEnd,
}

/// What belongs to the film on screen; a new source starts it afresh, apart from the timer.
#[derive(Default)]
pub struct Tools {
    list: List,
    pub encoding: usize,
    sleep: Option<Sleep>,
    segments: Vec<Segment>,
    skipped: Vec<i64>,
    loop_from: Option<f64>,
    loop_to: Option<f64>,
    heard: Option<f64>,
    saw: Option<f64>,
    pub marks: Vec<Mark>,
    /// Where to start instead of where it was left: a mark in another episode.
    pub start_at: Option<f64>,
}

const SLEEPS: &[u64] = &[15, 30, 45, 60, 90, 120];
const DELETE_ALL: i32 = -2;

pub fn wire(ui: &crate::MainWindow) {
    ui.on_film_tool(|i| later(move |app| app.use_tool(i)));
    ui.on_film_list_pick(|i| later(move |app| app.pick_from_list(i)));
    ui.on_film_look(|i| later(move |app| app.pick_look(i)));
    ui.on_film_color_step(|which, by| later(move |app| app.color_step(which, by)));
    ui.on_film_skip_part(|| later(|app| app.skip_part()));
    ui.on_film_level(|kind| {
        if kind == 2 {
            return tablet::brightness();
        }
        let mut boost = 0.0;
        crate::with_app(|app| boost = app.cinema.boost);
        tablet::volume() + boost
    });
    ui.on_film_set_level(|kind, to| later(move |app| app.set_level(kind, to)));
    ui.on_film_ear(|what| later(move |app| app.by_ear(what)));
    ui.on_film_float(|| later(|app| app.float_film()));
    let looks: Vec<SharedString> = LOOKS.iter().map(|l| l.0.into()).collect();
    ui.set_film_looks(ModelRc::new(VecModel::from(looks)));
}

fn choice(id: i32, title: impl Into<SharedString>, sub: impl Into<SharedString>, on: bool) -> Choice {
    Choice { id, title: title.into(), sub: sub.into(), on, ..Default::default() }
}

impl App {
    /// A new source: nothing timed or looped on the last one holds here.
    pub fn renew_tools(&mut self, r: &Request) {
        let t = &mut self.cinema.tools;
        t.segments.clear();
        t.skipped.clear();
        (t.loop_from, t.loop_to, t.heard, t.saw) = (None, None, None, None);
        self.send_picture();
        self.send_sound();
        self.film_send(Command::Boost(100 + (self.cinema.boost * 100.0) as i64));
        self.show_tools();
        tablet::float(false, self.settings.float_on_leave);
        if !self.settings.skip_button && !self.settings.skip_alone {
            return;
        }
        let (net, id, place, number) = (self.net.clone(), r.title.id.clone(), r.place, self.cinema.number);
        self.rt.spawn(async move {
            let found = skip::find(&net, &id, place).await;
            on_screen(move |app| {
                if app.cinema.number == number {
                    app.cinema.tools.segments = found;
                }
            });
        });
    }

    fn segments(&self) -> Vec<Segment> {
        let n = &self.cinema.news;
        let mut out = self.cinema.tools.segments.clone();
        let chapters: Vec<(f64, String)> = n.chapters.iter().map(|c| (c.time, c.title.clone())).collect();
        for s in skip::from_chapters(&chapters, n.duration) {
            if !out.iter().any(|o| o.part == s.part) {
                out.push(s);
            }
        }
        out
    }

    /// Where the closing credits begin: the next episode is offered from there on.
    pub fn credits_at(&self) -> Option<f64> {
        self.segments().iter().find(|s| s.part == Part::Credits).map(|s| s.start)
    }

    fn segment_now(&self) -> Option<Segment> {
        let at = self.cinema.news.position;
        let next = self.cinema.next.is_some();
        self.segments().into_iter().find(|s| at >= s.start && at < s.end - 1.5 && !(s.part == Part::Credits && next))
    }

    fn skip_part(&mut self) {
        if let Some(s) = self.segment_now() {
            self.film_seek(s.end);
        }
    }

    /// Called with every piece of news from the player.
    pub fn tools_tick(&mut self) {
        let now = self.segment_now();
        if let (Some(s), true, true) = (now, self.settings.skip_alone, self.cinema.news.loaded) {
            // Once only: going back into the opening by hand is a wish to see it.
            let key = s.start as i64;
            if s.part != Part::Credits && !self.cinema.tools.skipped.contains(&key) {
                self.cinema.tools.skipped.push(key);
                self.film_seek(s.end);
                self.toast(if s.part == Part::Recap { "جرى تخطي الملخص" } else { "جرى تخطي المقدمة" });
            }
        }
        if let Some(ui) = self.ui.upgrade() {
            let label = now.filter(|_| self.settings.skip_button && self.cinema.news.loaded).map_or("", |s| s.part.label());
            ui.set_film_skip_label(label.into());
        }
        self.sleep_tick();
        self.show_tools();
    }

    fn sleep_tick(&mut self) {
        let n = &self.cinema.news;
        let running = n.loaded && !n.paused && !n.busy;
        let ends = match &mut self.cinema.tools.sleep {
            None => return,
            Some(Sleep::AtEnd) => n.duration > 60.0 && (n.ended || n.position >= n.duration - 2.0),
            Some(Sleep::In(left, seen)) => {
                // Only watching counts; a pause does not use the time up.
                if running {
                    *left = left.saturating_sub(seen.elapsed().min(Duration::from_secs(5)));
                }
                *seen = Instant::now();
                left.is_zero()
            }
        };
        if ends {
            self.cinema.tools.sleep = None;
            self.film_send(Command::Pause(true));
            self.toast("انتهى مؤقت النوم");
        }
        self.show_tools();
    }

    // ------------------------------------------------------------ the sheet

    pub fn show_tools(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (s, t, n) = (&self.settings, &self.cinema.tools, &self.cinema.news);
        let yes = |b: bool| if b { "مفعّل" } else { "" }.to_string();
        let count = |n: usize| if n > 0 { n.to_string() } else { String::new() };
        let look = LOOKS.get(s.look).map_or("", |l| l.0);
        let own = s.colors() != [0; 5];
        let sounds = [s.clear_speech, s.night_sound, s.even_sound, s.wide_sound].iter().filter(|b| **b).count();
        let kept = t.marks.iter().filter(|m| self.cinema.request.as_ref().is_some_and(|r| r.title.id == m.content_id)).count();
        let sleep = match t.sleep {
            None => String::new(),
            Some(Sleep::AtEnd) => "نهاية العرض".into(),
            Some(Sleep::In(left, _)) => format!("{} د", left.as_secs().div_ceil(60)),
        };
        let looped = match (t.loop_from, t.loop_to) {
            (Some(_), None) => "تُحدَّد النهاية",
            (Some(_), Some(_)) => "يتكرر الآن",
            _ => "",
        };
        let episodes = self.cinema.request.as_ref().and_then(|r| self.known_details(&r.title.id)).map_or(0, |d| d.episodes.len());
        let added = matches!(self.cinema.shown, Shown::Added(_));
        // The order is that of the tiles in player.slint: state, lit, out of reach.
        let all: Vec<(String, bool, bool)> = vec![
            (String::new(), false, self.cinema.shown == Shown::Nothing),
            (ENCODINGS.get(t.encoding).map_or("", |e| e.1).split(' ').next().unwrap_or("").into(), t.encoding > 0, !added),
            (count(self.cinema.found.len()), false, false),
            (if s.look == 0 && own { "يدوي".into() } else { look.into() }, own, false),
            (yes(s.smooth_colors || s.sharp || s.match_rate || s.smooth_motion), s.smooth_colors || s.sharp || s.match_rate || s.smooth_motion, false),
            (yes(sounds > 0), sounds > 0, false),
            (yes(s.clear_speech), s.clear_speech, false),
            (yes(s.night_sound), s.night_sound, false),
            (if s.hardware { "عتادي" } else { "برمجي" }.into(), !s.hardware, false),
            (String::new(), false, false),
            (count(kept), false, kept == 0),
            (String::new(), false, n.line.is_empty()),
            (looped.into(), t.loop_from.is_some(), false),
            (String::new(), false, false),
            (count(n.chapters.len()), false, n.chapters.len() < 2),
            (count(episodes), false, episodes < 2),
            (String::new(), false, false),
            (sleep, t.sleep.is_some(), false),
            (String::new(), false, false),
            (if n.height > 0 { format!("{}×{}", n.width, n.height) } else { String::new() }, false, false),
            (String::new(), false, false),
            (String::new(), true, self.cinema.request.is_none()),
            (String::new(), false, self.cinema.request.is_none()),
            (String::new(), false, self.live_on()),
            (self.moment_busy().filter(|b| b.starts_with("يستمع")).unwrap_or("").into(), false, !added || self.live_on()),
            (if self.is_aboard() { format!("على متنها {}", self.aboard()) } else { String::new() }, self.is_aboard(), self.live_on() || self.cinema.request.is_none()),
            (self.moment_busy().filter(|b| b.starts_with("تُجهَّز")).unwrap_or("").into(), false, self.live_on()),
            (String::new(), false, false),
        ];
        // Told many times a minute, so nothing is touched unless it changed.
        let states: Vec<SharedString> = all.iter().map(|a| a.0.as_str().into()).collect();
        let flags: Vec<i32> = all.iter().map(|a| a.1 as i32 + 2 * a.2 as i32).collect();
        if !same(&ui.get_film_tool_states(), &states) {
            ui.set_film_tool_states(ModelRc::new(VecModel::from(states)));
        }
        if !same(&ui.get_film_tool_flags(), &flags) {
            ui.set_film_tool_flags(ModelRc::new(VecModel::from(flags)));
        }
    }

    fn use_tool(&mut self, i: i32) {
        let Some(ui) = self.ui.upgrade() else { return };
        let list = match i {
            0 => {
                (self.cinema.tools.heard, self.cinema.tools.saw) = (None, None);
                ui.set_film_panel(8);
                self.show_ear();
                return;
            }
            1 => List::Encoding,
            2 => {
                self.find_subtitles();
                ui.set_film_panel(1);
                return;
            }
            3 => {
                ui.set_film_panel(7);
                self.show_colors();
                return;
            }
            4 => List::Picture,
            5 => List::Sound,
            6 | 7 => return self.flip_sound(i - 6),
            8 => {
                let on = !self.settings.hardware;
                self.set_option(10, on);
                return self.show_tools();
            }
            9 | 11 => return self.keep_mark(i == 11),
            10 => List::Marks,
            12 => return self.next_loop(),
            13 => return self.take_shot(),
            14 => List::Chapters,
            15 => List::Episodes,
            16 => return self.leave_film(),
            17 => List::Sleep,
            18 => return self.open_elsewhere(),
            19 => {
                ui.set_film_panel(5);
                return;
            }
            21 => return self.mate_about_film(),
            22 => {
                ui.set_film_panel(0);
                return self.mate_subtitle();
            }
            23 => return self.subtitle_from_file(),
            24 => return self.subtitle_align(),
            25 => return self.ship_open(),
            26 => return self.take_gif(),
            27 => List::Wallpaper,
            _ => {
                ui.set_film_panel(0);
                return self.film_again();
            }
        };
        self.open_list(list);
    }

    pub fn open_list(&mut self, list: List) {
        self.cinema.tools.list = list;
        self.show_list();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_film_panel(6);
        }
    }

    /// News for a list that may have been closed, or changed for another, since.
    pub fn show_list_if(&self, list: List) {
        if self.cinema.tools.list == list {
            self.show_list();
        }
    }

    // ------------------------------------------------------------ the lists

    fn show_list(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (s, t, n) = (&self.settings, &self.cinema.tools, &self.cinema.news);
        let r = self.cinema.request.as_ref();
        let (title, hint, items): (&str, &str, Vec<Choice>) = match t.list {
            List::None => return,
            List::Encoding => (
                "ترميز الترجمة",
                "يُغيَّر إن ظهرت الحروف رموزاً",
                ENCODINGS.iter().enumerate().map(|(i, e)| choice(i as i32, e.1, "", i == t.encoding)).collect(),
            ),
            List::Picture => (
                "تحسين الصورة",
                "يزيد عمل الجهاز والبطارية",
                vec![
                    choice(0, "تنعيم تدرّج الألوان", "يخفي الخطوط في السماء والمشاهد المعتمة", s.smooth_colors),
                    choice(1, "تكبير أوضح", "حدود أنقى للمصادر الأقل من دقة الشاشة", s.sharp),
                    choice(2, "مطابقة معدل الإطارات", "تعرض الشاشة عدد إطارات الفيلم نفسه فلا تتقطع الحركة، من أندرويد 11", s.match_rate),
                    choice(3, "حركة أنعم", "إطارات بين إطارات الفيلم، ويستهلك بطارية أكثر", s.smooth_motion),
                ],
            ),
            List::Sound => (
                "تحسين الصوت",
                "تعمل معاً أو كلٌّ على حدة",
                vec![
                    choice(0, "توضيح الحوار", "يرفع الكلام فوق الموسيقى", s.clear_speech),
                    choice(1, "صوت ليلي", "يخفض الأصوات العالية المفاجئة", s.night_sound),
                    choice(2, "موازنة الصوت", "مستوى متقارب طوال العرض", s.even_sound),
                    choice(3, "صوت محيطي للسماعات", "اتساع أكبر حول الرأس", s.wide_sound),
                ],
            ),
            List::Marks => {
                let id = r.map(|r| r.title.id.as_str()).unwrap_or("");
                let mut out: Vec<Choice> = t
                    .marks
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| m.content_id == id)
                    .map(|(i, m)| {
                        let at = crate::cinema::time_label(m.at);
                        let name = if m.line.is_empty() { at.clone() } else { m.line.replace('\n', " ") };
                        let sub = [if m.line.is_empty() { "" } else { at.as_str() }, m.title.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join("  ·  ");
                        choice(i as i32, name, sub, false)
                    })
                    .collect();
                if !out.is_empty() {
                    out.push(choice(DELETE_ALL, "حذف علامات هذا العمل", "", false));
                }
                ("العلامات", "بالضغط يُنتقل إلى اللحظة", out)
            }
            List::Chapters => {
                let now = n.chapters.iter().rposition(|c| c.time <= n.position + 0.5);
                let name = |i: usize, t: &str| if t.trim().is_empty() { format!("الفصل {}", i + 1) } else { t.to_string() };
                ("الفصول", "", n.chapters.iter().enumerate().map(|(i, c)| choice(i as i32, name(i, &c.title), crate::cinema::time_label(c.time), now == Some(i))).collect())
            }
            List::Episodes => {
                let today = details::today();
                let list = r.and_then(|r| self.known_details(&r.title.id)).map(|d| {
                    d.episodes
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| e.season > 0)
                        .map(|(i, e)| {
                            let place = Some((e.season, e.number));
                            let seen = self.me.progress.iter().find(|p| r.is_some_and(|r| r.title.id == p.content_id) && p.season.zip(p.episode) == place);
                            let mut c = choice(i as i32, format!("{}  {}", e.number, e.title), format!("الموسم {}  ·  الحلقة {}", e.season, e.number), r.is_some_and(|r| r.place == place));
                            c.mark = if !e.is_out(&today) { "لم تُعرض" } else if seen.is_some_and(|p| p.done()) { "شوهدت" } else { "" }.into();
                            c
                        })
                        .collect()
                });
                ("الحلقات", "", list.unwrap_or_default())
            }
            List::Sleep => {
                let mut out: Vec<Choice> = SLEEPS.iter().map(|m| choice(*m as i32, format!("{m} دقيقة"), "", false)).collect();
                out.insert(0, choice(0, "نهاية العرض", "يتوقف عند آخر الفيلم أو الحلقة", t.sleep == Some(Sleep::AtEnd)));
                out.insert(0, choice(-1, "بدون", "", t.sleep.is_none()));
                ("مؤقت النوم", "يُحسب وقت المشاهدة وحده", out)
            }
            List::Wallpaper => (
                "خلفية للجهاز",
                "المشهد الظاهر الآن دون ترجمة",
                vec![choice(1, "الشاشة الرئيسية", "", false), choice(2, "شاشة القفل", "", false), choice(3, "الشاشتان", "", false)],
            ),
            List::Screens => ("البث للشاشة", "الشاشات على شبكة المنزل نفسها", self.screens_list()),
        };
        ui.set_film_list_at(items.iter().position(|c| c.on).unwrap_or(0) as i32);
        ui.set_film_list_empty(if t.list == List::Screens { self.screens_empty() } else { "لا يوجد شيء بعد" }.into());
        ui.set_film_list_title(title.into());
        ui.set_film_list_hint(hint.into());
        ui.set_film_list(ModelRc::new(VecModel::from(items)));
    }

    fn pick_from_list(&mut self, id: i32) {
        let at = id.max(0) as usize;
        let mut close = true;
        match self.cinema.tools.list {
            List::None => {}
            List::Encoding => {
                self.cinema.tools.encoding = at;
                if let Shown::Added(i) = self.cinema.shown {
                    self.pick_subtitle(ADDED + i as i32, true);
                }
                close = false;
            }
            List::Picture => {
                let s = &mut self.settings;
                match at {
                    0 => s.smooth_colors = !s.smooth_colors,
                    1 => s.sharp = !s.sharp,
                    2 => s.match_rate = !s.match_rate,
                    _ => s.smooth_motion = !s.smooth_motion,
                }
                self.send_picture();
                self.send_motion();
                self.save_settings();
                close = false;
            }
            List::Sound => {
                self.flip_sound(id);
                close = false;
            }
            List::Marks if id == DELETE_ALL => {
                let content = self.cinema.request.as_ref().map(|r| r.title.id.clone()).unwrap_or_default();
                self.cinema.tools.marks.retain(|m| m.content_id != content);
                self.save_marks();
            }
            List::Marks => self.go_to_mark(at),
            List::Chapters => {
                if let Some(t) = self.cinema.news.chapters.get(at).map(|c| c.time) {
                    self.film_seek(t);
                }
            }
            List::Episodes => self.go_to_episode(at),
            List::Screens => self.pick_screen(id),
            List::Wallpaper => self.take_wallpaper(id),
            List::Sleep => {
                self.cinema.tools.sleep = match id {
                    -1 => None,
                    0 => Some(Sleep::AtEnd),
                    m => Some(Sleep::In(Duration::from_secs(m as u64 * 60), Instant::now())),
                };
            }
        }
        if close {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_film_panel(0);
            }
        } else {
            self.show_list();
        }
        self.show_tools();
    }

    fn go_to_episode(&mut self, at: usize) {
        let Some(r) = self.cinema.request.clone() else { return };
        let Some(e) = self.known_details(&r.title.id).and_then(|d| d.episodes.get(at)).cloned() else { return };
        if !e.is_out(&details::today()) {
            return self.toast("لم تُعرض هذه الحلقة بعد");
        }
        if r.place != Some((e.season, e.number)) {
            self.film_go(Request { title: r.title, place: Some((e.season, e.number)), id: e.id, name: e.title });
        }
    }

    // ------------------------------------------------------------ marks

    fn keep_mark(&mut self, line: bool) {
        let (Some(r), n) = (self.cinema.request.clone(), &self.cinema.news) else { return };
        if line && n.line.is_empty() {
            return self.toast("لا توجد عبارة ظاهرة الآن");
        }
        let place = r.place.map(|(s, e)| format!("م{s} ح{e}")).unwrap_or_default();
        let mark = Mark { content_id: r.title.id.clone(), video_id: r.id.clone(), title: place, at: n.position, line: if line { n.line.clone() } else { String::new() }, work: self.said_name(&r.title.name), series: r.place.is_some() };
        self.cinema.tools.marks.push(mark);
        self.save_marks();
        self.show_tools();
        self.toast(if line { "حُفظت العبارة" } else { "وُضعت علامة هنا" });
    }

    pub fn save_marks(&self) {
        let (dir, all) = (self.dir.clone(), self.cinema.tools.marks.clone());
        self.rt.spawn_blocking(move || marks::save(&dir, &all));
    }

    fn go_to_mark(&mut self, at: usize) {
        let (Some(m), Some(r)) = (self.cinema.tools.marks.get(at).cloned(), self.cinema.request.clone()) else { return };
        if m.video_id == r.id {
            return self.film_seek(m.at);
        }
        let place = self.known_details(&r.title.id).and_then(|d| d.episodes.iter().position(|e| e.id == m.video_id));
        if let Some(i) = place {
            self.cinema.tools.start_at = Some(m.at);
            self.go_to_episode(i);
        }
    }

    // ------------------------------------------------------------ the moment

    fn next_loop(&mut self) {
        let at = self.moment();
        let t = &mut self.cinema.tools;
        let said = match (t.loop_from, t.loop_to) {
            (Some(from), None) if at > from + 1.0 => {
                t.loop_to = Some(at);
                "يتكرر المقطع، وبالضغط مرة أخرى يتوقف التكرار"
            }
            (None, _) => {
                t.loop_from = Some(at);
                "بداية المقطع هنا، ثم يُضغط الزر عند نهايته"
            }
            _ => {
                (t.loop_from, t.loop_to) = (None, None);
                "توقف التكرار"
            }
        };
        let (from, to) = (t.loop_from, t.loop_to);
        self.film_send(if to.is_some() { Command::Loop(from, to) } else { Command::Loop(None, None) });
        if let (Some(from), Some(_)) = (from, to) {
            // The film is already past the end just marked, and only crossing it turns back.
            self.film_seek(from);
        }
        self.show_tools();
        self.toast(said);
    }

    fn take_shot(&mut self) {
        let Some(folder) = tablet::gallery() else { return self.toast("تعذّر الوصول إلى مجلد الصور") };
        let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let path = folder.join(format!("Mawj-{seconds}.jpg"));
        let _ = std::fs::create_dir_all(&folder);
        self.film_send(Command::Shot(path.clone()));
        slint::Timer::single_shot(Duration::from_millis(2500), move || {
            let good = std::fs::metadata(&path).is_ok_and(|m| m.len() > 0);
            crate::with_app(|app| app.toast(if good { "حُفظت اللقطة في معرض الصور" } else { "تعذّر حفظ اللقطة" }));
        });
    }

    fn open_elsewhere(&mut self) {
        let Some(s) = self.cinema.playing.clone() else { return };
        if s.torrent.is_some() {
            return self.toast("يُشاهد التورنت في موج فقط");
        }
        self.film_send(Command::Pause(true));
        self.save_place();
        if !s.url.as_deref().is_some_and(tablet::open_elsewhere) {
            self.toast("لا يوجد مشغّل آخر يفتح هذا المصدر");
        }
    }

    fn float_film(&mut self) {
        tablet::float(true, self.settings.float_on_leave);
    }

    // ------------------------------------------------------------ sound and picture

    fn flip_sound(&mut self, which: i32) {
        let s = &mut self.settings;
        let dial = match which {
            0 => &mut s.clear_speech,
            1 => &mut s.night_sound,
            2 => &mut s.even_sound,
            _ => &mut s.wide_sound,
        };
        *dial = !*dial;
        self.send_sound();
        self.save_settings();
        self.show_tools();
    }

    pub fn send_sound(&self) {
        let s = &self.settings;
        let chain: Vec<&str> = [
            (s.clear_speech, "lavfi=[equalizer=f=1800:t=q:w=1.2:g=6]"),
            (s.night_sound, "lavfi=[acompressor=threshold=0.1:ratio=4:attack=5:release=200:makeup=2]"),
            (s.even_sound, "lavfi=[dynaudnorm=f=500:g=31:p=0.9:m=8]"),
            (s.wide_sound, "lavfi=[extrastereo=m=1.35]"),
        ]
        .into_iter()
        .filter(|f| f.0)
        .map(|f| f.1)
        .collect();
        self.film_send(Command::Sound(chain.join(",")));
    }

    pub fn send_picture(&self) {
        let s = &self.settings;
        let [brightness, contrast, saturation, gamma, warmth] = s.colors();
        self.film_send(Command::Picture(Picture { brightness, contrast, saturation, gamma, warmth, smooth_colors: s.smooth_colors, sharp: s.sharp, folder: self.dir.join("programs") }));
    }

    /// How the pictures follow one another on this screen.
    pub fn send_motion(&self) {
        let s = &self.settings;
        let rate = self.cinema.news.rate;
        tablet::frame_rate(if s.match_rate && rate > 10.0 { rate as f32 } else { 0.0 });
        self.film_send(Command::Smooth(s.smooth_motion.then(tablet::refresh)));
    }

    fn show_colors(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let s = &self.settings;
        ui.set_film_look_now(s.look as i32);
        ui.set_film_look_hint(LOOKS.get(s.look).map_or("", |l| l.1).into());
        let own: Vec<i32> = vec![s.brightness, s.contrast, s.saturation, s.gamma, s.warmth];
        ui.set_film_colors(ModelRc::new(VecModel::from(own)));
    }

    fn pick_look(&mut self, i: i32) {
        self.settings.look = i.max(0) as usize;
        self.colors_changed();
    }

    fn color_step(&mut self, which: i32, by: i32) {
        let s = &mut self.settings;
        let dial = match which {
            0 => &mut s.brightness,
            1 => &mut s.contrast,
            2 => &mut s.saturation,
            3 => &mut s.gamma,
            4 => &mut s.warmth,
            _ => {
                (s.brightness, s.contrast, s.saturation, s.gamma, s.warmth) = (0, 0, 0, 0, 0);
                return self.colors_changed();
            }
        };
        *dial = (*dial + 2 * by).clamp(-50, 50);
        self.colors_changed();
    }

    fn colors_changed(&mut self) {
        self.send_picture();
        self.show_colors();
        self.show_tools();
        self.save_settings();
    }

    /// Brightness, or loudness: up to 1 is the tablet's own volume, and from there to 2 is extra.
    fn set_level(&mut self, kind: i32, to: f32) {
        if kind == 2 {
            return tablet::set_brightness(to.clamp(0.01, 1.0));
        }
        tablet::set_volume(to.min(1.0));
        let boost = (to - 1.0).clamp(0.0, 1.0);
        if boost != self.cinema.boost {
            self.cinema.boost = boost;
            self.film_send(Command::Boost(100 + (boost * 100.0) as i64));
        }
    }

    // ------------------------------------------------------------ «المزامنة بالسمع»

    /// The film's time this very moment, not when it was last told.
    fn moment(&self) -> f64 {
        let n = &self.cinema.news;
        let since = if n.paused || n.busy { 0.0 } else { self.cinema.news_at.elapsed().as_secs_f64().min(1.0) * n.speed.max(0.1) };
        n.position + since
    }

    fn by_ear(&mut self, what: i32) {
        let at = self.moment();
        let t = &mut self.cinema.tools;
        if what == 0 { t.heard = Some(at) } else { t.saw = Some(at) }
        if let (Some(heard), Some(saw)) = (t.heard, t.saw) {
            (t.heard, t.saw) = (None, None);
            if (heard - saw).abs() < 60.0 {
                self.cinema.delay = ((self.cinema.delay + heard - saw) * 100.0).round() / 100.0;
                self.send_look();
            }
        }
        self.show_ear();
    }

    fn show_ear(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let t = &self.cinema.tools;
        ui.set_film_ear_state(if t.heard.is_some() { 1 } else if t.saw.is_some() { 2 } else { 0 });
        ui.set_film_ear_note(
            match (t.heard, t.saw) {
                (Some(_), _) => "سُجّل السماع. يُضغط «ظهرت» عند ظهور الترجمة.".to_string(),
                (_, Some(_)) => "سُجّل الظهور. يُضغط «سُمعت» عند سماع الجملة.".to_string(),
                _ if self.cinema.delay == 0.0 => "الآن: متزامنة".to_string(),
                _ => format!("الآن: \u{200e}{:+.2}\u{200f} ثانية", self.cinema.delay),
            }
            .into(),
        );
    }
}

fn same<T: PartialEq + Clone + 'static>(model: &ModelRc<T>, list: &[T]) -> bool {
    use slint::Model;
    model.row_count() == list.len() && model.iter().zip(list).all(|(a, b)| a == *b)
}
