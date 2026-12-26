//! «حسابي»: opened from the picture at the top of the rail.

use crate::person::{counted, COUNT_WORKS};
use crate::{later, on_screen, tablet, App, Land, Mine as Desk, MoodMonth, Rung};
use mawj_core::cache::write_whole;
use mawj_core::harvest::{self, Facts, Harvest, Local, Mark, Span, Watched};
use mawj_core::model::Title;
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use std::collections::HashMap;
use std::rc::Rc;

pub const MONTHS: [&str; 12] = ["يناير", "فبراير", "مارس", "أبريل", "مايو", "يونيو", "يوليو", "أغسطس", "سبتمبر", "أكتوبر", "نوفمبر", "ديسمبر"];
/// Beyond these the oldest are counted by their number and usual length alone.
const LEARNED: usize = 400;

#[derive(Default)]
pub struct Mine {
    /// By the id of the work; kept on the device, because they do not change.
    facts: HashMap<String, Facts>,
    loaded: bool,
    unknown: std::collections::HashSet<String>,
    /// What the account knows of this profile.
    watched: Vec<Watched>,
    of: Option<i32>,
    marks: Vec<Mark>,
    span: i32,
    learning: u64,
    harvest: Harvest,
    faces: Rc<VecModel<Rung>>,
    left: Rc<VecModel<Rung>>,
    left_works: Vec<Title>,
    scene: String,
    /// The account has told what this profile watched.
    fetched: bool,
}

pub fn wire(ui: &crate::MainWindow, app: &App) {
    let desk = ui.global::<Desk>();
    desk.set_faces(app.mine.faces.clone().into());
    desk.set_left(app.mine.left.clone().into());
    ui.on_show_mine(|| later(|app| app.mine_open()));
    desk.on_back(|| later(|app| app.mine_close()));
    desk.on_pick_span(|i| {
        later(move |app| {
            app.mine.span = i;
            app.mine_show();
        })
    });
    desk.on_pick_mode(|m| {
        later(move |app| {
            app.settings.enter_mode(m as u32);
            app.save_settings();
            app.apply_settings();
            app.mine_modes();
            const SAID: [&str; 5] = ["عادت الصورة والصوت كما كانا", "وضع السهرة", "وضع السماعة", "وضع السفر", "وضع هدوء الليل"];
            app.toast(SAID[app.settings.mode.min(4) as usize]);
        })
    });
    desk.on_people(|| {
        later(|app| {
            app.mine_close();
            app.show_account();
        })
    });
    desk.on_settings(|| {
        later(|app| {
            app.mine_close();
            if let Some(ui) = app.ui.upgrade() {
                ui.invoke_to_settings();
            }
        })
    });
    desk.on_ask(|i| later(move |app| app.mine_ask(i)));
    desk.on_share(|| later(|app| app.mine_share()));
    desk.on_open_top(|| later(|app| app.mine_top()));
    desk.on_open_star(|| later(|app| app.mine_face(0)));
    desk.on_need_face(|i| later(move |app| app.mine_need_face(i as usize)));
    desk.on_open_face(|i| later(move |app| app.mine_face(i as usize)));
    desk.on_need_left(|i| later(move |app| app.mine_need_left(i as usize)));
    desk.on_open_left(|i| {
        later(move |app| {
            if let Some(t) = app.mine.left_works.get(i as usize).cloned() {
                app.open_title(t);
            }
        })
    });
    desk.on_open_maker(|i| {
        later(move |app| {
            if let Some((p, _)) = app.mine.harvest.directors.get(i as usize).cloned() {
                app.open_person(p.name, p.photo, String::new(), Some(format!("tmdb:{}", p.film)));
            }
        })
    });
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub fn local(ms: i64) -> Local {
    let at = (ms / 1000) as libc::time_t;
    // SAFETY: localtime_r writes only into `t`.
    let t = unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        libc::localtime_r(&at, &mut t);
        t
    };
    Local { year: t.tm_year + 1900, month: t.tm_mon + 1, day: t.tm_mday, hour: t.tm_hour, days: (ms / 1000 + t.tm_gmtoff as i64).div_euclid(86_400) }
}

