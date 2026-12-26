//! «توسيع»: one row opened into a whole page, which goes on for as long as the add-on has more.

use crate::find::LIBRARY;
use crate::{card, later, on_screen, App, Chip, Row};
use mawj_core::addon;
use mawj_core::library;
use mawj_core::model::{Section, Title};
use slint::{Model, ModelRc, VecModel};
use std::time::Duration;

pub const EXPANDED: usize = 5;
const KEY: &str = "expanded";
/// Far more than anyone scrolls through, and little enough to keep.
const MOST: usize = 1000;
const PER_PAGE: usize = 200;
/// The library's kinds: all of it, then the rows its page is made of.
const KEPT: &[(&str, &str)] = &[("kept:all", "الكل"), ("kept:movie", "أفلام"), ("kept:series", "مسلسلات"), ("kept:other", "أخرى")];

/// Where the rest of a page comes from.
#[derive(Clone)]
pub enum Rest {
    /// An add-on's row; empty for the owner's own list.
    Row(String),
    /// A list of an island.
    List(mawj_core::isles::Source),
    Anime(mawj_core::anime::Shelf),
    /// Films or series of the machine at home.
    Server(Box<mawj_core::servers::Server>, bool),
}

impl Default for Rest {
    fn default() -> Self {
        Rest::Row(String::new())
    }
}

#[derive(Default)]
pub struct Expanded {
    /// The page and row it was opened from.
    from: Option<(usize, String)>,
    rest: Rest,
    /// How many pages of a list have come.
    page: u32,
    asked: usize,
    loading: bool,
    done: bool,
    turn: u64,
}

pub fn wire(ui: &crate::MainWindow) {
    ui.on_expand(|page, key| later(move |app| {
        app.expand(page as usize, &key);
        app.expanded_from_top();
    }));
    ui.on_expand_kind(|i| later(move |app| {
        match app.expanded.rest {
            Rest::Row(_) => app.expand(LIBRARY, KEPT[(i as usize).min(KEPT.len() - 1)].0),
            Rest::Anime(_) => app.anime_open(i),
            _ => app.isles_list(i as usize),
        }
        app.expanded_from_top();
    }));
    ui.on_expand_more(|| later(|app| app.expand_more()));
    ui.on_expand_close(|| later(|app| app.close_expanded()));
}

/// The same catalog, starting further on: «/catalog/movie/top/genre=Drama&skip=100.json».
fn further(url: &str, skip: usize) -> String {
    if skip == 0 {
        return url.to_string();
    }
    let base = url.strip_suffix(".json").unwrap_or(url);
    // What follows "catalog/{kind}/{id}" is the extra part, when there is one.
    let extra = base.rsplit_once("/catalog/").is_some_and(|(_, rest)| rest.split('/').count() > 2);
    format!("{base}{}skip={skip}.json", if extra { '&' } else { '/' })
}

impl App {
    fn section_of(&self, page: usize, key: &str) -> Option<Section> {
        if page == LIBRARY && key == KEPT[0].0 {
            let items = library::shown(&self.me.library, None);
            return (!items.is_empty()).then(|| Section { key: key.into(), title: String::new(), kind: String::new(), items });
        }
        self.pages.get(page)?.sections.iter().find(|s| s.key == key).cloned()
    }

    /// A whole page of something that is not a row: its name, the lists it is made of, and which one this is.
    pub fn expand_rest(&mut self, title: &str, chips: Vec<(i32, String)>, at: i32, rest: Rest) {
        let Some(ui) = self.ui.upgrade() else { return };
        self.used.retain(|u| u.0 != EXPANDED);
        self.expanded = Expanded { rest, turn: self.expanded.turn + 1, ..Default::default() };
        ui.set_expanded_title(title.into());
        let chips: Vec<Chip> = if chips.len() > 1 { chips.into_iter().rev().map(|(id, n)| Chip { id, label: n.into() }).collect() } else { Vec::new() };
        ui.set_expanded_kinds(ModelRc::new(VecModel::from(chips)));
        ui.set_expanded_kind(at);
        ui.set_expanded_end(false);
        let cards: ModelRc<crate::Card> = ModelRc::new(VecModel::default());
        ui.set_expanded_cards(cards.clone());
        let p = &mut self.pages[EXPANDED];
        p.rows.set_vec(vec![Row { key: KEY.into(), title: title.into(), loading: false, ranked: false, cards }]);
        p.sections = vec![Section { key: KEY.into(), title: title.into(), kind: String::new(), items: Vec::new() }];
        ui.set_expanded(true);
        self.expanded_from_top();
        self.expand_more();
    }

    pub fn rest_came(&mut self, turn: u64, got: Result<(Vec<Title>, bool), String>) {
        if self.expanded.turn != turn {
            return;
        }
        self.expanded.page += 1;
        let (list, more) = match got {
            Ok(g) => g,
            Err(e) => {
                if self.expanded.asked == 0 {
                    self.toast(&e);
                }
                (Vec::new(), false)
            }
        };
        self.cards_came(list);
        if !more {
            self.expanded.done = true;
            if let Some(ui) = self.ui.upgrade() {
                ui.set_expanded_end(true);
            }
        } else if self.expanded.asked < 24 && !self.expanded.loading {
            self.expand_more();
        }
    }

