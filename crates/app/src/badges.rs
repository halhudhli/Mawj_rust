//! The badges of the sources: our own written ones, or pictures from a list the owner added.

use crate::pictures::Job;
use crate::{later, on_screen, tablet, App, Badge, BadgeList};
use mawj_core::badges::{self, List, Ready, Rule, MOST};
use mawj_core::streams::Stream;
use slint::{Color, Image, ModelRc, Timer, TimerMode, VecModel};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const HIGH: f32 = 20.0;
const WIDE: f32 = 92.0;
/// More than these on one line would only be clipped.
const LINE: usize = 9;

/// The list that is on. Its rules are made ready away from the screen, the first time they are needed.
#[derive(Default)]
pub struct Active {
    list: Option<List>,
    ready: OnceLock<Ready>,
}

impl Active {
    /// Which rules each source meets, in the order they came.
    pub fn of(&self, streams: &[Stream]) -> Vec<Vec<usize>> {
        let Some(list) = &self.list else { return Vec::new() };
        let ready = self.ready.get_or_init(|| badges::ready(Some(list)));
        streams.iter().map(|s| ready.of(s, list)).collect()
    }
}

enum Drawn {
    Asked,
    Here(Image, f32),
    /// It could not be read, so its name is written.
    Missing,
}

#[derive(Default)]
pub struct Badges {
    lists: Vec<List>,
    pub active: Arc<Active>,
    pictures: HashMap<String, Drawn>,
    sample: Vec<usize>,
    soon: Timer,
    busy: bool,
}

const SAMPLE: &str = "Film.2026.2160p.BluRay.REMUX.DV.HDR10+.TrueHD.Atmos.7.1.HEVC-Mawj.mkv";

