//! «توسيع»: one row opened into a whole page, which goes on for as long as the add-on has more.

use crate::{card, later, on_screen, App, Row};
use mawj_core::addon;
use mawj_core::model::Section;
use slint::{Model, ModelRc, VecModel};
use std::time::Duration;

pub const EXPANDED: usize = 5;
const KEY: &str = "expanded";
/// Far more than anyone scrolls through, and little enough to keep.
const MOST: usize = 1000;
const PER_PAGE: usize = 200;

#[derive(Default)]
pub struct Expanded {
    /// The page and row it was opened from.
    from: Option<(usize, String)>,
    /// Where the rest comes from; empty for the owner's own list.
    url: String,
    asked: usize,
    loading: bool,
    done: bool,
    turn: u64,
}

pub fn wire(ui: &crate::MainWindow) {
    ui.on_expand(|page, key| later(move |app| app.expand(page as usize, &key)));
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
    pub fn expand(&mut self, page: usize, key: &str) {
        let Some(s) = self.pages.get(page).and_then(|p| p.sections.iter().find(|s| s.key == key)).cloned() else { return };
        let Some(ui) = self.ui.upgrade() else { return };
        self.used.retain(|u| u.0 != EXPANDED);
        let turn = self.expanded.turn + 1;
        let url = self.row_urls.get(key).cloned().unwrap_or_default();
        self.expanded = Expanded { from: Some((page, key.to_string())), done: url.is_empty(), url, turn, ..Default::default() };
        ui.set_expanded_title(s.title.as_str().into());
        ui.set_expanded_end(self.expanded.done);
        let cards = ModelRc::new(VecModel::from(s.items.iter().map(card).collect::<Vec<_>>()));
        ui.set_expanded_cards(cards.clone());
        let p = &mut self.pages[EXPANDED];
        p.rows.set_vec(vec![Row { key: KEY.into(), title: s.title.as_str().into(), loading: false, cards }]);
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
        if self.pages[page].sections.iter().any(|s| s.key == key) { self.expand(page, &key) } else { self.close_expanded() }
    }

    fn expand_more(&mut self) {
        let e = &mut self.expanded;
        if e.loading || e.done {
            return;
        }
        e.loading = true;
        // The first page is asked for again: the row holds only its beginning.
        let (net, url, turn) = (self.net.clone(), further(&e.url, e.asked), e.turn);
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
        self.expanded.loading = false;
        let (Some(ui), Some(s)) = (self.ui.upgrade(), self.pages[EXPANDED].sections.first_mut()) else { return };
        let first = self.expanded.asked == 0;
        // An add-on that knows no further pages answers with the same titles, or not at all.
        let list = got.unwrap_or_default();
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