fn hour_name(h: usize) -> String {
    let part = match h {
        0..=4 => "بعد منتصف الليل",
        5..=11 => "صباحاً",
        12..=16 => "ظهراً",
        17..=19 => "مساءً",
        _ => "ليلاً",
    };
    format!("{} {part}", if h.is_multiple_of(12) { 12 } else { h % 12 })
}

/// «6 ساعات و20 دقيقة», or minutes when it is less than an hour.
fn long(minutes: f64) -> String {
    let m = minutes.round() as usize;
    match (m / 60, m % 60) {
        (0, m) => counted(m, ["دقيقة واحدة", "دقيقتان", "دقائق", "دقيقة", "دقيقة"]),
        (h, m) => {
            let hours = counted(h, ["ساعة", "ساعتان", "ساعات", "ساعة", "ساعة"]);
            if m >= 10 && h < 10 { format!("{hours} و{m} د") } else { hours }
        }
    }
}

fn bars(all: impl Iterator<Item = (String, usize)>) -> Vec<Land> {
    let all: Vec<(String, usize)> = all.take(6).collect();
    let most = all.iter().map(|x| x.1).max().unwrap_or(1).max(1) as f32;
    all.into_iter().map(|(name, n)| Land { name: name.into(), count: n.to_string().into(), part: n as f32 / most }).collect()
}

const EPISODES: [&str; 5] = ["حلقة واحدة", "حلقتان", "حلقات", "حلقة", "حلقة"];
const FILMS: [&str; 5] = ["فيلم واحد", "فيلمان", "أفلام", "فيلماً", "فيلم"];

impl Mine {
    /// Its length is known, or known to be unknown.
    pub fn knows(&self, id: &str) -> bool {
        self.facts.contains_key(id) || self.unknown.contains(id)
    }

    pub fn minutes(&self, id: &str) -> Option<i64> {
        self.facts.get(id)?.minutes.filter(|m| *m > 0)
    }

    pub fn name_of(&self, id: &str) -> Option<String> {
        self.facts.get(id).map(|f| f.name.clone()).filter(|n| !n.is_empty())
    }

    /// Each work that was watched, the latest first.
    pub fn watched_works(&self) -> Vec<Title> {
        let mut seen = std::collections::HashSet::new();
        self.marks
            .iter()
            .filter(|m| seen.insert(&m.id))
            .filter_map(|m| {
                let f = self.facts.get(&m.id)?;
                Some(Title { id: m.id.clone(), kind: if m.series { "series" } else { "movie" }.into(), name: f.name.clone(), poster: f.poster.clone(), background: f.background.clone(), year: f.year.map(|y| y.to_string()), ..Default::default() })
            })
            .collect()
    }

    /// The day each work was begun, as 2026-12-26.
    pub fn first_times(&self) -> Vec<(String, String)> {
        let mut first: HashMap<&str, i64> = HashMap::new();
        for m in self.marks.iter().filter(|m| m.at > 86_400_000) {
            let slot = first.entry(&m.id).or_insert(m.at);
            *slot = (*slot).min(m.at);
        }
        first.into_iter().filter_map(|(id, at)| Some((self.name_of(id)?, mawj_core::details::day_of(local(at).days)))).collect()
    }

    /// The faces seen most, with their photographs.
    pub fn known_faces(&self) -> Vec<(String, String)> {
        self.harvest.actors.iter().filter_map(|(p, _)| Some((p.name.clone(), p.photo.clone()?))).take(12).collect()
    }
}

impl App {
    fn mine_desk<T>(&self, f: impl FnOnce(Desk) -> T) -> Option<T> {
        self.ui.upgrade().map(|ui| f(ui.global::<Desk>()))
    }

    fn mine_modes(&self) {
        let mode = self.settings.mode as i32;
        self.mine_desk(|d| d.set_mode(mode));
    }