pub fn wire(ui: &crate::MainWindow, app: &mut App) {
    app.badges.lists = std::fs::read(app.dir.join("badges.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    app.badges_ready();
    ui.on_badges_enter(|| {
        later(|app| {
            if let Some(ui) = app.ui.upgrade() {
                ui.set_badge_note("".into());
            }
            app.badges_sample();
            app.show_badges();
        })
    });
    ui.on_badge_paste(|| {
        later(|app| {
            let text = tablet::clipboard();
            let Some(ui) = app.ui.upgrade() else { return };
            match text.trim() {
                "" => ui.set_badge_note("لا يوجد رابط في الحافظة".into()),
                t => {
                    ui.set_badge_text(t.into());
                    ui.set_badge_note("".into());
                }
            }
        })
    });
    ui.on_badge_add(|url| later(move |app| app.badge_add(&url)));
    ui.on_badge_pick(|i| {
        later(move |app| {
            app.badges.lists.iter_mut().enumerate().for_each(|(n, l)| l.on = n as i32 == i);
            app.badges_changed();
        })
    });
    ui.on_badge_drop(|i| {
        later(move |app| {
            if (i as usize) < app.badges.lists.len() {
                app.badges.lists.remove(i as usize);
                app.badges_changed();
            }
        })
    });
}

fn colour(c: u32) -> Color {
    Color::from_argb_encoded(c)
}

fn model(mut of: Vec<Badge>) -> ModelRc<Badge> {
    of.truncate(LINE);
    // Laid out from left to right, so the first is given last.
    of.reverse();
    ModelRc::new(VecModel::from(of))
}

fn written(text: &str) -> Badge {
    Badge { text: text.into(), of: badges::kind(text) as i32, ..Default::default() }
}

fn place(url: &str) -> String {
    let mut parts = url.split("://").nth(1).unwrap_or(url).split('/');
    let host = parts.next().unwrap_or("");
    let file = parts.next_back().and_then(|f| f.split('?').next()).unwrap_or("");
    if file.is_empty() { host.into() } else { format!("{host}/…/{file}") }
}

impl App {
    fn badges_ready(&mut self) {
        self.badges.active = Arc::new(Active { list: self.badges.lists.iter().find(|l| l.on).cloned(), ready: OnceLock::new() });
    }

    fn badges_changed(&mut self) {
        self.badges_ready();
        self.badges.sample.clear();
        let (dir, lists) = (self.dir.clone(), self.badges.lists.clone());
        self.rt.spawn_blocking(move || {
            if let Ok(b) = serde_json::to_vec(&lists) {
                if let Err(e) = mawj_core::cache::write_whole(&dir.join("badges.json"), &b) {
                    log::error!("badges: {e}");
                }
            }
        });
        self.badges_sample();
        self.show_badges();
        self.show_settings();
    }

    pub fn badges_line(&self) -> String {
        match &self.badges.active.list {
            Some(l) => format!("من القائمة: {}", place(&l.url)),
            None => "شارات موج المكتوبة".into(),
        }
    }

    /// What the list makes of a source that has everything.
    fn badges_sample(&mut self) {
        let active = self.badges.active.clone();
        if active.list.is_none() || !self.badges.sample.is_empty() {
            return;
        }
        // Something to see at once, until the rules have answered.
        self.badges.sample = (0..active.list.as_ref().map_or(0, |l| l.rules.len().min(6))).collect();
        self.rt.spawn_blocking(move || {
            let s = Stream { name: SAMPLE.into(), ..Default::default() };
            let marks = active.of(&[s]).pop().unwrap_or_default();
            on_screen(move |app| {
                if !marks.is_empty() && Arc::ptr_eq(&active, &app.badges.active) {
                    app.badges.sample = marks;
                    app.show_badges();
                }
            });
        });
    }

    fn show_badges(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let lists: Vec<BadgeList> = self
            .badges
            .lists
            .iter()
            .map(|l| BadgeList { name: place(&l.url).into(), about: mawj_core::shelf::count(l.rules.len(), "شارة واحدة", "شارتان", "شارات", "شارة").into(), on: l.on })
            .collect();
        ui.set_badge_full(lists.len() >= MOST);
        ui.set_badge_lists(ModelRc::new(VecModel::from(lists)));
        ui.set_badge_busy(self.badges.busy);
        ui.set_badge_written(model(["Dolby Vision", "HDR10+", "Atmos", "7.1", "REMUX", "HEVC", "ترجمة عربية"].map(written).into()));
        let sample = if self.badges.active.list.is_some() { self.badges.sample.clone() } else { Vec::new() };
        let of = self.badges_drawn(&sample);
        ui.set_badge_sample(model(of));
    }

    fn badge_add(&mut self, url: &str) {
        let Some(ui) = self.ui.upgrade() else { return };
        let url = url.trim().to_string();
        if self.badges.busy {
            return;
        }
        if !(url.starts_with("https://") || url.starts_with("http://")) || url.len() < 12 {
            return ui.set_badge_note("يبدأ الرابط بـ https://".into());
        }
        if self.badges.lists.iter().any(|l| l.url == url) {
            return ui.set_badge_note("هذه القائمة مضافة من قبل".into());
        }
        if self.badges.lists.len() >= MOST {
            return;
        }
        self.badges.busy = true;
        ui.set_badge_note("".into());
        self.show_badges();
        let net = self.net.clone();
        self.rt.spawn(async move {
            let got = match net.text(&url).await {
                Ok(body) => tokio::task::spawn_blocking(move || badges::read(&url, &body)).await.unwrap_or(Err("تعذّرت قراءة القائمة")),
                Err(e) => {
                    log::error!("badges: {e}");
                    Err("تعذّر الوصول إلى الرابط")
                }
            };
            on_screen(move |app| {
                app.badges.busy = false;
                let Some(ui) = app.ui.upgrade() else { return };
                match got {
                    Ok(l) => {
                        app.badges.lists.iter_mut().for_each(|x| x.on = false);
                        app.badges.lists.push(l);
                        ui.set_badge_text("".into());
                        ui.set_badge_note("أُضيفت القائمة، وتظهر شاراتها على المصادر".into());
                        app.badges_changed();
                    }
                    Err(e) => {
                        ui.set_badge_note(e.into());
                        app.show_badges();
                    }
                }
            });
        });
    }

    // ------------------------------------------------------------ on a source

    /// The pictures of a list where it knows the source, and our own written ones otherwise.
    pub fn badges_of(&mut self, id: i32, s: &Stream) -> ModelRc<Badge> {
        let marks = self.cinema.marks.get(&id).cloned().unwrap_or_default();
        let mut of = self.badges_drawn(&marks);
        if of.is_empty() {
            of = s.tags.iter().map(|t| written(t)).collect();
        }
        of.truncate(LINE - 1);
        if s.arabic {
            of.push(written("ترجمة عربية"));
        }
        model(of)
    }

    fn badges_drawn(&mut self, marks: &[usize]) -> Vec<Badge> {
        let active = self.badges.active.clone();
        let Some(list) = &active.list else { return Vec::new() };
        marks.iter().filter_map(|i| list.rules.get(*i)).take(LINE).map(|r| self.badge(r)).collect()
    }

    fn badge(&mut self, r: &Rule) -> Badge {
        let plain = Badge { text: r.name.as_str().into(), of: 2, ..Default::default() };
        if r.picture.is_empty() {
            return plain;
        }
        match self.badges.pictures.get(&r.picture) {
            Some(Drawn::Here(p, wide)) => return Badge { picture: p.clone(), pictured: true, wide: *wide, fill: colour(r.fill), line: colour(r.line), ..plain },
            Some(_) => return plain,
            None => {}
        }
        self.badges.pictures.insert(r.picture.clone(), Drawn::Asked);
        let (width, height, url) = (self.pixels(WIDE), self.pixels(HIGH), r.picture.clone());
        let done = Box::new(move |p: Option<mawj_core::picture::Pixels>| {
            on_screen(move |app| {
                let drawn = p.map_or(Drawn::Missing, |p| {
                    let wide = p.width as f32 / p.height.max(1) as f32 * HIGH;
                    Drawn::Here(crate::to_image(p), wide)
                });
                app.badges.pictures.insert(url, drawn);
                // Many come together, and the lines are written once for them all.
                if !app.badges.soon.running() {
                    app.badges.soon.start(TimerMode::SingleShot, Duration::from_millis(160), || {
                        later(|app| {
                            let Some(ui) = app.ui.upgrade() else { return };
                            if ui.get_layer() == 4 {
                                app.show_sources();
                            } else if ui.get_badges_open() {
                                app.show_badges();
                            }
                        })
                    });
                }
            })
        });
        self.pictures.ask(Job { urls: vec![r.picture.clone()], width, height, radius: -1.0, whole: true, done });
        plain
    }
}
