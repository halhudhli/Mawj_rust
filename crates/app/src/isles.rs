//! What the home page has of its own: «الحلقة القادمة», «الجزر», «أفضل 10» and «لأنه تمت مشاهدة…»; and
//! the pages an island opens.

use crate::expand::Rest;
use crate::pictures::Job;
use crate::{later, on_screen, row, to_image, App, Chip, Row};
use mawj_core::anime::{self, SHELVES};
use mawj_core::isles::{self, Askers, Isle, Sea};
use mawj_core::model::{Section, Title};
use mawj_core::servers::Server;
use mawj_core::{films, picture};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use std::rc::Rc;
use std::time::Duration;

/// How the rows of the app itself begin.
pub const HERE: &str = "here:";
const COVER_AGE: Duration = Duration::from_secs(5 * 24 * 3600);
const DOORS: &[(&str, &str, &str)] = &[("door:soon", "قريباً", "جدول الحلقات والأفلام"), ("door:anime", "الأنمي", "الموسم وما بعده"), ("door:saga", "عالم السلاسل", "الأجزاء بترتيبها"), ("door:ship", "السفينة", "مشاهدة جماعية")];
/// The schedule stands among the shelves of anime.
const SCHEDULE: i32 = 100;

#[derive(Default)]
pub struct Isles {
    seas: Vec<Sea>,
    at: usize,
    model: Rc<VecModel<crate::Isle>>,
    account: Vec<Sea>,
    /// Counts the seas put on show, so a late picture does not fall on another island.
    turn: u64,
    pub rows: Rc<VecModel<Row>>,
    pub sections: Vec<Section>,
    /// What goes with what was watched last, for the evenings too.
    pub tips: Vec<Section>,
    /// Whose rows these are, and when they were asked for.
    asked: Option<(u32, i64, Vec<String>)>,
    /// The island that is open, for the names of its lists.
    pub open: Option<Isle>,
}

pub fn wire(ui: &crate::MainWindow, app: &App) {
    let g = ui.global::<crate::Isles>();
    g.set_isles(app.isles.model.clone().into());
    ui.set_own_rows(app.isles.rows.clone().into());
    g.on_pick(|i| later(move |app| app.isles_pick(i as usize)));
    g.on_need(|i| later(move |app| app.isles_need(i as usize)));
    g.on_open(|i| later(move |app| app.isles_open(i as usize)));
}

impl App {
    /// The seas of this profile, each with its islands.
    pub fn isles_build(&mut self) {
        let mut seas = vec![Sea { id: "mawj".into(), name: "موج".into(), isles: DOORS.iter().map(|d| Isle { id: d.0.into(), name: d.1.into(), ..Default::default() }).collect() }];
        if crate::title::films(true).is_none() {
            // Without the films' own service these have nothing to show.
            seas[0].isles.retain(|i| i.id != "door:saga");
        }
        seas.extend(self.isles.account.clone());
        let homes = self.ties().servers;
        if !homes.is_empty() {
            let one = |(i, s): (usize, &Server)| [("series", "المسلسلات"), ("movie", "الأفلام")].map(|(k, n)| Isle { id: format!("server:{i}:{k}"), name: if homes.len() > 1 { format!("{n} · {}", s.name) } else { n.into() }, ..Default::default() });
            seas.push(Sea { id: "home".into(), name: "خادم المنزل".into(), isles: homes.iter().enumerate().flat_map(one).collect() });
        }
        if crate::title::films(true).is_some() {
            seas.extend(isles::own());
        }
        if seas == self.isles.seas {
            return;
        }
        let now = self.isles.seas.get(self.isles.at).map(|s| s.id.clone());
        self.isles.at = now.and_then(|id| seas.iter().position(|s| s.id == id)).unwrap_or(0);
        self.isles.seas = seas;
        let Some(ui) = self.ui.upgrade() else { return };
        // Laid out from left to right, so the first sea is given last.
        let chips: Vec<Chip> = self.isles.seas.iter().enumerate().rev().map(|(i, s)| Chip { id: i as i32, label: s.name.as_str().into() }).collect();
        ui.global::<crate::Isles>().set_seas(ModelRc::new(VecModel::from(chips)));
        self.isles_pick(self.isles.at);
    }