    /// What this tablet knows of the works, and the marks of this profile.
    pub fn mine_load(&mut self) {
        if !self.mine.loaded {
            self.mine.loaded = true;
            self.mine.facts = std::fs::read(self.dir.join("deeds.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        }
        let who = self.me.profile.as_ref().map(|p| p.profile_index);
        if self.mine.of != who {
            self.mine.of = who;
            self.mine.fetched = false;
            self.mine.watched.clear();
            self.mine.scene.clear();
            self.mine_desk(|d| d.set_scene_ready(false));
        }
        self.mine.marks = harvest::marks(&self.me.progress, &self.mine.watched);
    }

    /// Asks the account once what this profile has watched; false when it was asked before or there is none.
    pub fn mine_fetch(&mut self, then: impl FnOnce(&mut App) + Send + 'static) -> bool {
        let (true, false, Some(profile)) = (self.account.signed_in_now(), self.mine.fetched, self.mine.of) else { return false };
        self.mine.fetched = true;
        let account = self.account.clone();
        self.rt.spawn(async move {
            let got = account.watched(profile).await;
            on_screen(move |app| {
                if app.mine.of == Some(profile) {
                    if let Ok(w) = got {
                        app.mine.watched = w;
                        app.mine_load();
                    }
                    then(app);
                }
            });
        });
        true
    }

    /// What was asked for some works, and which they were.
    pub fn mine_told(&mut self, all: Vec<(String, Option<Facts>)>, asked: Vec<String>) {
        for (id, f) in all {
            if let Some(f) = f {
                self.mine.facts.insert(id, f);
            }
        }
        for id in asked {
            if !self.mine.facts.contains_key(&id) {
                self.mine.unknown.insert(id);
            }
        }
        let (path, facts) = (self.dir.join("deeds.json"), self.mine.facts.clone());
        self.rt.spawn_blocking(move || write_whole(&path, &serde_json::to_vec(&facts).unwrap_or_default()));
    }

    fn mine_open(&mut self) {
        if self.kids_on() {
            return self.kids_way_out();
        }
        self.mine_load();
        self.mine_modes();
        let who = self.mine.of;
        let signed = self.account.signed_in_now();
        let name = self.me.profile.as_ref().map(|p| p.name.clone()).filter(|n| signed && !n.is_empty()).unwrap_or_else(|| "حسابي".into());
        self.mine_desk(|d| {
            d.set_name(name.into());
            d.set_signed(signed);
            d.set_open(true);
        });
        self.mine_show();
        self.mine_learn();
        self.mine.fetched |= signed;
        if let (true, Some(profile)) = (signed, who) {
            let account = self.account.clone();
            self.rt.spawn(async move {
                let got = account.watched(profile).await;
                on_screen(move |app| match got {
                    Ok(w) if app.mine.fetched && app.mine.of == Some(profile) && w != app.mine.watched => {
                        app.mine.watched = w;
                        app.mine_show();
                        app.mine_learn();
                    }
                    Ok(_) => {}
                    Err(e) => log::info!("the watched list did not come: {e:?}"),
                });
            });
        }
    }

    pub fn mine_close(&mut self) {
        self.mine.learning += 1;
        self.mine_desk(|d| d.set_open(false));
    }

    /// Asks once for what is not known yet of the works that were watched.
    fn mine_learn(&mut self) {
        let Some(films) = crate::title::films(self.settings.translate) else { return };
        self.mine.learning += 1;
        let turn = self.mine.learning;
        let mut missing: Vec<(String, bool)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for m in &self.mine.marks {
            if seen.insert(m.id.clone()) && seen.len() <= LEARNED && !self.mine.facts.contains_key(&m.id) && !self.mine.unknown.contains(&m.id) {
                missing.push((m.id.clone(), m.series));
            }
        }
        let all = missing.len();
        if all == 0 {
            return;
        }
        let mut answers = {
            let _in = self.rt.enter();
            harvest::learn(&self.net, &films, missing)
        };
        self.rt.spawn(async move {
            let (mut some, mut done) = (Vec::new(), 0);
            loop {
                let next = answers.recv().await;
                let last = next.is_none();
                done += usize::from(!last);
                some.extend(next);
                // The page is drawn anew for a handful at a time.
                if last || some.len() >= 12 {
                    let (told, more) = (std::mem::take(&mut some), all - done);
                    let (tx, rx) = tokio::sync::oneshot::channel();
                    on_screen(move |app| {
                        for (id, f) in told {
                            match f {
                                Some(f) => drop(app.mine.facts.insert(id, f)),
                                None => drop(app.mine.unknown.insert(id)),
                            }
                        }
                        let here = app.mine.learning == turn;
                        if here {
                            app.mine_show();
                            app.mine_desk(|d| d.set_note(if last { String::new() } else { format!("يُجمع ما يُعرف عن الأعمال، والباقي {more}") }.into()));
                        }
                        let _ = tx.send(here);
                    });
                    if last || !rx.await.unwrap_or(false) {
                        break;
                    }
                }
            }
            on_screen(|app| {
                let (path, facts) = (app.dir.join("deeds.json"), app.mine.facts.clone());
                app.rt.spawn_blocking(move || write_whole(&path, &serde_json::to_vec(&facts).unwrap_or_default()));
            });
        });
    }

    fn mine_show(&mut self) {
        self.mine.marks = harvest::marks(&self.me.progress, &self.mine.watched);
        let span = [Span::All, Span::Month, Span::Year][self.mine.span.clamp(0, 2) as usize];
        let now = now();
        let whole = harvest::gather(&self.mine.marks, &self.mine.facts, Span::All, now, &local);
        let h = if span == Span::All { whole.clone() } else { harvest::gather(&self.mine.marks, &self.mine.facts, span, now, &local) };
        let line = format!("{}  ·  {}  ·  {}", counted(whole.films, FILMS), counted(whole.episodes, EPISODES), long(whole.hours * 60.0));
        let name = |id: &str| self.mine.facts.get(id).map(|f| f.name.clone()).filter(|n| !n.is_empty()).or_else(|| self.mine.marks.iter().find(|m| m.id == id && !m.name.is_empty()).map(|m| m.name.clone())).unwrap_or_default();
        let top = h.top.as_ref().map(|t| (name(&t.0), if t.1 { format!("{}  ·  {}", counted(t.3, EPISODES), long(t.2)) } else { long(t.2) })).unwrap_or_default();
        let days = h.hours / 24.0;
        let high = h.tide.iter().cloned().fold(0.0, f64::max);
        let tide: Vec<f32> = h.tide.iter().map(|v| if high > 0.0 { (v / high) as f32 } else { 0.0 }).collect();
        let today = local(now);
        let month = |back: usize| MONTHS[((today.month as usize + 11 + 120 - back) % 12).min(11)];
        let points = h.tide.len();
        let at_peak = h.tide.iter().position(|v| *v == high).filter(|_| high > 0.0);
        let day = |back: i64| {
            let l = local(now - back * 86_400_000);
            format!("{} {}", l.day, MONTHS[(l.month - 1).clamp(0, 11) as usize])
        };
        let said = |i: usize| if span == Span::Month { day((points - 1 - i) as i64) } else { month(points - 1 - i).to_string() };
        let (from, to) = if points > 0 { (said(0), said(points - 1)) } else { Default::default() };
        let peak = at_peak.map(|i| format!("القمة: {}  ·  {}", said(i), long(high * 60.0))).unwrap_or_default();
        let most = *h.clock.iter().max().unwrap_or(&0);
        let busy = h.clock.iter().position(|c| *c == most).filter(|_| most > 0);
        let star = h.actors.first().map(|(p, n)| Rung { name: p.name.as_str().into(), side: format!("في {}", counted(*n, ["عمل واحد", "عملين", "أعمال", "عملاً", "عمل"])).into(), ..Default::default() }).unwrap_or_default();
        let lands = h.lands.len();
        self.mine_desk(|d| {
            d.set_empty(h.works == 0);
            d.set_line(if whole.works == 0 { String::new() } else { line }.into());
            d.set_taste(harvest::taste(&whole).unwrap_or_default().into());
            d.set_span(self.mine.span);
            d.set_hours((h.hours.floor() as i64).to_string().into());
            d.set_hours_about(if days >= 1.0 { format!("ما يعادل {} على الشاطئ", counted(days.round() as usize, ["يوماً كاملاً", "يومين كاملين", "أيام", "يوماً", "يوم"])) } else { counted(h.works, COUNT_WORKS) }.into());
            d.set_top(top.0.as_str().into());
            d.set_top_about(top.1.as_str().into());
            d.set_genre(h.genre.as_ref().map_or("—".into(), |g| g.0.as_str().into()));
            d.set_genre_about(h.genre.as_ref().map(|g| format!("{}% من المشاهدة", g.1)).unwrap_or_default().into());
            d.set_evening(h.evening.map_or("—".into(), |e| long(e.0)).into());
            d.set_evening_about(h.evening.map(|e| format!("ليلة {} {}", e.1, MONTHS[(e.2 - 1).clamp(0, 11) as usize])).unwrap_or_else(|| "يظهر بعد سهرة من ساعة".into()).into());
            d.set_tide(model(tide));
            d.set_tide_head(match span { Span::Month => "المدّ يوماً بيوم", Span::Year => "مدّ السنة شهراً بشهر", Span::All => "المدّ في 12 شهراً" }.into());
            d.set_tide_from(from.into());
            d.set_tide_to(to.into());
            d.set_tide_peak(peak.into());
            d.set_star(star);
            d.set_clock(model(h.clock.iter().map(|c| *c as f32 / most.max(1) as f32).collect()));
            d.set_clock_peak(busy.map_or("—".into(), hour_name).into());
            d.set_clock_about(if busy.is_none() { "يُحسب مما شوهد على هذا الجهاز".into() } else if h.night > 0 { format!("{}% بعد منتصف الليل", h.night) } else { "لا شيء بعد منتصف الليل".to_string() }.into());
            d.set_lands_head(if lands == 0 { "حول العالم".into() } else { format!("حول العالم  ·  {}", counted(lands, ["دولة واحدة", "دولتان", "دول", "دولة", "دولة"])) }.into());
            d.set_lands(model(bars(h.lands.iter().cloned())));
            d.set_decades(model(bars(h.decades.iter().rev().map(|x| (format!("{} – {}", x.0, x.0 + 9), x.1)))));
            d.set_makers(model(bars(h.directors.iter().map(|x| (x.0.name.clone(), x.1)))));
            d.set_houses(model(bars(h.houses.iter().cloned())));
            d.set_moods(model(h.moods.iter().map(|m| MoodMonth { month: MONTHS[(m.0 - 1).clamp(0, 11) as usize].into(), mood: m.1.as_str().into() }).collect()));
        });
        // Faces that are the same stay as they are, so that nothing blinks while more is learned.
        let faces: Vec<_> = h.actors.iter().filter(|a| a.1 > 1 || h.actors.len() < 8).take(14).map(|(p, n)| Rung { name: p.name.as_str().into(), side: counted(*n, COUNT_WORKS).into(), someone: true, ..Default::default() }).collect();
        let before: Vec<(String, Image, i32)> = self.mine.faces.iter().map(|r| (r.name.to_string(), r.picture, r.state)).collect();
        self.mine.faces.set_vec(faces.into_iter().map(|mut r| {
            if let Some(b) = before.iter().find(|b| b.0 == r.name.as_str() && b.2 == 1) {
                (r.picture, r.state) = (b.1.clone(), 1);
            }
            r
        }).collect::<Vec<_>>());
        let left = harvest::left(&self.me.progress, &self.mine.watched, now);
        let works: Vec<(Title, Rung)> = left
            .into_iter()
            .take(16)
            .filter_map(|(id, series, part, days)| {
                let f = self.mine.facts.get(&id)?;
                let ago = if days < 60 { format!("منذ {}", counted(days as usize, ["يوم", "يومين", "أيام", "يوماً", "يوم"])) } else { format!("منذ {}", counted((days / 30) as usize, ["شهر", "شهرين", "أشهر", "شهراً", "شهر"])) };
                let t = Title { id, kind: if series { "series" } else { "movie" }.into(), name: f.name.clone(), poster: f.poster.clone(), background: f.background.clone(), year: f.year.map(|y| y.to_string()), ..Default::default() };
                Some((t, Rung { name: f.name.as_str().into(), side: format!("{}%  ·  {ago}", (part * 100.0) as i32).into(), ..Default::default() }))
            })
            .collect();
        if works.iter().map(|w| &w.0.id).ne(self.mine.left_works.iter().map(|t| &t.id)) {
            let (titles, rungs): (Vec<_>, Vec<_>) = works.into_iter().unzip();
            self.mine.left_works = titles;
            self.mine.left.set_vec(rungs);
        }
        self.mine.harvest = h;
        self.mine_pictures();
    }

    fn mine_pictures(&mut self) {
        let picture = |id: &str| self.mine.facts.get(id).and_then(|f| f.background.clone().or(f.poster.clone()));
        // Behind the name stands the last thing that was watched.
        let last = self.mine.marks.iter().find_map(|m| picture(&m.id));
        let size = self.ui.upgrade().map_or(1280, |ui| ui.window().size().width.clamp(640, 1600));
        if let Some(url) = last.filter(|u| *u != self.mine.scene) {
            self.mine.scene = url.clone();
            self.ask_picture(vec![url.clone()], size, size * 5 / 16, 0.0, move |app, p| {
                if let (Some(p), true) = (p, app.mine.scene == url) {
                    app.mine_desk(|d| {
                        d.set_scene(p);
                        d.set_scene_ready(true);
                    });
                }
            });
        }
        let top = self.mine.harvest.top.as_ref().and_then(|t| Some((t.0.clone(), picture(&t.0)?)));
        self.mine_desk(|d| d.set_top_ready(false));
        if let Some((id, url)) = top {
            let (w, h) = (self.pixels(420.0), self.pixels(190.0));
            self.ask_picture(vec![url], w, h, 0.0, move |app, p| {
                if let (Some(p), true) = (p, app.mine.harvest.top.as_ref().is_some_and(|t| t.0 == id)) {
                    app.mine_desk(|d| {
                        d.set_top_picture(p);
                        d.set_top_ready(true);
                    });
                }
            });
        }
        if let Some((face, _)) = self.mine.harvest.actors.first().cloned() {
            let size = self.pixels(72.0);
            self.ask_picture(face.photo.into_iter().collect(), size, size, size as f32 / 2.0, move |app, p| {
                if let (Some(p), true) = (p, app.mine.harvest.actors.first().is_some_and(|a| a.0.film == face.film)) {
                    app.mine_desk(|d| {
                        let mut s = d.get_star();
                        (s.picture, s.state) = (p, 1);
                        d.set_star(s);
                    });
                }
            });
        }
    }

    fn mine_need_face(&mut self, at: usize) {
        let name = self.mine.faces.row_data(at).filter(|r| r.state == 0).map(|r| r.name.to_string());
        let Some(name) = name else { return };
        let Some(url) = self.mine.harvest.actors.iter().find(|a| a.0.name == name).and_then(|a| a.0.photo.clone()) else { return };
        let size = self.pixels(92.0);
        self.ask_picture(vec![url], size, size, size as f32 / 2.0, move |app, p| {
            let at = app.mine.faces.iter().position(|r| r.name.as_str() == name);
            if let (Some(p), Some(at)) = (p, at) {
                if let Some(mut r) = app.mine.faces.row_data(at) {
                    (r.picture, r.state) = (p, 1);
                    app.mine.faces.set_row_data(at, r);
                }
            }
        });
    }

    fn mine_need_left(&mut self, at: usize) {
        let Some(t) = self.mine.left_works.get(at).cloned() else { return };
        let (w, h) = (self.pixels(136.0), self.pixels(200.0));
        self.ask_picture(t.poster.into_iter().collect(), w, h, 0.0, move |app, p| {
            if let (Some(p), Some(mut r), true) = (p, app.mine.left.row_data(at), app.mine.left_works.get(at).is_some_and(|x| x.id == t.id)) {
                (r.picture, r.state) = (p, 1);
                app.mine.left.set_row_data(at, r);
            }
        });
    }

    fn mine_face(&mut self, at: usize) {
        let named = self.mine.faces.row_data(at).map(|r| r.name.to_string());
        let found = named.and_then(|n| self.mine.harvest.actors.iter().find(|a| a.0.name == n)).or(self.mine.harvest.actors.first()).cloned();
        if let Some((p, _)) = found {
            self.open_person(p.name, p.photo, String::new(), Some(format!("tmdb:{}", p.film)));
        }
    }

    fn mine_top(&mut self) {
        let Some((id, series, ..)) = self.mine.harvest.top.clone() else { return };
        let f = self.mine.facts.get(&id).cloned().unwrap_or_default();
        self.open_title(Title { id, kind: if series { "series" } else { "movie" }.into(), name: f.name, poster: f.poster, background: f.background, year: f.year.map(|y| y.to_string()), ..Default::default() });
    }

    // ------------------------------------------------------------ told by the companion

    fn mine_ask(&mut self, what: i32) {
        const DAY: i64 = 86_400_000;
        let since = if what == 0 { now() - 30 * DAY } else { 0 };
        let seen = harvest::told(&self.mine.marks, &self.mine.facts, since);
        let whole = harvest::gather(&self.mine.marks, &self.mine.facts, if what == 0 { Span::Month } else { Span::All }, now(), &local);
        if whole.works == 0 {
            return self.toast("لا شيء في آخر 30 يوماً");
        }
        let numbers = format!(
            "الأعمال: {}، الأفلام المكتملة: {}، الحلقات المكتملة: {}، الساعات: {:.0}، النوع الأقرب: {}، أكثر الوجوه: {}",
            whole.works,
            whole.films,
            whole.episodes,
            whole.hours,
            whole.genre.as_ref().map_or("غير معروف", |g| &g.0),
            whole.actors.iter().take(5).map(|a| a.0.name.as_str()).collect::<Vec<_>>().join("، ")
        );
        let style = "اكتب بالعربية الفصحى بصيغة المجهول، دون مخاطبة مذكر أو مؤنث، وبلا Markdown ولا رموز نجمية ولا مقدمة. كل فقرة أو نقطة في سطر مستقل. لا تذكر عملاً شوهد إلا من القائمة.";
        let (heading, about, ask) = match what {
            0 => ("ملخص الشهر", "آخر 30 يوماً", "اكتب ملخصاً شهرياً ممتعاً لما شوهد: سطر افتتاحي، ثم الأرقام اللافتة، ثم ملاحظة عن المزاج الغالب، ثم اقتراحان لما يُشاهد بعدها مع سبب قصير لكل منهما. ستة أسطر إلى ثمانية."),
            1 => ("وصف الذوق", "من كل ما شوهد", "صف الذوق في المشاهدة: ما يتكرر من أنواع وأجواء وأزمنة ووجوه، وما يندر، وما قد يفاجئ. خمسة أسطر إلى سبعة."),
            _ => ("ما بعدها؟", "أعمال لم تُشاهد وتناسب الذوق", "اقترح ستة أعمال لم ترد في القائمة وتناسب هذا الذوق، كل عمل في سطر: الاسم وسنته، ثم نقطتان، ثم سبب قصير."),
        };
        let ask = format!("{ask}\n{style}\n\nالأرقام: {numbers}\n{seen}");
        // Told once for the same history, and not again with every visit.
        let mark = ask.bytes().fold(5381u64, |h, b| h.wrapping_mul(33) ^ u64::from(b));
        self.ask_slips(heading, about, ask, "أنت «رفيق موج»، خبير بالأفلام والمسلسلات، قريب ولطيف وموجز.", format!("asked:1:mine:{what}:{mark:x}"), what == 2);
    }

    fn mine_share(&mut self) {
        let h = &self.mine.harvest;
        let when = ["كل الوقت", "آخر 30 يوماً", "هذه السنة"][self.mine.span.clamp(0, 2) as usize];
        let mut lines = vec![format!("حصاد موج · {when}"), format!("{}، منها {} و{}", long(h.hours * 60.0), counted(h.films, FILMS), counted(h.episodes, EPISODES))];
        if let Some(name) = h.top.as_ref().and_then(|t| self.mine.facts.get(&t.0)).map(|f| f.name.clone()) {
            lines.push(format!("الأكثر مشاهدة: {name}"));
        }
        if let Some((g, part)) = &h.genre {
            lines.push(format!("النوع الأقرب: {g} ({part}%)"));
        }
        if let Some((p, n)) = h.actors.first().filter(|a| a.1 > 1) {
            lines.push(format!("الوجه الأكثر حضوراً: {}، في {}", p.name, counted(*n, ["عمل واحد", "عملين", "أعمال", "عملاً", "عمل"])));
        }
        if let Some(t) = harvest::taste(h) {
            lines.push(format!("الذوق: {t}"));
        }
        if !tablet::share(&lines.join("\n")) {
            self.toast("تعذّرت المشاركة");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!(long(380.0), "6 ساعات و20 د");
        assert_eq!(long(12.0), "12 دقيقة");
        assert_eq!(hour_name(22), "10 ليلاً");
        assert_eq!(hour_name(0), "12 بعد منتصف الليل");
        assert_eq!(bars([("أ".to_string(), 4), ("ب".to_string(), 1)].into_iter())[1].part, 0.25);
    }
}
