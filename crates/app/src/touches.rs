//! What is felt more than used: short sounds, the scenes of an idle hour, a word each evening, what is
//! new in a version, and a copy of what the owner made here.

use crate::mine::{local, now};
use crate::{later, on_screen, tablet, with_app, App, Fresh, FreshLine, Saver, HOME};
use mawj_core::cache::write_whole;
use mawj_core::settings::Settings;
use mawj_core::when;
use serde_json::{json, Value};
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::collections::HashSet;
use std::time::{Duration, Instant};

pub const OPEN: usize = 0;
pub const BACK: usize = 1;
pub const GLINT: usize = 2;
pub const WRONG: usize = 3;
const SOUNDS: [(&str, &[u8]); 5] = [
    ("open.ogg", include_bytes!("../sounds/open.ogg")),
    ("back.ogg", include_bytes!("../sounds/back.ogg")),
    ("glint.ogg", include_bytes!("../sounds/glint.ogg")),
    ("wrong.ogg", include_bytes!("../sounds/wrong.ogg")),
    ("sea.ogg", include_bytes!("../sounds/sea.ogg")),
];
const SCENE: Duration = Duration::from_secs(12);
/// The alarms of the evenings: a week of them, by the day of the week, and as many for what is remembered.
const EVENINGS: i32 = 910_000;
const NEWEST: &str = "https://api.github.com/repos/halhudhli/Mawj_rust/releases?per_page=1";
const VERSION: &str = "0.22";
const NEWS: [(&str, &str); 4] = [
    ("ست افتتاحيات", "القطرة وانحسار الماء والمنارة وخريطة النجوم وجوف الموجة وقاعة العرض، ومن كل منها تخرج الرئيسية. تُختار من «المظهر»، وتُتخطى بلمسة."),
    ("البوسترات تتناوب", "للعمل أكثر من بوستر: ترتفع موجة فوق الظاهر وتترك الذي بعده، والعربي أولاً."),
    ("ويدجت «المشهد»", "آخر عمل لم يكتمل على شاشة التابلت نفسها، بصورته وموضع التوقف، ويُفتح بلمسة."),
    ("موجة التقدم", "شريط متابعة المشاهدة صار موجة ذهبية."),
];

pub struct Touches {
    /// When a finger was last here.
    pub last: Instant,
    pub undo: Option<Box<dyn FnOnce(&mut App)>>,
    idle: Timer,
    scenes: Vec<(String, String)>,
    scene: usize,
    front: bool,
    slides: Timer,
    clock: Timer,
    /// The address of a newer version.
    pub newer: Option<(String, String)>,
    asked: bool,
    planned: String,
    /// «الجديد» waits for the opening scene to end.
    pub fresh_waits: bool,
    /// How many pictures in a second the last opening scene had.
    pub opener_rate: u32,
    /// What «المشهد» says now, and the work it was touched for.
    pub scene_said: String,
    pub jump: Option<mawj_core::model::Title>,
    pub jump_clock: Timer,
}

impl Default for Touches {
    fn default() -> Self {
        Touches { last: Instant::now(), undo: None, idle: Timer::default(), scenes: Vec::new(), scene: 0, front: false, slides: Timer::default(), clock: Timer::default(), newer: None, asked: false, planned: String::new(), fresh_waits: false, opener_rate: 0, scene_said: String::new(), jump: None, jump_clock: Timer::default() }
    }
}

