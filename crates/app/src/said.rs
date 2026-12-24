//! Puts the translation on a title's page: what is known at once, the rest when it comes.

use crate::{later, on_screen, App};
use mawj_core::details::Details;
use mawj_core::translate::{self, Trouble, Words, SERVER};
use std::time::Instant;

#[derive(Default)]
pub struct Said {
    pub words: Words,
    /// The owner's own key. It stays in the app's folder on this tablet.
    key: Option<String>,
    trying: bool,
    asking: bool,
    /// After a refusal nothing is asked before this.
    quiet_until: Option<Instant>,
}

const KEY_FILE: &str = "words.key";

pub fn server() -> String {
    std::env::var("MAWJ_WORDS_SERVER").unwrap_or_else(|_| SERVER.into())
}

pub fn wire(ui: &crate::MainWindow, app: &mut App) {
    app.said.words = Words::load(&app.dir);
    app.said.key = std::fs::read_to_string(app.dir.join(KEY_FILE)).ok().and_then(|k| translate::clean_key(&k));
    ui.on_words_page(|| {
        if !crate::tablet::open_page("https://aistudio.google.com/apikey") {
            later(|app| app.toast("تعذّر فتح المتصفح"));
        }
    });
    ui.on_words_paste(|| later(|app| app.words_paste()));
    ui.on_words_save(|k| later(move |app| app.words_save(&k)));
    ui.on_words_drop(|| later(|app| app.words_drop()));
    app.words_show("");
}

impl Said {
    /// The key, for whoever has something to ask.
    pub fn secret(&self) -> Option<String> {
        self.key.clone()
    }
}

impl App {
    pub fn words_show(&self, note: &str) {
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_words_ready(self.said.key.is_some());
        ui.set_words_busy(self.said.trying);
        ui.set_words_note(note.into());
        // The end of it is enough to tell one key from another.
        ui.set_words_line(match &self.said.key {
            Some(k) => format!("محفوظ على هذا الجهاز، وينتهي بـ {}", &k[k.len() - 4..]).into(),
            None => "لم يُضف مفتاح بعد".into(),
        });
    }

    fn words_paste(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        match translate::clean_key(&crate::tablet::clipboard()) {
            Some(k) => {
                ui.set_words_text(k.into());
                self.words_show("");
            }
            None => self.words_show("لا يوجد في الحافظة ما يشبه المفتاح. يُنسخ المفتاح أولاً من صفحته."),
        }
    }

    fn words_save(&mut self, pasted: &str) {
        if self.said.trying {
            return;
        }
        let Some(key) = translate::clean_key(pasted) else { return self.words_show("هذا ليس مفتاحاً كاملاً") };
        self.said.trying = true;
        self.words_show("تجري تجربة المفتاح…");
        let net = self.net.clone();
        self.rt.spawn(async move {
            let answer = translate::ask(&net, &server(), &key, &translate::trial()).await;
            on_screen(move |app| app.words_tried(key, answer.err()));
        });
    }

    fn words_tried(&mut self, key: String, trouble: Option<Trouble>) {
        self.said.trying = false;
        // Only a key that can never work is turned away.
        let (keep, note) = match &trouble {
            None => (true, "المفتاح يعمل، وتبدأ الترجمة من الآن".to_string()),
            Some(Trouble::Refused) => (false, "رُفض المفتاح. يُرجى التأكد من نسخه كاملاً.".into()),
            Some(Trouble::Place) => (false, "خدمة Gemini غير متاحة من هذا البلد".into()),
            Some(Trouble::DayOver) => (true, "حُفظ المفتاح، وقد انتهى حدّه لهذا اليوم".into()),
            Some(Trouble::Busy) => (true, "حُفظ المفتاح، والخدمة مزدحمة الآن".into()),
            Some(Trouble::Other(e)) => (false, format!("تعذّرت تجربة المفتاح، ولم يُحفظ. ({e})")),
        };
        if keep {
            if mawj_core::cache::write_whole(&self.dir.join(KEY_FILE), key.as_bytes()).is_err() {
                return self.words_show("تعذّر حفظ المفتاح على هذا الجهاز");
            }
            self.said.key = Some(key);
            self.said.quiet_until = trouble.map(|t| Instant::now() + t.wait());
            if let Some(ui) = self.ui.upgrade() {
                ui.set_words_text("".into());
            }
        }
        self.words_show(&note);
    }

    fn words_drop(&mut self) {
        let _ = std::fs::remove_file(self.dir.join(KEY_FILE));
        self.said.key = None;
        self.words_show("حُذف المفتاح");
    }

    /// The page as it is shown. The page itself keeps the add-on's own words.
    pub fn in_words(&self, d: &Details) -> Details {
        let mut d = d.clone();
        if self.settings.translate {
            let w = &self.said.words;
            d.title.name = d.arabic.clone().unwrap_or_else(|| w.name(&d.title.name).to_string());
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
        let Some(key) = self.said.key.clone() else { return };
        let wish = self.said.words.wish(d, self.title.season);
        if wish.is_empty() {
            return;
        }
        self.said.asking = true;
        let (net, page, season) = (self.net.clone(), d.title.key(), self.title.season);
        self.rt.spawn(async move {
            let answer = translate::ask(&net, &server(), &key, &wish).await;
            on_screen(move |app| {
                app.said.asking = false;
                let learned = match answer {
                    Ok(a) => {
                        log::info!("translated: {} parts", a.len());
                        app.said.words.learn(a)
                    }
                    Err(t) => {
                        log::warn!("no translation: {t:?}");
                        app.said.quiet_until = Some(Instant::now() + t.wait());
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
