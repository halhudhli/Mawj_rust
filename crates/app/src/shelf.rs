//! The settings page: its sections, the add-ons, and every row that an add-on gives.

use crate::pictures::Job;
use crate::{later, on_screen, poster_urls, tablet, App, Chip, Place, Setting, SettingSection, ShelfRow, HOME};
use mawj_core::account::manifest_url;
use mawj_core::addon::{self, Manifest, RowRequest, ROW_LIMIT};
use mawj_core::home;
use mawj_core::model::Section;
use mawj_core::settings::Settings;
use mawj_core::shelf::{count, does, why, Line, Own, Shelves};
use slint::{Image, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

pub const SETTINGS: usize = 5;
const ADDONS: i32 = 1;
const HOME_PAGE: i32 = 2;
const PEEKS: usize = 6;
pub const SKIPS: &[u32] = &[5, 10, 15, 30];

/// What came of asking for a row.
enum News {
    Here(usize, Vec<Vec<String>>),
    Missing(String),
}

#[derive(Default)]
pub struct Shelf {
    all: Shelves,
    known: HashMap<String, Result<Manifest, String>>,
    news: HashMap<String, News>,
    asked: HashSet<String>,
    section: i32,
    words: String,
    /// The add-on whose rows are on the page, and which of them.
    open: Option<String>,
    filter: i32,
    keys: Vec<String>,
    settings: Rc<VecModel<Setting>>,
    lines: Rc<VecModel<ShelfRow>>,
    rows: Rc<VecModel<ShelfRow>>,
    home: Rc<VecModel<ShelfRow>>,
    home_keys: Vec<String>,
    soon: Timer,
    typing: Timer,
    adding: bool,
    pictures: u64,
}

pub fn wire(ui: &crate::MainWindow, app: &mut App) {
    let s = &mut app.shelf;
    s.all = Shelves::load(&app.dir);
    s.section = 4;
    ui.set_settings(s.settings.clone().into());
    ui.set_shelf_lines(s.lines.clone().into());
    ui.set_shelf_rows(s.rows.clone().into());
    ui.set_shelf_home(s.home.clone().into());
    ui.on_settings_pick(|i| later(move |app| app.settings_pick(i)));
    ui.on_settings_words(|w| {
        later(move |app| {
            app.shelf.words = w.trim().to_string();
            app.shelf.typing.start(TimerMode::SingleShot, Duration::from_millis(200), || later(|app| app.show_settings()));
        })
    });
    ui.on_settings_again(|| later(|app| app.show_settings()));
    ui.on_setting_step(|id, by| later(move |app| app.setting_step(id, by)));
    ui.on_shelf_switch(|i, on| later(move |app| app.shelf_switch(i as usize, on)));
    ui.on_shelf_carry(|a, b| later(move |app| app.shelf_carry(a as usize, b as usize)));
    ui.on_shelf_open(|i| later(move |app| app.shelf_open(i as usize)));
    ui.on_shelf_close(|| later(|app| app.shelf_close()));
    ui.on_shelf_filter(|i| {
        later(move |app| {
            app.shelf.filter = i;
            app.show_rows(true);
        })
    });
    ui.on_shelf_row_switch(|i, on| later(move |app| app.shelf_row_switch(false, i as usize, on)));
    ui.on_shelf_home_switch(|i, on| later(move |app| app.shelf_row_switch(true, i as usize, on)));
    ui.on_shelf_row_carry(|a, b| later(move |app| app.shelf_row_carry(false, a as usize, b as usize)));
    ui.on_shelf_home_carry(|a, b| later(move |app| app.shelf_row_carry(true, a as usize, b as usize)));
    ui.on_shelf_row_again(|i| later(move |app| app.shelf_row_again(i as usize)));
    ui.on_shelf_row_need(|i| later(move |app| app.shelf_row_need(i as usize)));
    ui.on_shelf_all(|on| later(move |app| app.shelf_all(on)));
    ui.on_shelf_reload(|| later(|app| app.shelf_reload()));
    ui.on_shelf_drop(|| later(|app| app.shelf_drop()));
    ui.on_shelf_fetch(|| later(|app| app.shelf_fetch()));
    ui.on_shelf_add(|url| later(move |app| app.shelf_add(&url)));
    ui.on_shelf_paste(|| {
        later(|app| {
            let text = tablet::clipboard();
            let Some(ui) = app.ui.upgrade() else { return };
            match text.trim() {
                "" => ui.set_shelf_note("لا يوجد رابط في الحافظة".into()),
                t => {
                    ui.set_shelf_text(t.into());
                    ui.set_shelf_note("".into());
                }
            }
        })
    });
}

/// The settings that are a switch, a number or a button: section, heading above, name, what it does.
struct Item(i32, i32, &'static str, &'static str, &'static str, i32);
const SWITCH: i32 = 0;
const STEPS: i32 = 1;
const BUTTON: i32 = 2;
const PLAIN: i32 = 3;
const ITEMS: &[Item] = &[
    Item(60, 0, "", "حساب نوفيو", "", BUTTON),
    Item(6, 0, "", "تذكّر الملف", "يُفتح آخر ملف مباشرة، والملف المقفل يطلب رمزه دائماً", SWITCH),
    Item(11, 0, "", "المزامنة إلى الحساب", "يُرسل موضع التوقف وتغييرات المكتبة إلى حساب نوفيو", SWITCH),
    Item(66, 0, "", "تعديل الملف", "الاسم والصورة والرمز، وملف الأطفال", BUTTON),
    Item(80, 0, "المتابعة", "Trakt", "", BUTTON),
    Item(81, 0, "", "Simkl", "", BUTTON),
    Item(82, 0, "", "AniList", "", BUTTON),
    Item(67, 0, "نسخة احتياطية", "حفظ نسخة", "الإعدادات والقوائم والملاحظات والسجل في ملف واحد، دون المفاتيح والإضافات", BUTTON),
    Item(68, 0, "", "استعادة نسخة", "من ملف حُفظ من موج", BUTTON),
    Item(2, 2, "ما يظهر فيها", "التبديل التلقائي", "يتبدّل المعروض الآن كل ثماني ثوانٍ", SWITCH),
    Item(5, 2, "", "متابعة المشاهدة", "يظهر صف ما لم تكتمل مشاهدته", SWITCH),
    Item(30, 2, "", "الحلقة القادمة", "بطاقة لأقرب حلقة مما يُتابَع", SWITCH),
    Item(31, 2, "", "الجزر", "المنصات والاستوديوهات ومجموعات الحساب", SWITCH),
    Item(32, 2, "", "أفضل 10", "الأكثر مشاهدة اليوم، مرقّمة", SWITCH),
    Item(33, 2, "", "لأنه تمت مشاهدة…", "أعمال تشبه آخر ما شوهد", SWITCH),
    Item(3, 2, "", "بوصلة المزاج", "صف يجمع من الرئيسية ما يناسب المزاج المختار", SWITCH),
    Item(4, 2, "", "شارة التقييم", "يظهر التقييم على البوستر", SWITCH),
    Item(37, 2, "كلمة كل مساء", "اقتراح المساء", "تنبيه واحد بعمل يناسب آخر ما شوهد", SWITCH),
    Item(38, 2, "", "ذكريات المشاهدة", "تنبيه في اليوم الذي بدأت فيه مشاهدة عمل قبل سنة أو أكثر", SWITCH),
    Item(45, 2, "", "وقت التنبيه", "", STEPS),
    Item(64, 3, "", "الثيم", "", BUTTON),
    Item(28, 3, "", "الثيم حسب الوقت", "الفجر من السادسة صباحاً إلى السادسة مساءً، والثيم المختار ليلاً", SWITCH),
    Item(61, 3, "", "الخطوط", "", BUTTON),
    Item(65, 3, "", "شارات المصادر", "", BUTTON),
    Item(42, 3, "", "حجم البوسترات", "في الصفوف كلها", STEPS),
    Item(39, 3, "", "تبديل البوسترات", "إن كان للعمل أكثر من بوستر تناوبت، العربي أولاً", SWITCH),
    Item(46, 3, "الافتتاحية", "ما يُفتح به موج", "مشهد قصير تخرج منه الصفحة، ويُتخطى بلمسة", STEPS),
    Item(74, 3, "", "مشاهدة الافتتاحية", "", BUTTON),
    Item(0, 3, "الحركة", "حركة الموج", "حركة الموجة الذهبية أسفل المعروض الآن", SWITCH),
    Item(1, 3, "", "الأيقونات المتحركة", "تتحرك أيقونة الصفحة عند فتحها", SWITCH),
    Item(35, 3, "الأصوات", "أصوات التنقل", "موجة قصيرة عند الفتح والرجوع، ولمعة عند الإضافة", SWITCH),
    Item(36, 3, "", "بحر هادئ", "صوت خافت في الرئيسية، يسكت عند التشغيل", SWITCH),
    Item(43, 3, "", "مستوى الأصوات", "", STEPS),
    Item(44, 3, "شاشة التوقف", "تبدأ بعد", "ساعة فوق مشاهد مما شوهد، وتُبقي الشاشة مضاءة", STEPS),
    Item(40, 4, "التنقل", "مقدار التقديم والتأخير", "بالزر أو باللمس المزدوج", STEPS),
    Item(13, 4, "", "السحب للتقديم", "بالسحب يميناً ويساراً على الشاشة", SWITCH),
    Item(12, 4, "", "السحب للسطوع والصوت", "السطوع من يسار الشاشة، والصوت من يمينها", SWITCH),
    Item(8, 4, "", "الضغط المطوّل للتسريع", "تتضاعف السرعة ما دام الإصبع على الشاشة", SWITCH),
    Item(14, 4, "المقدمة والحلقات", "زر تخطي المقدمة", "يظهر عند المقدمة والملخص والنهاية إن عُرف مكانها", SWITCH),
    Item(15, 4, "", "التخطي التلقائي", "تُتخطى المقدمة والملخص دون ضغط", SWITCH),
    Item(9, 4, "", "بطاقة الحلقة التالية", "تظهر في آخر الحلقة", SWITCH),
    Item(16, 4, "العرض", "النافذة العائمة عند الخروج", "يستمر العرض في نافذة صغيرة، من أندرويد 12", SWITCH),
    Item(10, 4, "", "فك الترميز العتادي", "أخف على البطارية، ويُطفأ إن ظهرت مشكلة في الصورة", SWITCH),
    Item(83, 4, "المصادر", "المصدر الذكي", "", BUTTON),
    Item(84, 4, "", "ديبريد", "", BUTTON),
    Item(85, 4, "", "خادم المنزل", "", BUTTON),
    Item(86, 4, "", "البلوقنز", "", BUTTON),
    Item(26, 4, "التورنت", "تشغيل التورنت", "يُشاهد العمل أثناء وصوله من أجهزة المشاركين فيه", SWITCH),
    Item(27, 4, "", "المشاركة أثناء المشاهدة", "تُرسل أجزاء مما وصل، ويتوقف كل شيء عند الخروج من المشغّل", SWITCH),
    Item(7, 5, "الترجمة", "الترجمة العربية تلقائياً", "تُختار عند بدء التشغيل إن وُجدت", SWITCH),
    Item(41, 5, "", "حجم الترجمة", "", STEPS),
    Item(20, 5, "", "خط عريض", "تُكتب الترجمة بخط أثقل", SWITCH),
    Item(21, 5, "", "خلفية للترجمة", "تظهر الترجمة فوق شريط داكن", SWITCH),
    Item(22, 5, "الصوت", "توضيح الحوار", "يرفع الكلام فوق الموسيقى", SWITCH),
    Item(23, 5, "", "صوت ليلي", "يخفض الأصوات العالية المفاجئة", SWITCH),
    Item(24, 5, "", "موازنة الصوت", "مستوى متقارب طوال العرض", SWITCH),
    Item(25, 5, "", "صوت محيطي للسماعات", "صوت أوسع عند استعمال سماعات الرأس", SWITCH),
    Item(17, 6, "التنزيلات", "التنزيل عبر الواي فاي فقط", "تنتظر التنزيلات عودة الواي فاي", SWITCH),
    Item(63, 6, "التخزين", "الملفات المؤقتة", "", BUTTON),
    Item(18, 6, "", "تذكّر عمليات البحث", "تظهر آخر الكلمات في صفحة البحث", SWITCH),
    Item(62, 7, "", "مفتاح Gemini", "يعمل به رفيق موج وترجمة الصفحات", BUTTON),
    Item(19, 7, "ما يعمل به", "ترجمة صفحات الأعمال", "الوصف بالعربية، والأسماء الصينية والكورية وغيرها بحروف إنجليزية", SWITCH),
    Item(70, 8, "", "الإصدار", "", PLAIN),
    Item(69, 8, "", "الجديد في هذه النسخة", "", BUTTON),
    Item(73, 8, "", "النسخ الجديدة", "", BUTTON),
    Item(71, 8, "", "الرخصة", "GPL-3.0", PLAIN),
    Item(72, 8, "", "سرعة الفتح", "", PLAIN),
];

fn is_on(s: &Settings, id: i32) -> bool {
    match id {
        0 => s.wave_motion,
        39 => s.poster_turn,
        1 => s.icon_motion,
        2 => s.hero_rotation,
        3 => s.mood_compass,
        4 => s.rating_badge,
        5 => s.continue_row,
        6 => s.remember_profile,
        7 => s.arabic_subtitles,
        8 => s.hold_speed,
        9 => s.next_card,
        10 => s.hardware,
        11 => s.sync_progress,
        12 => s.level_swipes,
        13 => s.seek_swipes,
        14 => s.skip_button,
        15 => s.skip_alone,
        16 => s.float_on_leave,
        17 => s.wifi_only,
        18 => s.keep_searches,
        19 => s.translate,
        20 => s.subtitle_bold,
        21 => s.subtitle_background,
        22 => s.clear_speech,
        23 => s.night_sound,
        24 => s.even_sound,
        25 => s.wide_sound,
        26 => s.torrents,
        27 => s.share_torrents,
        28 => s.theme_by_day,
        30 => s.next_row,
        31 => s.isles,
        32 => s.top_ten,
        33 => s.because,
        35 => s.sounds,
        36 => s.calm_sea,
        37 => s.evening,
        38 => s.memories,
        _ => false,
    }
}

/// Puts new rows in a list and leaves alone those that stayed as they were, so that nothing on screen starts anew.
pub fn settle<T: Clone + PartialEq + 'static>(model: &VecModel<T>, new: Vec<T>) {
    if model.row_count() != new.len() {
        return model.set_vec(new);
    }
    for (i, n) in new.into_iter().enumerate() {
        if model.row_data(i).as_ref() != Some(&n) {
            model.set_row_data(i, n);
        }
    }
}

fn kind(k: &str) -> &'static str {
    match k {
        "movie" => "أفلام",
        "series" => "مسلسلات",
        "anime" => "أنمي",
        "tv" | "channel" => "قنوات",
        _ => "منوعات",
    }
}