pub fn wire(ui: &crate::MainWindow, app: &mut App) {
    ui.global::<Saver>().on_leave(|| later(|app| app.saver_close()));
    ui.global::<Fresh>().on_close(|| {
        later(|app| {
            if let Some(ui) = app.ui.upgrade() {
                ui.global::<Fresh>().set_open(false);
            }
        })
    });
    ui.on_toast_acted(|| {
        later(|app| {
            if let Some(ui) = app.ui.upgrade() {
                ui.set_toast("".into());
            }
            if let Some(f) = app.touches.undo.take() {
                f(app);
            }
        })
    });
    app.touches.idle.start(TimerMode::Repeated, Duration::from_secs(10), || with_app(|app| app.idle_look()));
    Timer::single_shot(Duration::from_secs(40), || with_app(|app| app.evenings_plan(false)));
    let folder = app.dir.join("sounds");
    let missing = SOUNDS.iter().any(|s| std::fs::metadata(folder.join(s.0)).map(|m| m.len()).ok() != Some(s.1.len() as u64));
    if missing {
        let _ = std::fs::create_dir_all(&folder);
        for (name, data) in SOUNDS {
            let _ = std::fs::write(folder.join(name), data);
        }
    }
    let first: Vec<std::path::PathBuf> = SOUNDS[..4].iter().map(|s| folder.join(s.0)).collect();
    app.rt.spawn_blocking(move || tablet::sounds(&first));
}

fn number(version: &str) -> Option<u64> {
    version.rsplit('.').next()?.parse().ok()
}

impl App {
    // ------------------------------------------------------------ sounds

    pub fn sound(&self, which: usize) {
        let quiet = self.cinema.playing.is_some() || self.cast_on();
        if self.settings.sounds && !quiet && self.settings.loud > 0 {
            let loud = self.settings.loud as f32 / 100.0;
            self.rt.spawn_blocking(move || tablet::chime(which, loud));
        }
    }

    /// The calm sea is heard on the home page alone, and never over a film.
    pub fn sea_look(&self) {
        let home = self.ui.upgrade().is_some_and(|ui| ui.get_tab() == 0 && ui.get_layer() < 2);
        let on = self.settings.calm_sea && home && self.cinema.playing.is_none() && self.settings.loud > 0;
        let (path, loud) = (self.dir.join("sounds").join("sea.ogg"), self.settings.loud as f32 / 100.0 * 0.35);
        self.rt.spawn_blocking(move || tablet::sea(on, &path, loud));
    }

    // ------------------------------------------------------------ the scenes of an idle hour

    fn idle_look(&mut self) {
        self.sea_look();
        let Some(ui) = self.ui.upgrade() else { return };
        let g = ui.global::<Saver>();
        let minutes = u64::from(self.settings.saver);
        let rests = ui.get_layer() < 2 && !ui.get_mate_over() && !ui.get_live_split() && self.cinema.playing.is_none();
        if !g.get_open() && minutes > 0 && rests && self.touches.last.elapsed() >= Duration::from_secs(minutes * 60) {
            self.saver_open();
        }
    }

    pub fn saver_open(&mut self) {
        self.mine_load();
        let mut all: Vec<(String, String)> = self.mine.watched_works().into_iter().filter_map(|t| Some((t.name, t.background?))).take(60).collect();
        if all.len() < 4 {
            all.extend(self.pages[HOME].sections.iter().flat_map(|s| &s.items).filter_map(|t| Some((t.name.clone(), t.background.clone()?))).take(40));
        }
        all.dedup_by(|a, b| a.1 == b.1);
        self.touches.scene = if all.is_empty() { 0 } else { now() as usize % all.len() };
        self.touches.scenes = all;
        if let Some(ui) = self.ui.upgrade() {
            let g = ui.global::<Saver>();
            g.set_a(Default::default());
            g.set_b(Default::default());
            g.set_name("".into());
            g.set_open(true);
        }
        tablet::lit(true);
        self.saver_clock();
        self.saver_scene();
        self.touches.slides.start(TimerMode::Repeated, SCENE, || with_app(|app| app.saver_scene()));
        self.touches.clock.start(TimerMode::Repeated, Duration::from_secs(5), || with_app(|app| app.saver_clock()));
    }

