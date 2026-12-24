//! The title page.

use crate::cinema::Request;
use crate::{later, on_screen, row, wide, App, Chip, Someone, TitleInfo, TITLE_KEY};
use mawj_core::details::{self, Details};
use mawj_core::model::{Section, Title};
use mawj_core::{addon, arabic, watching};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use std::rc::Rc;
use std::time::Duration;

pub const KEEP: Duration = Duration::from_secs(24 * 3600);

#[derive(Default)]
pub struct TitlePage {
    /// The page on show is the last one; the others are where the back button leads.
    pub stack: Vec<Title>,
    pub details: Option<Details>,
    pub season: i32,
    /// The episode to go on with, if watching has begun.
    place: Option<(i32, i32)>,
    /// Where the details' episodes of the chosen season are.
    shown: Vec<usize>,
    episodes: Rc<VecModel<crate::Wide>>,
    cast: Rc<VecModel<Someone>>,
    pub similar: Vec<Title>,
    pub similar_rows: Rc<VecModel<crate::Row>>,
}

pub fn wire(ui: &crate::MainWindow, page: &TitlePage) {
    ui.set_title_episodes(page.episodes.clone().into());
    ui.set_title_cast(page.cast.clone().into());
    ui.set_title_similar(page.similar_rows.clone().into());
    ui.on_title_back(|| later(|app| app.title_back()));
    ui.on_title_play(|| later(|app| app.play_title()));
    ui.on_open_episode(|i| later(move |app| app.play_episode(i as usize)));
    ui.on_title_retry(|| later(|app| app.load_title()));
    ui.on_pick_season(|s| later(move |app| app.show_season(s)));
    ui.on_need_episode(|i| later(move |app| app.need_episode(i as usize)));
    ui.on_need_face(|i| later(move |app| app.need_face(i as usize)));
    ui.on_curve(|ratings, w, _| curve(&ratings.iter().collect::<Vec<f32>>(), w).into());
}

/// A soft line through the points of the chart; the first episode is at the right.
fn curve(ratings: &[f32], width: f32) -> String {
    let step = (width - 48.0) / (ratings.len().max(2) - 1) as f32;
    let at = |i: usize| (width - 24.0 - i as f32 * step, 130.0 - ratings[i] * 86.0);
    let mut out = String::new();
    for i in 0..ratings.len() {
        let (x, y) = at(i);
        if i == 0 {
            out = format!("M {x} {y}");
        } else {
            let (px, py) = at(i - 1);
            let mid = (px + x) / 2.0;
            out += &format!(" C {mid} {py}, {mid} {y}, {x} {y}");
        }
    }
    out
}

fn episode_request(d: &Details, e: &details::Episode, name: String) -> Request {
    Request { title: d.title.clone(), place: Some((e.season, e.number)), id: e.id.clone(), name }
}

fn kind_name(kind: &str) -> &str {
    match kind {
        "movie" => "فيلم",
        "series" => "مسلسل",
        other => arabic::kind(other),
    }
}

fn info(t: &Title, d: Option<&Details>, button: String) -> TitleInfo {
    let count = d.map(|d| d.seasons().iter().filter(|s| **s > 0).count()).unwrap_or(0);
    let line: Vec<String> = [
        Some(kind_name(&t.kind).to_string()),
        (count > 0).then(|| arabic::seasons(count)),
        t.year.as_deref().map(arabic::years),
    ]
    .into_iter()
    .flatten()
    .collect();
    let genres: Vec<&str> = t.genres.iter().take(3).map(|g| arabic::genre(g)).collect();
    let facts: Vec<String> = [(!genres.is_empty()).then(|| genres.join("، ")), t.runtime.as_deref().and_then(arabic::runtime)].into_iter().flatten().collect();
    TitleInfo {
        name: t.name.as_str().into(),
        line: line.join("  ·  ").into(),
        rating: t.rating.clone().unwrap_or_default().into(),
        facts: facts.join("  ·  ").into(),
        // The mark keeps «16+» from turning into «+16» inside Arabic.
        age: d.and_then(|d| d.age.as_ref()).map(|a| format!("\u{200e}{a}")).unwrap_or_default().into(),
        about: t.description.clone().unwrap_or_default().into(),
        button: button.into(),
        crew: d
            .filter(|d| !d.directors.is_empty())
            .map(|d| format!("إخراج: {}", d.directors.iter().take(3).cloned().collect::<Vec<_>>().join("، ")))
            .unwrap_or_default()
            .into(),
    }
}

impl App {
    pub fn open_title(&mut self, t: Title) {
        if self.title.stack.is_empty() {
            self.finder.again = None;
        }
        self.show_kept(&t);
        self.title.stack.push(t);
        self.person_sync();
        self.load_title();
    }