/// The name without its kind, which stands beside it.
fn bare<'a>(title: &'a str, k: &str) -> &'a str {
    title.strip_suffix(kind(k)).and_then(|t| t.strip_suffix(" · ")).unwrap_or(title)
}

fn rows_said(n: usize) -> String {
    count(n, "صف واحد", "صفان", "صفوف", "صفاً")
}

/// The rows of a page in the order they are shown, from add-ons that are on.
pub fn wanted(page: usize, manifests: &[Manifest], choices: &[mawj_core::account::RowChoice], own: &Own) -> Vec<RowRequest> {
    let mut out: Vec<RowRequest> = own.plan(addon::home_rows(manifests), choices).into_iter().filter(|r| r.1).map(|r| r.0).collect();
    if page != HOME {
        let kind = if page == 1 { "movie" } else { "series" };
        out.retain(|r| r.kind == kind);
        out.extend(addon::genre_rows(manifests, kind));
        for r in &mut out {
            if let Some((name, _)) = r.title.split_once(" · ") {
                r.title = name.to_string();
            }
        }
    }
    addon::tell_apart(&mut out);
    out
}

impl App {
    pub fn who(&self) -> String {
        self.me.profile.as_ref().map_or("guest".into(), |p| p.profile_index.to_string())
    }

    pub fn own(&self) -> Own {
        self.shelf.all.of(&self.who())
    }