    fn saver_clock(&self) {
        let l = local(now());
        if let Some(ui) = self.ui.upgrade() {
            let g = ui.global::<Saver>();
            g.set_clock(tablet::clock(0.0).into());
            g.set_day(format!("{} {} {}", when::WEEK[when::weekday(l.days)], l.day, crate::mine::MONTHS[(l.month - 1).clamp(0, 11) as usize]).into());
        }
    }

    fn saver_scene(&mut self) {
        let t = &mut self.touches;
        if t.scenes.is_empty() {
            return;
        }
        t.scene = (t.scene + 1) % t.scenes.len();
        let (name, url) = t.scenes[t.scene].clone();
        let (w, h) = self.ui.upgrade().map_or((1280, 800), |ui| (ui.window().size().width, ui.window().size().height));
        // A little larger than the screen would need more than it gives.
        let (w, h) = (w.clamp(480, 1920), h.clamp(480, 1920));
        self.ask_picture(vec![url], w, h, 0.0, move |app, p| {
            let (Some(p), Some(ui)) = (p, app.ui.upgrade()) else { return };
            let g = ui.global::<Saver>();
            if !g.get_open() {
                return;
            }
            app.touches.front ^= true;
            if app.touches.front { g.set_b(p) } else { g.set_a(p) }
            g.set_front_b(app.touches.front);
            g.set_way(!app.touches.front);
            g.set_name(name.into());
        });
    }

    pub fn touches_resting(&self) -> bool {
        self.ui.upgrade().is_some_and(|ui| ui.global::<Saver>().get_open())
    }

    pub fn saver_close(&mut self) {
        self.touches.slides.stop();
        self.touches.clock.stop();
        tablet::lit(false);
        if let Some(ui) = self.ui.upgrade() {
            let g = ui.global::<Saver>();
            g.set_open(false);
            g.set_a(Default::default());
            g.set_b(Default::default());
        }
    }

    // ------------------------------------------------------------ a word each evening

    /// There is something new to say.
    pub fn evenings_soon(&mut self) {
        self.touches.planned.clear();
        self.evenings_plan(false);
    }

    /// Once a day the evenings ahead are written down: one work each, and what was watched on that day before.
    pub fn evenings_plan(&mut self, again: bool) {
        let day = crate::family::today_here();
        if !again && self.touches.planned == day || !tablet::may_tell() && !again {
            return;
        }
        let s = self.settings;
        if self.kids_on() || self.private_on() {
            return;
        }
        self.touches.planned = day.clone();
        self.mine_load();
        if self.mine_fetch(|app| app.evenings_plan(true)) {
            return;
        }
        let path = self.dir.join("evenings.json");
        let mut said: Vec<String> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        // What was chosen for this evening may be chosen again until it is told.
        said.retain(|s| !s.starts_with(&day));
        let known: HashSet<&str> = said.iter().filter_map(|s| s.split_once('|')).map(|s| s.1).collect();
        // What goes with what was watched last, one of each in turn.
        let mut picks: Vec<(String, String, String)> = Vec::new();
        let rows: Vec<_> = self.isles.tips.iter().collect();
        for at in 0..20 {
            for r in &rows {
                let because = r.title.split('«').nth(1).and_then(|x| x.split('»').next()).unwrap_or_default();
                if let Some(t) = r.items.get(at).filter(|t| !known.contains(t.id.as_str()) && !self.was_watched(&t.id) && picks.iter().all(|p| p.0 != t.id)) {
                    picks.push((t.id.clone(), t.name.clone(), because.to_string()));
                }
            }
        }
        let today = when::day(&day).unwrap_or(0);
        let hour = s.evening_hour.min(23);
        let begins = self.mine.first_times();
        let mut plan: Vec<(i32, Option<(String, String)>)> = Vec::new();
        let mut picks = picks.into_iter();
        for ahead in 0..7 {
            let d = today + ahead;
            let iso = mawj_core::details::day_of(d);
            let slot = d.rem_euclid(7) as i32;
            let late = ahead == 0 && local(now()).hour as u32 >= hour;
            let pick = if s.evening && !late { picks.next() } else { None };
            if let (Some(p), true) = (&pick, ahead == 0) {
                said.push(format!("{day}|{}", p.0));
            }
            plan.push((EVENINGS + slot, pick.map(|(_, name, because)| (format!("{iso}T{hour:02}"), format!("اقتراح المساء: «{name}»، لأنه تمت مشاهدة «{because}»")))));
            let old = begins.iter().filter(|b| s.memories && b.1[5..] == iso[5..] && b.1[..4] < iso[..4]).min_by(|a, b| a.1.cmp(&b.1));
            let memory = old.filter(|_| !late).map(|(name, on)| {
                let years = iso[..4].parse::<usize>().unwrap_or(0) - on[..4].parse::<usize>().unwrap_or(0);
                let ago = crate::person::counted(years, ["سنة", "سنتين", "سنوات", "سنة", "سنة"]);
                (format!("{iso}T{hour:02}"), format!("في مثل هذا اليوم قبل {ago} بدأت مشاهدة «{name}»"))
            });
            plan.push((EVENINGS + 10 + slot, memory));
        }
        said = said.split_off(said.len().saturating_sub(300));
        log::info!("evenings: {}", plan.iter().filter(|p| p.1.is_some()).count());
        self.rt.spawn_blocking(move || {
            let _ = write_whole(&path, &serde_json::to_vec(&said).unwrap_or_default());
            for (id, one) in plan {
                match one {
                    Some((when, text)) => drop(tablet::remind(id, &when, &text)),
                    None => tablet::forget(id),
                }
            }
        });
    }