    /// What the account keeps comes after the page is on screen.
    pub fn isles_sync(&mut self) {
        self.isles.account.clear();
        self.isles_build();
        let (true, Some(p)) = (self.account.signed_in_now(), self.me.profile.as_ref()) else { return };
        let (account, profile, turn) = (self.account.clone(), p.profile_index, self.epoch);
        self.rt.spawn(async move {
            let got = account.isles(profile).await;
            on_screen(move |app| {
                if let (true, Ok(got)) = (app.epoch == turn, got) {
                    app.isles.account = isles::read(&got);
                    app.isles_build();
                }
            });
        });
    }

    fn isles_pick(&mut self, at: usize) {
        let i = &mut self.isles;
        let Some(sea) = i.seas.get(at) else { return };
        i.at = at;
        i.turn += 1;
        let about = |id: &str| DOORS.iter().find(|d| d.0 == id).map_or("", |d| d.2);
        i.model.set_vec(
            sea.isles
                .iter()
                .enumerate()
                .map(|(n, s)| crate::Isle { name: s.name.as_str().into(), about: about(&s.id).into(), picture: Image::default(), state: 0, shore: picture::shore_path(n, 214.0, 124.0).into() })
                .collect::<Vec<_>>(),
        );
        if let Some(ui) = self.ui.upgrade() {
            let g = ui.global::<crate::Isles>();
            g.set_now(at as i32);
            g.set_visit(g.get_visit() + 1);
        }
    }

    pub fn askers(&self) -> Askers {
        Askers { net: self.net.clone(), films: crate::title::films(self.settings.translate), manifests: self.manifests.clone(), trakt: crate::links::trakt_key() }
    }

    fn isles_need(&mut self, at: usize) {
        let Some(isle) = self.isles.seas.get(self.isles.at).and_then(|s| s.isles.get(at)).cloned() else { return };
        if self.isles.model.row_data(at).is_none_or(|m| m.state != 0) {
            return;
        }
        let turn = self.isles.turn;
        if let Some(n) = DOORS.iter().position(|d| d.0 == isle.id) {
            // The doors are lit by what is on show in the home page.
            let lights: Vec<String> = self.pages[crate::HOME].sections.iter().chain(&self.isles.sections).flat_map(|s| &s.items).filter_map(|t| t.background.clone()).take(60).collect();
            if lights.is_empty() {
                // They come with the rows, which are not here yet.
                return;
            }
            let urls = vec![lights[(n * 7 + 3) % lights.len()].clone()];
            return self.isles_light(turn, at, urls);
        }
        let (askers, disk) = (self.askers(), self.pages_disk.clone());
        let server = self.isles_server(&isle.id);
        self.rt.spawn(async move {
            let key = format!("isle:{}", isle.id);
            let kept = isle.cover.clone().or_else(|| disk.get_newer(&key, COVER_AGE).and_then(|b| String::from_utf8(b).ok()));
            let url = match kept {
                Some(u) => Some(u),
                None => {
                    let list = match (&server, isle.lists.first()) {
                        (Some((s, series)), _) => s.newest(&askers.net, *series, 0).await.map(|l| l.0).unwrap_or_default(),
                        (_, Some((_, source))) => askers.page(source, 1, 0).await.map(|l| l.0).unwrap_or_default(),
                        _ => Vec::new(),
                    };
                    let url = list.iter().find_map(|t| t.background.clone()).or_else(|| list.iter().find_map(|t| t.poster.clone()));
                    if let Some(u) = url.as_ref().filter(|_| server.is_none()) {
                        disk.put(&key, u.as_bytes());
                    }
                    url
                }
            };
            on_screen(move |app| {
                if let Some(u) = url {
                    app.isles_light(turn, at, vec![u]);
                }
            });
        });
    }

    /// Those that were asked for before there was anything to light them with.
    pub fn isles_again(&mut self) {
        if self.isles.at == 0 {
            for i in 0..self.isles.model.row_count() {
                self.isles_need(i);
            }
        }
    }

    fn isles_light(&mut self, turn: u64, at: usize, urls: Vec<String>) {
        let (w, h) = (self.pixels(214.0), self.pixels(124.0));
        self.pictures.ask(Job {
            urls,
            width: w,
            height: h,
            radius: 0.0,
            whole: false,
            done: Box::new(move |p| {
                let Some(mut p) = p else { return };
                picture::island(&mut p, at);
                on_screen(move |app| {
                    if app.isles.turn != turn {
                        return;
                    }
                    if let Some(mut m) = app.isles.model.row_data(at) {
                        m.picture = to_image(p);
                        m.state = 1;
                        app.isles.model.set_row_data(at, m);
                    }
                });
            }),
        });
    }