    fn lines(&self) -> Vec<Line> {
        self.own().lines(&self.given_addons())
    }

    /// Changes what this profile chose here, and keeps it.
    fn change(&mut self, f: impl FnOnce(&mut Own, &[String])) {
        let (who, given, mut own) = (self.who(), self.given_addons(), self.own());
        f(&mut own, &given);
        self.shelf.all.put(&who, own);
        let (all, dir) = (self.shelf.all.clone(), self.dir.clone());
        self.rt.spawn_blocking(move || all.save(&dir));
    }

    // ------------------------------------------------------------ what the pages told

    pub fn shelf_told(&mut self, url: &str, said: Result<Manifest, String>) {
        // One that answered before and fails now is still known.
        if said.is_ok() || !matches!(self.shelf.known.get(url), Some(Ok(_))) {
            self.shelf.known.insert(url.into(), said);
            self.shelf_seen();
        }
    }

    pub fn shelf_row(&mut self, key: &str, came: &Result<Section, String>) {
        let news = match came {
            Ok(s) if s.items.is_empty() => News::Missing("وصل الصف فارغاً من الإضافة".into()),
            Ok(s) => News::Here(s.items.len(), s.items.iter().take(PEEKS).map(poster_urls).collect()),
            Err(e) => News::Missing(why(e)),
        };
        self.shelf.news.insert(key.into(), news);
        self.shelf.asked.remove(key);
        self.shelf_seen();
    }