    // ------------------------------------------------------------ what is new

    /// Shown once after a new version, and not to someone who has just begun.
    pub fn fresh_look(&mut self) {
        let path = self.dir.join("version");
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        if old == VERSION {
            return;
        }
        let _ = write_whole(&path, VERSION.as_bytes());
        if self.dir.join("me.json").exists() || self.dir.join("settings.json").exists() {
            if self.opener_goes() {
                self.touches.fresh_waits = true;
            } else {
                Timer::single_shot(Duration::from_millis(1800), || with_app(|app| app.fresh_show()));
            }
        }
    }

    pub fn fresh_show(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let g = ui.global::<Fresh>();
        g.set_version(VERSION.into());
        g.set_title("افتتاحيات موج".into());
        g.set_lines(ModelRc::new(VecModel::from(NEWS.iter().map(|n| FreshLine { name: n.0.into(), about: n.1.into() }).collect::<Vec<_>>())));
        g.set_open(true);
    }

    /// Whether a newer version has been published. Asked for once each time the app is opened, or by hand.
    pub fn newer_look(&mut self, by_hand: bool) {
        if self.touches.asked && !by_hand {
            return;
        }
        self.touches.asked = true;
        let mine = option_env!("GITHUB_RUN_NUMBER").and_then(|n| n.parse::<u64>().ok()).unwrap_or(if cfg!(debug_assertions) { 0 } else { u64::MAX });
        let net = self.net.clone();
        let at = std::env::var("MAWJ_NEWEST").unwrap_or(NEWEST.into());
        self.rt.spawn(async move {
            let got = net.text(&at).await.ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
            on_screen(move |app| {
                let Some(v) = got else {
                    if by_hand {
                        app.toast("تعذّر السؤال عن النسخة الجديدة");
                    }
                    return;
                };
                // The list holds the newest first.
                let v = v.get(0).cloned().unwrap_or(v);
                let tag = v.get("tag_name").and_then(Value::as_str).unwrap_or_default().trim_start_matches('v').to_string();
                let file = v.get("assets").and_then(Value::as_array).into_iter().flatten().filter_map(|a| a.get("browser_download_url")?.as_str()).find(|u| u.ends_with(".apk") && !u.contains("-tv")).map(String::from);
                match (number(&tag), file) {
                    (Some(n), Some(file)) if n > mine => {
                        app.touches.newer = Some((tag.clone(), file));
                        app.toast_with(&format!("صدرت النسخة {tag}"), "تنزيل", |app| app.newer_get());
                    }
                    _ if by_hand => app.toast("هذه أحدث نسخة"),
                    _ => {}
                }
                if app.ui.upgrade().is_some_and(|ui| ui.get_tab() == crate::shelf::SETTINGS as i32) {
                    app.show_settings();
                }
            });
        });
    }