    pub fn title_now(&self) -> Option<&Title> {
        self.title.details.as_ref().map(|d| &d.title).or(self.title.stack.last())
    }

    pub fn title_back(&mut self) {
        if self.person_back() {
            return;
        }
        self.title.stack.pop();
        self.person_sync();
        if let Some(t) = self.title.stack.last().cloned() {
            self.show_kept(&t);
        }
        if self.title.stack.is_empty() {
            self.title.details = None;
            if let Some(ui) = self.ui.upgrade() {
                ui.set_layer(0);
            }
            self.finder_again();
        } else {
            self.load_title();
        }
    }

    pub fn on_title(&self) -> bool {
        !self.title.stack.is_empty()
    }

    pub fn known_details(&self, id: &str) -> Option<&Details> {
        self.title.details.as_ref().filter(|d| d.title.id == id)
    }

    fn play_title(&mut self) {
        let Some(d) = &self.title.details else { return };
        let first = d.episodes.iter().find(|e| Some((e.season, e.number)) == self.title.place).or(d.episodes.first());
        let shown = self.in_words(d);
        let request = match first {
            Some(e) => episode_request(&shown, e, self.said_name(&e.title)),
            None => Request { id: d.title.id.clone(), title: shown.title, ..Default::default() },
        };
        self.open_sources(request);
    }

    fn play_episode(&mut self, at: usize) {
        let Some(d) = &self.title.details else { return };
        let Some(e) = self.title.shown.get(at).and_then(|i| d.episodes.get(*i)) else { return };
        if !e.is_out(&details::today()) {
            self.toast("لم تُعرض هذه الحلقة بعد");
            return;
        }
        let request = episode_request(&self.in_words(d), e, self.said_name(&e.title));
        self.open_sources(request);
    }

    pub fn close_titles(&mut self) {
        self.title.stack.clear();
        self.person_sync();
        self.title.details = None;
    }

    fn load_title(&mut self) {
        let Some(t) = self.title.stack.last().cloned() else { return };
        let Some(ui) = self.ui.upgrade() else { return };
        self.title.details = None;
        self.title.shown.clear();
        self.title.episodes.set_vec(vec![]);
        self.title.cast.set_vec(vec![]);
        self.title.similar.clear();
        self.title.similar_rows.set_vec(vec![]);
        ui.set_title_seasons(ModelRc::default());
        ui.set_title_ratings(ModelRc::default());
        ui.set_title_error("".into());
        ui.set_title_picture_ready(false);
        // What the poster's row already knew is on screen at once.
        let mut first = t.clone();
        if self.settings.translate {
            first.name = self.said_name(&t.name);
            first.description = t.description.as_deref().map(|a| self.said.words.about(a).unwrap_or(a).to_string());
        }
        ui.set_title_info(info(&first, None, "مشاهدة".into()));
        ui.set_title_loading(true);
        ui.set_title_visit(ui.get_title_visit() + 1);
        ui.set_layer(1);
        self.title_picture(&t);
        let (net, disk, addons) = (self.net.clone(), self.pages_disk.clone(), self.manifests.clone());
        self.rt.spawn(async move {
            let result = details::fetch(&net, &disk, &addons, &t.kind, &t.id, KEEP).await;
            on_screen(move |app| {
                if app.title.stack.last().map(Title::key) == Some(t.key()) {
                    app.show_title(result);
                }
            });
        });
    }

    fn title_picture(&self, t: &Title) {
        let Some(ui) = self.ui.upgrade() else { return };
        let width = ui.window().size().width.clamp(640, 1920);
        let key = t.key();
        self.ask_picture(t.background.clone().or_else(|| t.poster.clone()).into_iter().collect(), width, width * 9 / 16, 0.0, move |app, p| {
            let (Some(ui), Some(p)) = (app.ui.upgrade(), p) else { return };
            if app.title.stack.last().map(Title::key) == Some(key) {
                ui.set_title_picture(p);
                ui.set_title_picture_ready(true);
            }
        });
    }

    /// The episode to go on with, and what the button says about it.
    fn place_of(&self, d: &Details) -> (Option<(i32, i32)>, String) {
        let last = watching::recent(&self.me.progress, usize::MAX).into_iter().find(|p| p.content_id == d.title.id);
        let place = last.as_ref().and_then(|p| watching::card(p, d, &details::today())).and_then(|c| c.place.map(|at| (at, c.next)));
        let button = match (place, &last) {
            (Some(((s, e), false)), _) => format!("متابعة م{s} ح{e}"),
            (Some(((s, e), true)), _) => format!("مشاهدة م{s} ح{e}"),
            (None, Some(p)) if !p.done() => "متابعة".to_string(),
            _ => "مشاهدة".to_string(),
        };
        (place.map(|(at, _)| at), button)
    }

