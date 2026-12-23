//! Puts the translation on a title's page: what is known at once, the rest when it comes.

use crate::{on_screen, App};
use mawj_core::details::Details;
use mawj_core::translate::{self, Words, SERVER};
use std::sync::OnceLock;
use std::time::Instant;

#[derive(Default)]
pub struct Said {
    pub words: Words,
    asking: bool,
    /// After a refusal nothing is asked before this.
    quiet_until: Option<Instant>,
}

/// The service's address and key. The build puts the key in from a secret; the preview may name its own.
fn service() -> Option<&'static (String, String)> {
    static KEY: OnceLock<Option<(String, String)>> = OnceLock::new();
    KEY.get_or_init(|| {
        let key = std::env::var("MAWJ_WORDS_KEY").unwrap_or_else(|_| String::from_utf8(crate::faces::unlocked(include_bytes!(concat!(env!("OUT_DIR"), "/word")))).unwrap_or_default());
        let server = std::env::var("MAWJ_WORDS_SERVER").unwrap_or_else(|_| SERVER.into());
        (!key.is_empty()).then_some((server, key))
    })
    .as_ref()
}

pub fn wire(ui: &crate::MainWindow, app: &mut App) {
    app.said.words = Words::load(&app.dir);
    ui.set_words_ready(service().is_some());
}

impl App {
    /// The page as it is shown. The page itself keeps the add-on's own words.
    pub fn in_words(&self, d: &Details) -> Details {
        let mut d = d.clone();
        if self.settings.translate {
            let w = &self.said.words;
            d.title.name = w.name(&d.title.name).to_string();
            if let Some(a) = d.title.description.as_deref().and_then(|a| w.about(a)) {
                d.title.description = Some(a.to_string());
            }
            for n in &mut d.directors {
                *n = w.name(n).to_string();
            }
            for p in &mut d.cast {
                p.name = w.name(&p.name).to_string();
                p.role = p.role.take().map(|r| w.name(&r).to_string());
            }
        }
        d
    }

    pub fn ask_words(&mut self) {
        let Some(d) = self.title.details.as_ref().filter(|_| self.settings.translate) else { return };
        if self.said.asking || self.said.quiet_until.is_some_and(|t| Instant::now() < t) {
            return;
        }
        let Some((server, key)) = service() else { return };
        let wish = self.said.words.wish(d, self.title.season);
        if wish.is_empty() {
            return;
        }
        self.said.asking = true;
        let (net, page, season) = (self.net.clone(), d.title.key(), self.title.season);
        self.rt.spawn(async move {
            let answer = translate::ask(&net, server, key, &wish).await;
            on_screen(move |app| {
                app.said.asking = false;
                let learned = match answer {
                    Ok(a) => {
                        log::info!("translated: {} parts", a.len());
                        app.said.words.learn(a)
                    }
                    Err(t) => {
                        log::warn!("no translation: {}", t.why);
                        app.said.quiet_until = Some(Instant::now() + t.wait);
                        false
                    }
                };
                if learned {
                    let whole = app.said.words.whole();
                    app.rt.spawn_blocking(move || translate::keep(whole));
                    app.say_again();
                }
                // Another page or season may have been opened while this one was on its way.
                let same = app.title.details.as_ref().is_some_and(|d| d.title.key() == page) && app.title.season == season;
                if !same {
                    app.ask_words();
                }
            });
        });
    }
}