    /// The machine at home behind an island, and whether it is the one of series.
    fn isles_server(&self, id: &str) -> Option<(Server, bool)> {
        let (n, kind) = id.strip_prefix("server:")?.split_once(':')?;
        Some((self.ties().servers.get(n.parse::<usize>().ok()?)?.clone(), kind == "series"))
    }

    fn isles_open(&mut self, at: usize) {
        let Some(isle) = self.isles.seas.get(self.isles.at).and_then(|s| s.isles.get(at)).cloned() else { return };
        match isle.id.as_str() {
            "door:soon" => self.soon_open(1),
            "door:anime" => self.anime_open(0),
            "door:saga" => self.sagas_open(),
            "door:ship" => self.ship_open(),
            id => {
                if let Some((s, series)) = self.isles_server(id) {
                    return self.expand_rest(&isle.name, Vec::new(), 0, Rest::Server(Box::new(s), series));
                }
                self.isles.open = Some(isle);
                self.isles_list(0);
            }
        }
    }

    /// One of the lists of the island that is open.
    pub fn isles_list(&mut self, n: usize) {
        let Some(isle) = self.isles.open.clone() else { return };
        let Some((_, source)) = isle.lists.get(n).cloned() else { return };
        let chips = isle.lists.iter().enumerate().map(|(i, l)| (i as i32, l.0.clone())).collect();
        self.expand_rest(&isle.name, chips, n as i32, Rest::List(source));
    }

    pub fn anime_open(&mut self, n: i32) {
        if n == SCHEDULE {
            return self.soon_open(2);
        }
        let Some((shelf, _)) = SHELVES.get(n as usize) else { return };
        let mut chips: Vec<(i32, String)> = SHELVES.iter().enumerate().map(|(i, s)| (i as i32, s.1.to_string())).collect();
        chips.insert(1, (SCHEDULE, "جدول الحلقات".into()));
        self.expand_rest("الأنمي", chips, n, Rest::Anime(*shelf));
    }

    /// One more page of what does not come from an add-on's row.
    pub fn rest_more(&mut self, rest: Rest, page: u32, had: usize, turn: u64) {
        let (askers, disk) = (self.askers(), self.pages_disk.clone());
        self.rt.spawn(async move {
            let got = tokio::time::timeout(Duration::from_secs(30), async {
                match &rest {
                    Rest::Row(_) => Err("not here".to_string()),
                    Rest::List(s) => askers.page(s, page, had).await,
                    Rest::Anime(s) => anime::shelf(&askers.net, &disk, *s, page).await.map(|(l, more)| (l.iter().map(anime::Anime::title).collect(), more)),
                    Rest::Server(s, series) => s.newest(&askers.net, *series, (page as usize - 1) * 60).await,
                }
            })
            .await
            .unwrap_or_else(|_| Err("انتهت مهلة الانتظار".into()));
            on_screen(move |app| app.rest_came(turn, got));
        });
    }

    // ------------------------------------------------------------ the rows of the app itself