    /// After a film the button and the episodes tell where it was left.
    pub fn refresh_title(&mut self) {
        let (Some(d), Some(ui)) = (self.title.details.take(), self.ui.upgrade()) else { return };
        let (place, button) = self.place_of(&d);
        let shown = self.in_words(&d);
        ui.set_title_info(info(&shown.title, Some(&shown), button));
        self.title.place = place;
        let season = place.map_or(self.title.season, |p| p.0);
        let any = !d.episodes.is_empty();
        self.title.details = Some(d);
        if any {
            self.show_season(season);
        }
    }

    fn show_title(&mut self, result: Result<Details, String>) {
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_title_loading(false);
        let mut d = match result {
            Ok(d) => d,
            Err(e) => {
                ui.set_title_error(format!("تعذّر تحميل التفاصيل. يُرجى التحقق من الاتصال بالإنترنت.\n({e})").into());
                return;
            }
        };
        let Some(known) = self.title.stack.last_mut() else { return };
        // The add-on's own description wins; what it left out stays as the row had it.
        d.title.background = d.title.background.take().or(known.background.take());
        d.title.rating = d.title.rating.take().or(known.rating.take());
        d.title.poster = d.title.poster.take().or(known.poster.take());
        d.title.id = known.id.clone();
        d.title.kind = known.kind.clone();
        *known = d.title.clone();

        let (place, button) = self.place_of(&d);
        let shown = self.in_words(&d);
        ui.set_title_info(info(&shown.title, Some(&shown), button));
        if !ui.get_title_picture_ready() {
            self.title_picture(&d.title);
        }
        let seasons = d.seasons();
        let chips: Vec<Chip> = seasons
            .iter()
            .rev()
            .map(|s| Chip { id: *s, label: if *s > 0 { format!("الموسم {s}") } else { "حلقات خاصة".into() }.into() })
            .collect();
        ui.set_title_seasons(ModelRc::new(VecModel::from(chips)));
        self.title.cast.set_vec(
            shown
                .cast
                .iter()
                .take(20)
                .map(|p| Someone {
                    name: p.name.as_str().into(),
                    role: p.role.clone().unwrap_or_default().into(),
                    initial: p.name.chars().next().map(String::from).unwrap_or_default().into(),
                    picture: Image::default(),
                    state: 0,
                })
                .collect::<Vec<_>>(),
        );
        self.title.place = place;
        self.find_similar(&d.title);
        self.title.details = Some(d);
        if let Some(first) = place.map(|(s, _)| s).filter(|s| seasons.contains(s)).or(seasons.first().copied()) {
            self.show_season(first);
        } else {
            self.ask_words();
        }
    }

    pub fn said_name(&self, name: &str) -> String {
        if self.settings.translate { self.said.words.name(name).to_string() } else { name.to_string() }
    }

    /// New words came: they take their places, and nothing else on the page moves.
    pub fn say_again(&mut self) {
        let (Some(d), Some(ui)) = (&self.title.details, self.ui.upgrade()) else { return };
        let shown = self.in_words(d);
        ui.set_title_info(info(&shown.title, Some(&shown), ui.get_title_info().button.to_string()));
        for (i, p) in shown.cast.iter().take(20).enumerate() {
            if let Some(mut c) = self.title.cast.row_data(i) {
                (c.name, c.role) = (p.name.as_str().into(), p.role.clone().unwrap_or_default().into());
                c.initial = p.name.chars().next().map(String::from).unwrap_or_default().into();
                self.title.cast.set_row_data(i, c);
            }
        }
        for (at, i) in self.title.shown.iter().enumerate() {
            if let (Some(mut c), Some(e)) = (self.title.episodes.row_data(at), d.episodes.get(*i)) {
                c.name = self.said_name(&e.title).into();
                self.title.episodes.set_row_data(at, c);
            }
        }
    }

    /// Titles already on the app's pages that share at least two kinds of story with this one.
    fn find_similar(&mut self, t: &Title) {
        let mut found: Vec<(usize, Title)> = Vec::new();
        for other in self.pages.iter().flat_map(|p| &p.sections).flat_map(|s| &s.items) {
            let shared = other.genres.iter().filter(|g| t.genres.contains(g)).count();
            if shared >= 2 && other.key() != t.key() && !found.iter().any(|f| f.1.key() == other.key()) {
                found.push((shared, other.clone()));
            }
        }
        found.sort_by_key(|f| (std::cmp::Reverse(f.0), f.1.kind != t.kind));
        self.title.similar = found.into_iter().map(|f| f.1).take(addon::ROW_LIMIT).collect();
        if self.title.similar.len() >= 3 {
            self.title.similar_rows.set_vec(vec![row(&Section {
                key: TITLE_KEY.into(),
                title: "من الأجواء نفسها".into(),
                kind: t.kind.clone(),
                items: self.title.similar.clone(),
            })]);
        }
    }