    pub fn newer_get(&mut self) {
        match self.touches.newer.clone() {
            Some((_, file)) => {
                if !tablet::open_page(&file) {
                    self.toast("تعذّر فتح صفحة التنزيل");
                }
            }
            None => self.newer_look(true),
        }
    }

    // ------------------------------------------------------------ a copy of what was made here

    /// Everything the owner made on this tablet, without a key, a password or the address of an add-on.
    pub fn copy_make(&mut self) {
        let read = |name: &str| std::fs::read(self.dir.join(name)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or(Value::Null);
        let day = crate::family::today_here();
        let all = json!({ "mawj": 1, "day": day, "settings": self.settings, "diary": read("diary.json"), "marks": self.cinema.tools.marks, "family": self.home.all, "progress": self.me.progress, "library": self.me.library, "who": self.who() });
        let name = format!("mawj-copy-{day}.json");
        let made = tablet::public_downloads().into_iter().find_map(|d| {
            std::fs::create_dir_all(&d).ok()?;
            std::fs::write(d.join(&name), all.to_string()).ok()?;
            Some(d)
        });
        match made {
            Some(d) => self.toast(&format!("حُفظت النسخة في {}: {name}", if d.ends_with("Download") { "التنزيلات".to_string() } else { d.display().to_string() })),
            None => self.toast("تعذّر حفظ النسخة على هذا الجهاز"),
        }
    }

    pub fn copy_take(&mut self) {
        self.pick_then("file", |app, file| {
            let Some(file) = file else { return };
            let got = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).filter(|v| v.get("mawj").is_some());
            match got {
                Some(v) => app.copy_read(v),
                None => app.toast("هذا الملف ليس نسخة احتياطية من موج"),
            }
        });
    }

    fn copy_read(&mut self, mut v: Value) {
        let mut take = |k: &str| v.get_mut(k).map(Value::take).unwrap_or(Value::Null);
        if let Ok(s) = serde_json::from_value::<Settings>(take("settings")) {
            self.settings = s;
            self.apply_settings();
            self.save_settings();
        }
        let diary = take("diary");
        if !diary.is_null() && write_whole(&self.dir.join("diary.json"), diary.to_string().as_bytes()).is_ok() {
            self.works_reload();
        }
        if let Ok(m) = serde_json::from_value(take("marks")) {
            self.cinema.tools.marks = m;
            self.save_marks();
        }
        if let Ok(f) = serde_json::from_value(take("family")) {
            self.home.all = f;
            self.home_save();
        }
        // Only for the profile it was made in, and beside what is here: the later of two wins.
        if take("who").as_str() == Some(self.who().as_str()) {
            if let Ok(p) = serde_json::from_value(take("progress")) {
                self.me.progress = mawj_core::watching::joined(p, std::mem::take(&mut self.me.progress));
            }
            if let Ok(l) = serde_json::from_value(take("library")) {
                self.me.library = mawj_core::library::joined(l, std::mem::take(&mut self.me.library));
            }
            self.save_me();
        }
        self.private_show();
        self.kids_sync();
        self.world_apply();
        self.build_going();
        self.show_settings();
        self.toast("عادت النسخة الاحتياطية");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!((number("0.21.95"), number("v0.20.91"), number("x")), (Some(95), Some(91), None));
        assert!(number("0.21.95") > number("0.20.91"));
    }
}
