//! «البحث» and «المكتبة»: two pages made of the same rows as the others.

use crate::{later, on_screen, row, App, Chip};
use mawj_core::model::{Section, Title};
use mawj_core::{addon, arabic, home, library};
use slint::{Model, ModelRc, Timer, TimerMode, VecModel};
use std::path::Path;
use std::time::Duration;

pub const SEARCH: usize = 3;
pub const LIBRARY: usize = 4;
const REMEMBERED: usize = 10;

#[derive(Default)]
pub struct Search {
    words: String,
    genre: Option<usize>,
    turn: u64,
    wait: Timer,
    waiting: usize,
    failed: usize,
    recent: Vec<String>,
}

pub fn recent(dir: &Path) -> Vec<String> {
    std::fs::read(dir.join("searches.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn wire(ui: &crate::MainWindow, app: &mut App) {
    app.search.recent = recent(&app.dir);
    ui.set_search_rows(app.pages[SEARCH].rows.clone().into());
    ui.set_library_rows(app.pages[LIBRARY].rows.clone().into());
    let genres: Vec<Chip> = addon::GENRES.iter().enumerate().rev().map(|(i, g)| Chip { id: i as i32, label: arabic::genre(g).into() }).collect();
    ui.set_search_genres(ModelRc::new(VecModel::from(genres)));
    ui.on_search_words(|w| later(move |app| app.search_soon(&w)));
    ui.on_search_now(|| later(|app| app.search_now()));
    ui.on_search_genre(|g| later(move |app| app.search_genre(g as usize)));
    ui.on_search_recent_pick(|i| later(move |app| app.search_recent(i)));
    ui.on_title_keep(|| later(|app| app.keep_title()));
}

impl App {
    /// Each tab brings its page up to date as it is entered.
    pub fn enter_tab(&mut self, tab: usize) {
        match tab {
            0..=2 => self.load(tab, false),
            SEARCH => self.show_search(),
            LIBRARY => {
                self.show_library();
                self.show_downloads();
            }
            crate::live::LIVE => self.enter_live(),
            crate::shelf::SETTINGS => self.enter_settings(),
            _ => {}
        }
    }

    fn show_search(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let list: Vec<Chip> = self.search.recent.iter().enumerate().rev().map(|(i, w)| Chip { id: i as i32, label: w.as_str().into() }).collect();
        let mut all = list;
        if !all.is_empty() {
            all.insert(0, Chip { id: -2, label: "مسح السجل".into() });
        }
        ui.set_search_recent(ModelRc::new(VecModel::from(all)));
        ui.set_search_genre_now(self.search.genre.map_or(-1, |g| g as i32));
        let s = &self.search;
        let rows = self.pages[SEARCH].rows.row_count();
        let note = if s.waiting > 0 {
            "جارٍ البحث…".to_string()
        } else if s.words.chars().count() >= 2 && rows == 0 {
            if s.failed > 0 { "تعذّر الوصول إلى الإضافات. يُرجى التحقق من الاتصال.".into() } else { format!("لا توجد نتائج لـ «{}»", s.words) }
        } else if s.genre.is_some() && rows == 0 {
            "لا يوجد شيء من هذا النوع في الإضافات".into()
        } else {
            String::new()
        };
        ui.set_search_note(note.into());
    }

    fn clear_search(&mut self) {
        self.search.turn += 1;
        (self.search.waiting, self.search.failed) = (0, 0);
        self.used.retain(|u| u.0 != SEARCH);
        let p = &mut self.pages[SEARCH];
        p.rows.set_vec(vec![]);
        p.sections.clear();
        p.loading = false;
        self.show_loading();
    }

    /// Waits for a pause in the typing.
    fn search_soon(&mut self, words: &str) {
        self.search.words = words.trim().to_string();
        self.search.genre = None;
        if self.search.words.chars().count() < 2 {
            self.search.wait.stop();
            self.clear_search();
            return self.show_search();
        }
        self.search.wait.start(TimerMode::SingleShot, Duration::from_millis(450), || later(|app| app.search_now()));
    }

    /// Words that came by voice are searched for as if they had been written.
    pub fn search_for(&mut self, words: &str) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_search_text(words.into());
        }
        self.search.words = words.to_string();
        self.search.genre = None;
        self.search_now();
    }

    fn search_now(&mut self) {
        self.search.wait.stop();
        if self.search.words.chars().count() >= 2 {
            let rows = addon::search_rows(&self.manifests, &self.search.words);
            self.ask_rows(rows);
        }
    }

    fn search_genre(&mut self, g: usize) {
        self.search.words.clear();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_search_text("".into());
        }
        self.search.genre = (self.search.genre != Some(g)).then_some(g);
        let Some(name) = self.search.genre.and_then(|g| addon::GENRES.get(g)) else {
            self.clear_search();
            return self.show_search();
        };
        let end = format!(":{name}");
        let rows = ["movie", "series"]
            .iter()
            .flat_map(|k| addon::genre_rows(&self.manifests, k))
            .filter(|r| r.key.ends_with(&end))
            .map(|mut r| {
                r.title = arabic::kind(&r.kind).to_string();
                r
            })
            .collect();
        self.ask_rows(rows);
    }

    fn search_recent(&mut self, i: i32) {
        if i == -2 {
            self.search.recent.clear();
            self.save_searches();
            return self.show_search();
        }
        let Some(w) = self.search.recent.get(i.max(0) as usize).cloned() else { return };
        if let Some(ui) = self.ui.upgrade() {
            ui.set_search_text(w.as_str().into());
        }
        self.search.words = w;
        self.search.genre = None;
        self.search_now();
    }

    fn ask_rows(&mut self, rows: Vec<addon::RowRequest>) {
        self.clear_search();
        let turn = self.search.turn;
        self.search.waiting = rows.len();
        let p = &mut self.pages[SEARCH];
        p.loading = !rows.is_empty();
        p.rows.set_vec(rows.iter().map(|r| crate::Row { key: r.key.as_str().into(), title: r.title.as_str().into(), loading: true, ranked: false, cards: ModelRc::default() }).collect::<Vec<_>>());
        self.show_loading();
        self.show_search();
        self.row_urls.extend(rows.iter().map(|r| (r.key.clone(), r.url.clone())));
        let keys: Vec<String> = rows.iter().map(|r| r.key.clone()).collect();
        let net = self.net.clone();
        self.rt.spawn(async move {
            let mut rx = home::stream_rows(&net, rows);
            while let Some((i, result)) = rx.recv().await {
                let key = keys[i].clone();
                on_screen(move |app| {
                    if app.search.turn == turn {
                        app.found(&key, result);
                    }
                });
            }
        });
    }

    fn found(&mut self, key: &str, result: Result<Section, String>) {
        self.search.waiting = self.search.waiting.saturating_sub(1);
        self.search.failed += result.is_err() as usize;
        let mut s = result.unwrap_or_else(|_| Section { key: key.into(), title: String::new(), kind: String::new(), items: vec![] });
        // Several add-ons know the same titles; each is shown once.
        s.items.retain(|t| !self.pages[SEARCH].sections.iter().any(|o| o.items.iter().any(|x| x.key() == t.key())));
        let p = &mut self.pages[SEARCH];
        if let Some(at) = p.rows.iter().position(|r| r.key == key) {
            if s.items.is_empty() {
                p.rows.remove(at);
            } else {
                p.rows.set_row_data(at, row(&s));
                p.sections.push(s);
            }
        }
        if self.search.waiting == 0 {
            self.pages[SEARCH].loading = false;
            self.show_loading();
        }
        self.show_search();
    }

    /// A search is worth keeping once something was opened from it.
    pub fn keep_search(&mut self) {
        let w = self.search.words.clone();
        if w.chars().count() < 2 || !self.settings.keep_searches || self.private_on() || self.kids_on() {
            return;
        }
        self.search.recent.retain(|r| *r != w);
        self.search.recent.insert(0, w);
        self.search.recent.truncate(REMEMBERED);
        self.save_searches();
        self.show_search();
    }

    fn save_searches(&self) {
        let (path, list) = (self.dir.join("searches.json"), self.search.recent.clone());
        self.rt.spawn_blocking(move || mawj_core::cache::write_whole(&path, &serde_json::to_vec(&list).unwrap_or_default()));
    }

    // ------------------------------------------------------------ «قائمتي»

    pub fn show_library(&mut self) {
        let sections: Vec<Section> = [("movie", "أفلام"), ("series", "مسلسلات")]
            .iter()
            .map(|(k, title)| Section { key: format!("kept:{k}"), title: title.to_string(), kind: k.to_string(), items: library::shown(&self.me.library, Some(k)) })
            .chain(std::iter::once(Section {
                key: "kept:other".into(),
                title: "أخرى".into(),
                kind: String::new(),
                items: library::shown(&self.me.library, None).into_iter().filter(|t| t.kind != "movie" && t.kind != "series").collect(),
            }))
            .filter(|s| !s.items.is_empty())
            .chain(self.own_lists())
            .chain(self.links.lists.iter().map(|(_, n, items)| Section { key: format!("own:{n}"), title: n.clone(), kind: String::new(), items: items.clone() }))
            .collect();
        if self.pages[LIBRARY].sections == sections {
            return;
        }
        self.used.retain(|u| u.0 != LIBRARY);
        self.pages[LIBRARY].rows.set_vec(sections.iter().map(row).collect::<Vec<_>>());
        self.pages[LIBRARY].sections = sections;
        if self.expanded_from() == Some(LIBRARY) {
            self.renew_expanded();
        }
    }

    pub fn show_kept(&self, t: &Title) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_title_kept(library::has(&self.me.library, t));
        }
    }

    fn keep_title(&mut self) {
        if let Some(t) = self.title_now().cloned() {
            self.keep_flip(t, true);
        }
    }

    /// Into the library, or out of it, with a way back.
    fn keep_flip(&mut self, t: Title, undo: bool) {
        let had = library::has(&self.me.library, &t);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        if had { library::remove(&mut self.me.library, &t) } else { library::add(&mut self.me.library, &t, now) }
        self.save_me();
        if let Some(now) = self.title_now().cloned() {
            self.show_kept(&now);
        }
        self.show_library();
        self.sound(if had { crate::touches::BACK } else { crate::touches::GLINT });
        let said = if had { "أُزيل من المكتبة" } else { "أُضيف إلى المكتبة" };
        if undo {
            let t = t.clone();
            self.toast_with(said, "تراجع", move |app| app.keep_flip(t, false));
        } else {
            self.toast(said);
        }
        self.links_want(&t, !had);
        self.send_library();
    }

    /// What was changed here goes to the account, when the owner has switched that on.
    pub fn send_library(&self) {
        let (true, true, Some(me)) = (self.settings.sync_progress, self.account.signed_in_now(), self.me.profile.as_ref()) else { return };
        let (account, profile) = (self.account.clone(), me.profile_index);
        let changed: Vec<_> = self.me.library.iter().filter(|k| k.local || k.removed).cloned().collect();
        self.rt.spawn(async move {
            for k in changed {
                let done = if k.removed { account.library_remove(profile, &k.title).await } else { account.library_add(profile, &k).await };
                if done.is_err() {
                    return;
                }
                on_screen(move |app| {
                    if k.removed {
                        app.me.library.retain(|x| !(x.removed && x.title.key() == k.title.key()));
                    } else if let Some(x) = app.me.library.iter_mut().find(|x| x.title.key() == k.title.key()) {
                        x.local = false;
                    }
                    app.save_me();
                });
            }
        });
    }
}