    fn show_season(&mut self, season: i32) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Some(d) = &self.title.details else { return };
        self.title.season = season;
        let now = details::today();
        let list: Vec<(usize, &details::Episode)> = d.episodes.iter().enumerate().filter(|(_, e)| e.season == season).collect();
        let cards = list.iter().map(|(_, e)| {
            let seen = self.me.progress.iter().find(|p| p.content_id == d.title.id && p.season == Some(e.season) && p.episode == Some(e.number));
            let day = e.released.as_deref().and_then(|r| r.get(..10)).unwrap_or("");
            let sub: Vec<String> = [
                e.rating.map(|r| format!("★ {r:.1}")),
                (!day.is_empty()).then(|| if e.is_out(&now) { day.to_string() } else { format!("تُعرض {day}") }),
            ]
            .into_iter()
            .flatten()
            .collect();
            let side = match seen {
                Some(p) if p.done() => "شوهدت",
                _ => "",
            };
            let mut c = wide(format!("ح{}", e.number), side.into(), &self.said_name(&e.title), sub.join("  ·  "));
            c.fraction = seen.filter(|p| !p.done()).map_or(0.0, |p| p.fraction());
            c
        });
        self.title.episodes.set_vec(cards.collect::<Vec<_>>());
        let rated: Vec<f32> = list.iter().map_while(|(_, e)| e.rating).collect();
        let (low, high) = rated.iter().fold((f32::MAX, f32::MIN), |(l, h), r| (l.min(*r), h.max(*r)));
        let best = rated.iter().position(|r| *r == high).unwrap_or(0);
        let heights: Vec<f32> = rated.iter().map(|r| if high > low { (r - low) / (high - low) } else { 0.5 }).collect();
        ui.set_title_best(best as i32);
        ui.set_title_best_label(list.get(best).map(|(_, e)| format!("ح{}  ·  ★ {high:.1}", e.number)).unwrap_or_default().into());
        ui.set_title_ratings(ModelRc::new(VecModel::from(heights)));
        let first = list.iter().position(|(_, e)| Some((e.season, e.number)) == self.title.place).unwrap_or(0);
        ui.set_title_first_episode(first as i32);
        ui.set_title_season_visit(ui.get_title_season_visit() + 1);
        ui.set_title_season(season);
        self.title.shown = list.into_iter().map(|(i, _)| i).collect();
        self.ask_words();
    }

    fn need_episode(&mut self, at: usize) {
        let Some(d) = &self.title.details else { return };
        let Some(e) = self.title.shown.get(at).and_then(|i| d.episodes.get(*i)) else { return };
        let id = e.id.clone();
        let urls = [e.picture.clone(), d.title.background.clone()].into_iter().flatten().collect();
        if self.title.episodes.row_data(at).is_none_or(|c| c.state != 0) {
            return;
        }
        let (w, h) = self.wide_size();
        self.ask_picture(urls, w, h, 0.0, move |app, p| {
            let same = app.title.details.as_ref().and_then(|d| d.episodes.get(*app.title.shown.get(at)?)).is_some_and(|e| e.id == id);
            if let (true, Some(mut c)) = (same, app.title.episodes.row_data(at)) {
                c.state = if p.is_some() { 1 } else { 2 };
                c.picture = p.unwrap_or_default();
                app.title.episodes.set_row_data(at, c);
            }
        });
    }

    fn need_face(&mut self, at: usize) {
        let Some(p) = self.title.details.as_ref().and_then(|d| d.cast.get(at)) else { return };
        let (Some(photo), name) = (p.photo.clone(), p.name.clone()) else { return };
        if self.title.cast.row_data(at).is_none_or(|c| c.state != 0) {
            return;
        }
        let size = self.pixels(73.0);
        self.ask_picture(vec![photo], size, size, size as f32 / 2.0, move |app, p| {
            if let (Some(p), Some(mut c)) = (p, app.title.cast.row_data(at)) {
                if app.title.details.as_ref().and_then(|d| d.cast.get(at)).is_some_and(|p| p.name == name) {
                    c.picture = p;
                    c.state = 1;
                    app.title.cast.set_row_data(at, c);
                }
            }
        });
    }
}