    /// The page is written again only while it is looked at, and not for each of forty rows.
    fn shelf_seen(&mut self) {
        let here = self.ui.upgrade().is_some_and(|ui| ui.get_tab() == SETTINGS as i32 && ui.get_layer() == 0);
        if here && !self.shelf.typing.running() {
            self.shelf.typing.start(TimerMode::SingleShot, Duration::from_millis(250), || later(|app| app.show_settings()));
        }
    }

    // ------------------------------------------------------------ the page

    pub fn enter_settings(&mut self) {
        self.show_settings();
        let (cache, torrents) = (self.cache.clone(), crate::swarm::folder(&self.dir));
        self.rt.spawn_blocking(move || {
            let size: u64 = crate::swarm::weight(&torrents) + crate::FETCHED.iter().map(|f| mawj_core::cache::DiskCache::new(cache.join(f.0)).size()).sum::<u64>();
            on_screen(move |app| {
                app.shelf.pictures = size;
                app.show_settings();
            });
        });
        // Those that are off, or never answered, are asked who they are.
        let missing: Vec<String> = self.lines().into_iter().map(|l| l.url).filter(|u| !matches!(self.shelf.known.get(u), Some(Ok(_)))).collect();
        self.ask_who(missing);
    }

    fn ask_who(&self, urls: Vec<String>) {
        if urls.is_empty() {
            return;
        }
        let (net, disk) = (self.net.clone(), self.pages_disk.clone());
        self.rt.spawn(async move {
            let mut told = home::manifests(&net, &disk, &urls);
            while let Some(t) = told.recv().await {
                let url = urls[t.place].clone();
                on_screen(move |app| app.shelf_told(&url, t.result));
            }
        });
    }