    /// «أفضل 10» and «لأنه تمت مشاهدة…», asked for when the page is new or something else was watched.
    pub fn own_rows(&mut self) {
        let Some(f) = crate::title::films(self.settings.translate) else { return };
        let seeds: Vec<(String, String, bool)> = if self.settings.because || self.settings.evening { self.going_works().into_iter().take(2).collect() } else { Vec::new() };
        let mut key: Vec<String> = seeds.iter().map(|s| s.0.clone()).collect();
        key.push(format!("{}{}", self.settings.top_ten, self.settings.translate));
        let now = mawj_core::when::now();
        if self.isles.asked.as_ref().is_some_and(|a| a.0 == self.epoch && a.2 == key && now - a.1 < 3 * 3600) {
            return;
        }
        self.isles.asked = Some((self.epoch, now, key));
        let (net, disk, turn, ten) = (self.net.clone(), self.pages_disk.clone(), self.epoch, self.settings.top_ten);
        self.rt.spawn(async move {
            let mut out: Vec<Section> = Vec::new();
            let mut put = |key: String, title: String, kind: &str, items: Vec<Title>| {
                if items.len() >= 5 {
                    out.push(Section { key: format!("{HERE}{key}"), title, kind: kind.into(), items });
                }
            };
            if ten {
                let (movies, shows) = tokio::join!(isles::ten(&net, &disk, &f, false), isles::ten(&net, &disk, &f, true));
                put("ten:movie".into(), "أفضل 10 أفلام اليوم".into(), "movie", movies.unwrap_or_default());
                put("ten:series".into(), "أفضل 10 مسلسلات اليوم".into(), "series", shows.unwrap_or_default());
            }
            for (id, name, series) in seeds {
                let items = isles::because(&net, &disk, &f, &id, series).await.unwrap_or_default();
                put(format!("because:{id}"), format!("لأنه تمت مشاهدة «{name}»"), if series { "series" } else { "movie" }, items);
            }
            on_screen(move |app| {
                if app.epoch == turn {
                    app.own_rows_came(out);
                }
            });
        });
    }

    fn own_rows_came(&mut self, mut all: Vec<Section>) {
        // Works that were watched are not offered again.
        for s in all.iter_mut().filter(|s| s.key.contains("because:")) {
            s.items.retain(|t| !self.was_watched(&t.id));
        }
        all.retain(|s| !s.items.is_empty());
        self.isles.tips = all.iter().filter(|s| s.key.contains("because:")).cloned().collect();
        if !self.isles.tips.is_empty() {
            self.evenings_soon();
        }
        if !self.settings.because {
            all.retain(|s| !s.key.contains("because:"));
        }
        if all.is_empty() && !self.isles.sections.is_empty() && (self.settings.top_ten || self.settings.because) {
            // The network blinked: what is here stays.
            self.isles.asked = None;
            return;
        }
        if all == self.isles.sections {
            return;
        }
        let ranked = |s: &Section| Row { ranked: s.key.contains("ten:"), ..row(s) };
        let same = all.len() == self.isles.sections.len() && all.iter().zip(&self.isles.sections).all(|(a, b)| a.key == b.key);
        for (i, s) in all.iter().enumerate().filter(|_| same) {
            if self.isles.sections[i] != *s {
                self.used.retain(|u| u.1 != s.key);
                self.isles.rows.set_row_data(i, ranked(s));
            }
        }
        if !same {
            self.used.retain(|u| !u.1.starts_with(HERE));
            self.isles.rows.set_vec(all.iter().map(ranked).collect::<Vec<_>>());
        }
        self.isles.sections = all;
        self.isles_again();
    }

    /// Another profile: its own rows, seas and what is coming.
    pub fn isles_forget(&mut self) {
        self.isles.account.clear();
        self.isles.sections.clear();
        self.isles.tips.clear();
        self.isles.rows.set_vec(Vec::new());
        self.isles.asked = None;
    }

    // ------------------------------------------------------------ works that are known by another number

    /// Some lists know a work only by their own number or by its name: the number the app uses is found first.
    pub fn title_known(&mut self, t: Title, then: impl FnOnce(&mut App, Title) + Send + 'static) -> bool {
        if !t.id.starts_with("anilist:") && !t.id.starts_with("name:") {
            return true;
        }
        self.toast("يُفتح العمل…");
        let (net, films) = (self.net.clone(), crate::title::films(self.settings.translate));
        self.rt.spawn(async move {
            let got = if t.id.starts_with("anilist:") {
                anime::known(&net, films.as_ref(), &t, "").await
            } else {
                match &films {
                    Some(f) => f.find(&net, &t.name, t.year.as_deref(), t.kind != "movie", false).await.map(|n| Title { id: format!("tmdb:{n}"), ..t }),
                    None => None,
                }
            };
            // The add-ons know a work by its number at IMDb.
            let got = match (got, &films) {
                (Some(t), Some(f)) => match films::own_number(&t.id) {
                    Some(n) => Some(Title { id: f.imdb(&net, n, t.kind != "movie").await.unwrap_or(t.id.clone()), ..t }),
                    None => Some(t),
                },
                (t, _) => t,
            };
            on_screen(move |app| match got {
                Some(t) => then(app, t),
                None => app.toast("لم يُعثر على هذا العمل في الإضافات"),
            });
        });
        false
    }
}