    fn expanded_from_top(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_expanded_visit(ui.get_expanded_visit() + 1);
        }
    }

    pub fn expand(&mut self, page: usize, key: &str) {
        let Some(s) = self.section_of(page, key) else { return };
        let Some(ui) = self.ui.upgrade() else { return };
        self.used.retain(|u| u.0 != EXPANDED);
        let turn = self.expanded.turn + 1;
        let url = self.row_urls.get(key).cloned().unwrap_or_default();
        self.expanded = Expanded { from: Some((page, key.to_string())), done: url.is_empty(), rest: Rest::Row(url), turn, ..Default::default() };
        // The owner's own lists have a name each, and stand apart from the kinds.
        let kept = page == LIBRARY && !key.starts_with("own:");
        ui.set_expanded_title(if kept { "المكتبة" } else { &s.title }.into());
        // Laid out from left to right, so «الكل» comes last. One kind alone needs no choosing.
        let here = &self.pages[LIBRARY].sections;
        let kinds: Vec<Chip> = KEPT.iter().enumerate().rev().filter(|(i, k)| *i == 0 || here.iter().any(|s| s.key == k.0)).map(|(i, k)| Chip { label: k.1.into(), id: i as i32 }).collect();
        ui.set_expanded_kinds(ModelRc::new(VecModel::from(if kept && kinds.len() > 2 { kinds } else { Vec::new() })));
        ui.set_expanded_kind(KEPT.iter().position(|k| k.0 == key).map_or(-1, |i| i as i32));
        let mixed = key == KEPT[0].0;
        let card = |t: &Title| {
            let mut c = card(t);
            if let (true, Some(kind)) = (mixed, [("movie", "فيلم"), ("series", "مسلسل")].iter().find(|k| k.0 == t.kind)) {
                c.meta = if c.meta.is_empty() { kind.1.into() } else { format!("{} · {}", kind.1, c.meta).into() };
            }
            c
        };
        ui.set_expanded_end(self.expanded.done);
        let cards = ModelRc::new(VecModel::from(s.items.iter().map(card).collect::<Vec<_>>()));
        ui.set_expanded_cards(cards.clone());
        let p = &mut self.pages[EXPANDED];
        p.rows.set_vec(vec![Row { key: KEY.into(), title: s.title.as_str().into(), loading: false, ranked: false, cards }]);
        p.sections = vec![Section { key: KEY.into(), ..s }];
        ui.set_expanded(true);
        self.expand_more();
    }

    pub fn close_expanded(&mut self) {
        self.expanded = Expanded { turn: self.expanded.turn + 1, ..Default::default() };
        self.used.retain(|u| u.0 != EXPANDED);
        self.pages[EXPANDED].rows.set_vec(vec![]);
        self.pages[EXPANDED].sections.clear();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_expanded(false);
            ui.set_expanded_cards(ModelRc::default());
        }
    }

    pub fn expanded_from(&self) -> Option<usize> {
        self.expanded.from.as_ref().map(|f| f.0)
    }

    /// The list it shows was changed from a title's page.
    pub fn renew_expanded(&mut self) {
        let Some((page, key)) = self.expanded.from.clone() else { return };
        if self.section_of(page, &key).is_some() {
            self.expand(page, &key)
        } else if self.section_of(page, KEPT[0].0).is_some() {
            self.expand(page, KEPT[0].0)
        } else {
            self.close_expanded()
        }
    }

    fn expand_more(&mut self) {
        let e = &mut self.expanded;
        if e.loading || e.done {
            return;
        }
        e.loading = true;
        // The first page is asked for again: the row holds only its beginning.
        let Rest::Row(url) = &e.rest else {
            let (rest, page, had, turn) = (e.rest.clone(), e.page + 1, e.asked, e.turn);
            return self.rest_more(rest, page, had, turn);
        };
        let (net, url, turn) = (self.net.clone(), further(url, e.asked), e.turn);
        self.rt.spawn(async move {
            let got = match tokio::time::timeout(Duration::from_secs(25), net.text(&url)).await {
                Ok(Ok(body)) => addon::parse_page(&body, PER_PAGE),
                Ok(Err(e)) => Err(e),
                Err(_) => Err("too slow".into()),
            };
            on_screen(move |app| {
                if app.expanded.turn == turn {
                    app.more_arrived(got);
                }
            });
        });
    }

    fn more_arrived(&mut self, got: Result<Vec<mawj_core::model::Title>, String>) {
        // An add-on that knows no further pages answers with the same titles, or not at all.
        self.cards_came(got.unwrap_or_default());
    }

    fn cards_came(&mut self, list: Vec<Title>) {
        self.expanded.loading = false;
        let (Some(ui), Some(s)) = (self.ui.upgrade(), self.pages[EXPANDED].sections.first_mut()) else { return };
        let first = self.expanded.asked == 0;
        self.expanded.asked += list.len();
        let have: std::collections::HashSet<String> = s.items.iter().map(|t| t.key()).collect();
        let fresh: Vec<_> = list.into_iter().filter(|t| !have.contains(&t.key())).collect();
        self.expanded.done = (fresh.is_empty() && !first) || self.expanded.asked == 0 || s.items.len() + fresh.len() >= MOST;
        let none = fresh.is_empty();
        if let Some(row) = self.pages[EXPANDED].rows.row_data(0) {
            if let Some(cards) = row.cards.as_any().downcast_ref::<VecModel<crate::Card>>() {
                cards.extend(fresh.iter().map(card));
            }
        }
        if let Some(s) = self.pages[EXPANDED].sections.first_mut() {
            s.items.extend(fresh);
        }
        ui.set_expanded_end(self.expanded.done);
        if none && !self.expanded.done {
            self.expand_more();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::further;

    #[test]
    fn later_pages_keep_the_choice() {
        assert_eq!(further("https://a/catalog/movie/top.json", 0), "https://a/catalog/movie/top.json");
        assert_eq!(further("https://a/catalog/movie/top.json", 50), "https://a/catalog/movie/top/skip=50.json");
        assert_eq!(further("https://a/x/catalog/movie/top/genre=Drama.json", 50), "https://a/x/catalog/movie/top/genre=Drama&skip=50.json");
    }
}