    fn settings_pick(&mut self, i: i32) {
        self.shelf.section = i;
        self.shelf.words.clear();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_settings_text("".into());
            ui.set_shelf_note("".into());
        }
        self.show_settings();
    }

    pub fn show_settings(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let searching = self.shelf.words.chars().count() >= 2;
        let list: Vec<Setting> = ITEMS
            .iter()
            .filter(|i| if searching { i.3.contains(&self.shelf.words) || i.4.contains(&self.shelf.words) } else { i.1 == self.shelf.section })
            .map(|i| self.setting(i, searching, &ui))
            .collect();
        settle(&self.shelf.settings, list);
        ui.set_settings_section(if searching { -1 } else { self.shelf.section });
        let bad = self.show_lines();
        let lines = self.shelf.lines.row_count();
        let rows = self.shelf_plan().iter().filter(|r| r.1).count();
        let profile = self.me.profile.as_ref().map_or("دون حساب".to_string(), |p| format!("الملف: {}", p.name));
        let about: [(&str, String); 9] = [
            ("الحساب والملفات", profile),
            ("الإضافات", format!("{} · {}", count(lines, "إضافة واحدة", "إضافتان", "إضافات", "إضافة"), rows_said(rows))),
            ("الرئيسية", "ترتيب الصفوف وما يظهر فيها".into()),
            ("المظهر", format!("{} · الخطوط والحركة", crate::worlds::name(self.settings.theme as usize))),
            ("المشغّل", "الإيماءات والتخطي والحلقة التالية".into()),
            ("الترجمة والصوت", format!("حجم الترجمة {}", self.settings.subtitle_size)),
            ("التنزيلات والتخزين", if self.shelf.pictures > 0 { format!("المؤقتة: {} ميجا", self.shelf.pictures >> 20) } else { "التنزيل والملفات المؤقتة".into() }),
            ("الذكاء الاصطناعي", if ui.get_words_ready() { "مفتاح Gemini مضاف".into() } else { "يعمل بمفتاح Gemini".into() }),
            ("حول موج", format!("الإصدار {}", ui.get_version())),
        ];
        let sections: Vec<SettingSection> = about.into_iter().enumerate().map(|(i, (n, a))| SettingSection { name: n.into(), about: a.into(), warn: i as i32 == ADDONS && bad }).collect();
        ui.set_settings_sections(ModelRc::new(VecModel::from(sections)));
        ui.set_shelf_gone(self.own().has_gone(&self.given_addons()) || self.me.profile.is_some());
        if self.shelf.section == HOME_PAGE && !searching {
            self.show_home_order();
        }
        if self.shelf.open.is_some() {
            self.show_rows(false);
        }
    }

    fn setting(&self, i: &Item, searching: bool, ui: &crate::MainWindow) -> Setting {
        let s = &self.settings;
        let (mut about, mut value) = (i.4.to_string(), String::new());
        match i.0 {
            60 => (about, value) = (ui.get_account_line().into(), if ui.get_signed_in() { "تبديل الملف" } else { "تسجيل الدخول" }.into()),
            61 => (about, value) = (ui.get_faces_line().into(), "اختيار الخط".into()),
            64 => (about, value) = (crate::worlds::name(s.theme as usize).into(), "اختيار الثيم".into()),
            65 => (about, value) = (self.badges_line(), "تعديل".into()),
            62 => (about, value) = (ui.get_words_line().into(), if ui.get_words_ready() { "تغيير المفتاح" } else { "إضافة المفتاح" }.into()),
            63 => (about, value) = (format!("{} ميجا من الصور والصفحات، وتُحمَّل من جديد عند الحاجة", self.shelf.pictures >> 20), "حذف".into()),
            80..=86 => (about, value) = self.links_line_of(i.0),
            19 if !ui.get_words_ready() => about = "تعمل بعد إضافة مفتاح Gemini".into(),
            40 => value = format!("{} {}", s.skip_seconds, if s.skip_seconds <= 10 { "ثوانٍ" } else { "ثانية" }),
            41 => value = s.subtitle_size.to_string(),
            42 => value = mawj_core::settings::POSTERS[(s.posters as usize).min(3)].0.into(),
            43 => value = if s.loud == 0 { "صامت".into() } else { format!("{}%", s.loud) },
            44 => value = match s.saver { 0 => "إيقاف".into(), 1 => "دقيقة".into(), m => format!("{m} {}", if m <= 10 { "دقائق" } else { "دقيقة" }) },
            45 => value = format!("{} {}", if s.evening_hour % 12 == 0 { 12 } else { s.evening_hour % 12 }, if s.evening_hour < 12 { "ص" } else { "م" }),
            46 => value = crate::opener::said(s.opener).into(),
            74 => (about, value) = (if s.opener == 0 { "تُختار افتتاحية أولاً".to_string() } else { match self.touches.opener_rate { 0 => "تُعرض الآن فوق هذه الصفحة".to_string(), n => format!("آخر عرض: {n} إطاراً في الثانية") } }, "عرض".into()),
            66 => value = "تعديل".into(),
            67 => value = "حفظ".into(),
            68 => value = "اختيار الملف".into(),
            69 => value = "عرض".into(),
            73 => match &self.touches.newer {
                Some((tag, _)) => (about, value) = (format!("صدرت النسخة {tag}"), "تنزيل".into()),
                None => (about, value) = ("يُسأل عنها عند فتح موج".into(), "السؤال الآن".into()),
            },
            70 => about = format!("موج {}", ui.get_version()),
            72 => about = ui.get_report().into(),
            _ => {}
        }
        Setting { id: i.0, head: if searching { "" } else { i.2 }.into(), title: i.3.into(), about: about.into(), kind: i.5, on: is_on(s, i.0), value: value.into() }
    }

    fn setting_step(&mut self, id: i32, by: i32) {
        let s = &mut self.settings;
        match id {
            40 => {
                let at = SKIPS.iter().position(|x| *x == s.skip_seconds).unwrap_or(1) as i32 + by;
                s.skip_seconds = SKIPS[at.clamp(0, SKIPS.len() as i32 - 1) as usize];
            }
            42 => s.posters = (s.posters as i32 + by).clamp(0, 3) as u32,
            43 => s.loud = (s.loud as i32 + 10 * by).clamp(0, 100) as u32,
            44 => {
                const AFTER: [u32; 6] = [0, 1, 3, 5, 10, 20];
                let at = AFTER.iter().position(|x| *x == s.saver).unwrap_or(3) as i32 + by;
                s.saver = AFTER[at.clamp(0, 5) as usize];
            }
            46 => s.opener = (s.opener as i32 + by).rem_euclid(crate::opener::CHOICES as i32) as u32,
            45 => s.evening_hour = (s.evening_hour as i32 + by).clamp(8, 23) as u32,
            _ => s.subtitle_size = (s.subtitle_size + 2 * by).clamp(12, 40),
        }
        match id {
            43 => self.sound(crate::touches::GLINT),
            45 => self.evenings_plan(true),
            _ => {}
        }
        self.apply_settings();
        self.save_settings();
        self.show_settings();
    }

    /// The buttons that lead somewhere other than to a page of links.
    pub fn setting_press(&mut self, id: i32) {
        match id {
            66 => match self.me.profile.clone().filter(|_| self.account.signed_in_now()) {
                Some(p) => self.dress_ask(p),
                None => self.toast("تُعدَّل الملفات بعد تسجيل الدخول بحساب نوفيو. وملف الأطفال من «حسابي»."),
            },
            67 => self.copy_make(),
            68 => self.copy_take(),
            69 => self.fresh_show(),
            74 => self.opener_begin(true),
            _ => self.newer_get(),
        }
    }

    // ------------------------------------------------------------ the add-ons

    /// Every row of every add-on that is on, and whether it is shown.
    fn shelf_plan(&self) -> Vec<(RowRequest, bool)> {
        self.own().plan(addon::home_rows(&self.known(false)), &self.me.choices)
    }

    /// Who the add-ons are, in their order; those that are off too when `all`.
    fn known(&self, all: bool) -> Vec<Manifest> {
        self.lines().iter().filter(|l| all || l.on).filter_map(|l| self.shelf.known.get(&l.url)?.as_ref().ok().cloned()).collect()
    }

    /// Writes the list of add-ons; true when one of them needs attention.
    fn show_lines(&mut self) -> bool {
        let rows = self.own().plan(addon::home_rows(&self.known(true)), &self.me.choices);
        let mut any = false;
        let list: Vec<ShelfRow> = self
            .lines()
            .iter()
            .map(|l| {
                let (name, about, state, bad) = match self.shelf.known.get(&l.url) {
                    Some(Ok(m)) => {
                        let mine: Vec<&RowRequest> = rows.iter().filter(|r| r.1 && of(m, &r.0)).map(|r| &r.0).collect();
                        let lost = mine.iter().filter(|r| matches!(self.shelf.news.get(&r.key), Some(News::Missing(_)))).count();
                        let state = match (mine.len(), lost) {
                            _ if !l.on => "متوقفة".into(),
                            (0, _) => "تعمل".into(),
                            (n, 0) => rows_said(n),
                            (n, k) => format!("{}، لم يصل منها {k}", rows_said(n)),
                        };
                        (m.name.clone(), does(m), state, lost > 0 && l.on)
                    }
                    // Only the server's name: the rest of the address may hold a private key.
                    other => {
                        let host = l.url.split('/').nth(2).unwrap_or("").to_string();
                        match other {
                            Some(Err(e)) => (host, String::new(), if l.on { why(e) } else { "متوقفة".into() }, l.on),
                            _ => (host, String::new(), "جارٍ التحميل…".into(), false),
                        }
                    }
                };
                any |= bad;
                let letter = name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_default();
                ShelfRow { name: name.into(), about: about.into(), state: state.into(), bad, on: l.on, switches: true, letter: letter.into(), opens: true, ..Default::default() }
            })
            .collect();
        settle(&self.shelf.lines, list);
        any
    }

    fn shelf_switch(&mut self, i: usize, on: bool) {
        let Some(url) = self.lines().get(i).map(|l| l.url.clone()) else { return };
        self.change(|o, g| o.switch(g, &url, on));
        self.shelf_changed();
    }

    fn shelf_carry(&mut self, from: usize, to: usize) {
        self.change(|o, g| o.carry(g, from, to));
        self.shelf.lines.set_vec(vec![]);
        self.shelf_changed();
    }

    /// Rows that are here already only change places; only a new one is asked for.
    fn shelf_changed(&mut self) {
        self.show_settings();
        self.shelf.soon.start(TimerMode::SingleShot, Duration::from_millis(900), || {
            later(|app| {
                let manifests = app.known(false);
                let own = app.own();
                let plan = wanted(HOME, &manifests, &app.me.choices, &own);
                let all_known = app.lines().iter().filter(|l| l.on).all(|l| app.shelf.known.contains_key(&l.url));
                let here = |r: &RowRequest| app.pages[HOME].sections.iter().any(|s| s.key == r.key) || matches!(app.shelf.news.get(&r.key), Some(News::Missing(_)));
                if app.pages[HOME].loading || !all_known || !plan.iter().all(here) {
                    return app.renew_pages();
                }
                app.manifests = manifests;
                for p in &mut app.pages[HOME + 1..] {
                    p.loaded = None;
                }
                let places = plan.into_iter().map(|r| Place { key: r.key, title: r.title, waiting: false }).collect();
                app.lay_out(HOME, places, true);
                app.build_hero();
                app.keep_home();
            })
        });
    }

    fn shelf_reload(&mut self) {
        self.shelf.news.clear();
        self.shelf.asked.clear();
        self.shelf.known.retain(|_, k| k.is_ok());
        self.toast("يجري تحديث الإضافات");
        self.renew_pages();
        self.enter_settings();
        if self.shelf.open.is_some() {
            self.ask_open_rows();
        }
    }

    /// The account's add-ons again, with those that were removed here.
    fn shelf_fetch(&mut self) {
        self.change(|o, _| o.bring_back());
        if self.me.profile.is_some() {
            self.sync();
        }
        self.toast("أُعيدت الإضافات الأصلية");
        self.enter_settings();
        self.shelf_changed();
    }

    fn shelf_add(&mut self, url: &str) {
        let Some(ui) = self.ui.upgrade() else { return };
        if self.shelf.adding {
            return;
        }
        let url = url.trim();
        if !url.contains('.') || url.contains(char::is_whitespace) {
            return ui.set_shelf_note("يلزم كتابة رابط الإضافة كاملاً".into());
        }
        let url = manifest_url(&if url.contains("://") { url.to_string() } else { format!("https://{url}") });
        if self.lines().iter().any(|l| l.url == url) {
            return ui.set_shelf_note("هذه الإضافة موجودة في القائمة".into());
        }
        self.shelf.adding = true;
        ui.set_shelf_adding(true);
        ui.set_shelf_note("تجري تجربة الإضافة…".into());
        let net = self.net.clone();
        self.rt.spawn(async move {
            let got = net.text(&url).await.and_then(|b| addon::parse_manifest(&url, &b));
            on_screen(move |app| {
                let Some(ui) = app.ui.upgrade() else { return };
                app.shelf.adding = false;
                ui.set_shelf_adding(false);
                match got {
                    Ok(m) => {
                        let rows = addon::home_rows(std::slice::from_ref(&m)).len();
                        ui.set_shelf_note(if rows > 0 { format!("أُضيفت «{}»، وفيها {}", m.name, rows_said(rows)) } else { format!("أُضيفت «{}»", m.name) }.into());
                        ui.set_shelf_text("".into());
                        app.shelf.known.insert(url.clone(), Ok(m));
                        app.change(|o, g| o.add(g, &url));
                        app.shelf_changed();
                    }
                    Err(e) => ui.set_shelf_note(format!("لم تُضف الإضافة: {}", why(&e)).into()),
                }
            });
        });
    }

    // ------------------------------------------------------------ one add-on's rows

    fn shelf_open(&mut self, i: usize) {
        let (Some(url), Some(ui)) = (self.lines().get(i).map(|l| l.url.clone()), self.ui.upgrade()) else { return };
        self.shelf.open = Some(url);
        self.shelf.filter = 0;
        ui.set_shelf_visit(ui.get_shelf_visit() + 1);
        self.show_rows(true);
        self.ask_open_rows();
        ui.set_shelf_opened(true);
    }

    pub fn shelf_close(&mut self) {
        self.shelf.open = None;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_shelf_opened(false);
        }
    }

    fn open_manifest(&self) -> Option<&Manifest> {
        self.shelf.known.get(self.shelf.open.as_ref()?)?.as_ref().ok()
    }

    /// The open add-on's rows that show without a choice, in their order.
    fn open_plan(&self) -> Vec<(RowRequest, bool)> {
        let Some(m) = self.open_manifest() else { return Vec::new() };
        self.own().plan(addon::home_rows(&self.known(true)), &self.me.choices).into_iter().filter(|r| of(m, &r.0)).collect()
    }

    /// Those that no page has asked for, because they are off, are asked for now, so that they can be judged.
    fn ask_open_rows(&mut self) {
        let rows: Vec<RowRequest> = self.open_plan().into_iter().map(|r| r.0).filter(|r| !self.shelf.news.contains_key(&r.key) && !self.shelf.asked.contains(&r.key)).collect();
        self.ask_these(rows);
    }

    fn ask_these(&mut self, rows: Vec<RowRequest>) {
        if rows.is_empty() {
            return;
        }
        let keys: Vec<String> = rows.iter().map(|r| r.key.clone()).collect();
        self.shelf.asked.extend(keys.iter().cloned());
        let net = self.net.clone();
        self.rt.spawn(async move {
            let mut rx = home::stream_rows(&net, rows);
            while let Some((i, r)) = rx.recv().await {
                let key = keys[i].clone();
                on_screen(move |app| app.shelf_row(&key, &r));
            }
        });
    }

    fn show_rows(&mut self, anew: bool) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Some(m) = self.open_manifest().cloned() else {
            // It never answered: only its name and the reason are known.
            let line = self.shelf.open.as_ref().and_then(|u| self.lines().iter().position(|l| l.url == *u)).and_then(|i| self.shelf.lines.row_data(i));
            ui.set_shelf_name(line.as_ref().map(|l| l.name.clone()).unwrap_or_default());
            ui.set_shelf_letter(line.as_ref().map(|l| l.letter.clone()).unwrap_or_default());
            ui.set_shelf_about(line.map(|l| l.state).unwrap_or_default());
            ui.set_shelf_filters(ModelRc::default());
            self.shelf.keys.clear();
            return self.shelf.rows.set_vec(vec![]);
        };
        let plan = self.open_plan();
        let lost = |k: &str| matches!(self.shelf.news.get(k), Some(News::Missing(_)));
        let (shown, off, missing) = (plan.iter().filter(|r| r.1).count(), plan.iter().filter(|r| !r.1).count(), plan.iter().filter(|r| lost(&r.0.key)).count());
        let letter = m.name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_default();
        ui.set_shelf_name(m.name.as_str().into());
        ui.set_shelf_letter(letter.into());
        let mut about = if plan.is_empty() { does(&m) } else { format!("{} · يظهر منها {shown}", rows_said(plan.len())) };
        if missing > 0 {
            about += &format!(" · لم يصل {missing}");
        }
        ui.set_shelf_about(about.into());
        ui.set_shelf_any(shown > 0);
        // Laid out from left to right, so the first is given last.
        let mut chips = vec![(0, "الكل".to_string())];
        for (id, k) in [(1, "movie"), (2, "series")] {
            if plan.iter().any(|r| r.0.kind == k) && plan.iter().any(|r| r.0.kind != k) {
                chips.push((id, kind(k).into()));
            }
        }
        if missing > 0 {
            chips.push((3, format!("لم تصل · {missing}")));
        }
        if off > 0 {
            chips.push((4, format!("متوقفة · {off}")));
        }
        if !chips.iter().any(|c| c.0 == self.shelf.filter) {
            self.shelf.filter = 0;
        }
        ui.set_shelf_filter_now(self.shelf.filter);
        ui.set_shelf_filters(if plan.is_empty() { ModelRc::default() } else { ModelRc::new(VecModel::from(chips.into_iter().rev().map(|(id, label)| Chip { id, label: label.into() }).collect::<Vec<_>>())) });
        let f = self.shelf.filter;
        let mut keys = Vec::new();
        let mut list = Vec::new();
        for (r, on) in &plan {
            let fits = match f {
                1 => r.kind == "movie",
                2 => r.kind == "series",
                3 => lost(&r.key),
                4 => !on,
                _ => true,
            };
            if !fits {
                continue;
            }
            let old = self.shelf.keys.iter().position(|k| *k == r.key).and_then(|i| self.shelf.rows.row_data(i));
            let (state, bad, here) = match self.shelf.news.get(&r.key) {
                Some(News::Here(n, _)) if *n >= ROW_LIMIT => ("يعمل".to_string(), false, true),
                Some(News::Here(n, _)) => (count(*n, "عمل واحد", "عملان", "أعمال", "عملاً"), false, true),
                Some(News::Missing(w)) => (w.clone(), true, false),
                None => ("جارٍ التحميل…".into(), false, false),
            };
            keys.push(r.key.clone());
            let peeks = old.as_ref().filter(|_| here).map(|o| o.peeks.clone()).unwrap_or_default();
            list.push(ShelfRow { name: bare(&r.title, &r.kind).into(), tag: kind(&r.kind).into(), state: state.into(), bad, on: *on, switches: true, again: bad, here, peeks, ..Default::default() });
        }
        if f == 0 {
            // Those that open only with a word or a choice are told of, and have no switch.
            for c in m.catalogs.iter().filter(|c| c.needs_choice) {
                let state = if c.searches { "يعمل في صفحة البحث" } else { "يحتاج إلى اختيار، فلا يظهر صفاً في الرئيسية" };
                keys.push(String::new());
                list.push(ShelfRow { name: bare(&mawj_core::arabic::row_title(&c.name, &c.kind), &c.kind).into(), tag: kind(&c.kind).into(), state: state.into(), on: true, ..Default::default() });
            }
        }
        let same = keys == self.shelf.keys;
        self.shelf.keys = keys;
        ui.set_shelf_movable(plan.len() as i32);
        if same && !anew {
            settle(&self.shelf.rows, list);
        } else {
            self.shelf.rows.set_vec(list);
        }
    }

    fn shelf_row_need(&mut self, i: usize) {
        let Some(key) = self.shelf.keys.get(i).cloned() else { return };
        let Some(News::Here(_, posters)) = self.shelf.news.get(&key) else { return };
        if self.shelf.rows.row_data(i).is_none_or(|r| r.peeks.row_count() > 0) {
            return;
        }
        let posters = posters.clone();
        // Their places are there at once, and each fills as its picture comes.
        let model: Rc<VecModel<Image>> = Rc::new(VecModel::from(vec![Image::default(); posters.len()]));
        if let Some(mut r) = self.shelf.rows.row_data(i) {
            r.peeks = model.into();
            self.shelf.rows.set_row_data(i, r);
        }
        let (w, h) = (self.pixels(42.0), self.pixels(62.0));
        for (at, urls) in posters.into_iter().enumerate() {
            let key = key.clone();
            let done = Box::new(move |p: Option<mawj_core::picture::Pixels>| {
                on_screen(move |app| {
                    let Some(p) = p else { return };
                    if let Some(r) = app.shelf.keys.iter().position(|k| *k == key).and_then(|i| app.shelf.rows.row_data(i)) {
                        if at < r.peeks.row_count() {
                            r.peeks.set_row_data(at, crate::to_image(p));
                        }
                    }
                })
            });
            self.pictures.ask(Job { urls, width: w, height: h, radius: 7.0 * w as f32 / 42.0, whole: false, done });
        }
    }

    fn shelf_row_switch(&mut self, home: bool, i: usize, on: bool) {
        let keys = if home { &self.shelf.home_keys } else { &self.shelf.keys };
        let Some(key) = keys.get(i).filter(|k| !k.is_empty()).cloned() else { return };
        self.change(|o, _| o.switch_row(&key, on));
        self.shelf_changed();
    }

    fn shelf_row_carry(&mut self, home: bool, from: usize, to: usize) {
        let all: Vec<String> = self.own().plan(addon::home_rows(&self.known(true)), &self.me.choices).into_iter().map(|r| r.0.key).collect();
        let mut part: Vec<String> = if home { self.shelf.home_keys.clone() } else { self.shelf.keys.iter().filter(|k| !k.is_empty()).cloned().collect() };
        if from >= part.len() || to >= part.len() {
            return;
        }
        let k = part.remove(from);
        part.insert(to, k);
        self.change(|o, _| o.order_rows(&all, &part));
        if home {
            self.shelf.home_keys.clear();
        } else {
            // The pictures go with their rows.
            let mut rows: Vec<ShelfRow> = self.shelf.rows.iter().collect();
            let r = rows.remove(from);
            rows.insert(to, r);
            let k = self.shelf.keys.remove(from);
            self.shelf.keys.insert(to, k);
            self.shelf.rows.set_vec(rows);
        }
        self.shelf_changed();
    }

    fn shelf_row_again(&mut self, i: usize) {
        let Some(key) = self.shelf.keys.get(i).cloned() else { return };
        let Some((row, on)) = self.open_plan().into_iter().find(|r| r.0.key == key) else { return };
        self.shelf.news.remove(&key);
        self.ask_these(vec![row]);
        self.show_rows(false);
        if on {
            // The home page lacks it as well, and asks when it has come.
            self.pages[HOME].loaded = None;
        }
    }

    fn shelf_all(&mut self, on: bool) {
        let keys: Vec<String> = self.open_plan().into_iter().map(|r| r.0.key).collect();
        self.change(|o, _| keys.iter().for_each(|k| o.switch_row(k, on)));
        self.shelf_changed();
    }

    fn shelf_drop(&mut self) {
        let Some(url) = self.shelf.open.clone() else { return };
        self.change(|o, g| o.remove(g, &url));
        self.shelf_close();
        self.shelf_changed();
        self.toast("حُذفت الإضافة من موج");
    }

    // ------------------------------------------------------------ the order of the home page

    fn show_home_order(&mut self) {
        let mut plan = self.shelf_plan();
        let mut rows: Vec<RowRequest> = plan.iter().map(|r| r.0.clone()).collect();
        addon::tell_apart(&mut rows);
        for (p, r) in plan.iter_mut().zip(rows) {
            p.0.title = r.title;
        }
        let keys: Vec<String> = plan.iter().map(|r| r.0.key.clone()).collect();
        let list: Vec<ShelfRow> = plan
            .iter()
            .map(|(r, on)| {
                let (state, bad) = match self.shelf.news.get(&r.key) {
                    Some(News::Missing(w)) if *on => (SharedString::from(w.as_str()), true),
                    _ => (r.from.as_str().into(), false),
                };
                ShelfRow { name: r.title.split(" · ").next().unwrap_or(&r.title).into(), tag: kind(&r.kind).into(), state, bad, on: *on, switches: true, ..Default::default() }
            })
            .collect();
        if keys == self.shelf.home_keys {
            settle(&self.shelf.home, list);
        } else {
            self.shelf.home_keys = keys;
            self.shelf.home.set_vec(list);
        }
    }
}

/// Whether a row comes from this add-on.
fn of(m: &Manifest, r: &RowRequest) -> bool {
    r.url.strip_prefix(m.base.as_str()).is_some_and(|x| x.starts_with("/catalog/"))
}
