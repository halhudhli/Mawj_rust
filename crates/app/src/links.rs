//! What the owner joins to the app: Trakt, Simkl and AniList, the paid services by their keys, a server
//! at home, scrapers, and the rules of «المصدر الذكي». One page shows them all, one at a time.

use crate::cinema::Request;
use crate::{later, on_screen, tablet, App, Chip, LinkField, LinkLine};
use mawj_core::debrid::{self, House, HOUSES};
use mawj_core::net::Net;
use mawj_core::plugins::{self, Shop};
use mawj_core::servers::{self, Server};
use mawj_core::streams::Rules;
use mawj_core::trakt::{Apps, Heard, Item, Pass, Service, Trouble, SERVICES};
use mawj_core::{model::Title, when, watching};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Buttons of the settings page, from this number on.
pub const FIRST: i32 = 80;
/// Lists are asked for again after this long, in seconds.
const FRESH: i64 = 20 * 60;

/// What one profile joined.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ties {
    pub passes: BTreeMap<String, Pass>,
    /// Keys of the paid services, by their names.
    pub houses: BTreeMap<String, String>,
    pub first: String,
    pub servers: Vec<Server>,
    pub shops: Vec<Shop>,
    pub rules: Rules,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Page {
    #[default]
    None,
    Tracker(Service),
    Houses,
    House(House),
    Servers,
    Shops,
    Rules,
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Nothing,
    Cut(Service),
    House(House),
    First(House),
    Server(usize),
    Shop(usize),
    Scraper(usize, usize),
    Rules,
    Quality(u32),
    Size(u32),
    Arabic,
}

/// The passes in use. Two askers must never renew one at the same time: the second would be refused.
#[derive(Clone, Default)]
struct Door {
    turn: Arc<tokio::sync::Mutex<()>>,
    held: Arc<Mutex<HashMap<(String, Service2), Pass>>>,
}

/// The place of a service in `SERVICES`.
type Service2 = usize;

#[derive(Default)]
pub struct Links {
    all: BTreeMap<String, Ties>,
    page: Page,
    acts: Vec<Act>,
    door: Door,
    /// Moves on when a page is left, so that no one waits for a code that is not shown.
    turn: u64,
    note: (String, bool),
    busy: bool,
    code: Option<(String, String, String)>,
    /// The owner's lists there, each with its name.
    pub lists: Vec<(String, String, Vec<Title>)>,
    asked: HashMap<(String, Service2), i64>,
    /// What was last said of the film on screen: the film, how far, and «start» or «pause».
    said: Option<(Item, String, f64, &'static str)>,
    waits: bool,
}

pub fn load(dir: &Path) -> BTreeMap<String, Ties> {
    std::fs::read(dir.join("links.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn apps() -> Apps {
    if let Ok(base) = std::env::var("MAWJ_TRAKT") {
        let one = || Some("trial".to_string());
        return Apps { trakt: one(), simkl: one(), anilist: one(), trakt_secret: None, base: Some(base) };
    }
    let word = |w: Option<&str>| w.map(str::trim).filter(|w| !w.is_empty()).map(String::from);
    Apps { trakt: word(option_env!("MAWJ_TRAKT_ID")), trakt_secret: word(option_env!("MAWJ_TRAKT_SECRET")), simkl: word(option_env!("MAWJ_SIMKL_ID")), anilist: word(option_env!("MAWJ_ANILIST_ID")), base: None }
}

pub fn trakt_key() -> Option<String> {
    apps().trakt
}

fn place(s: Service) -> Service2 {
    s as usize
}

/// What the owner is asked to do when a pass no longer holds.
fn out(s: Service) -> String {
    format!("انتهى الربط مع {}، ويُعاد من الإعدادات", s.name())
}

pub fn wire(ui: &crate::MainWindow, app: &mut App) {
    app.links.all = load(&app.dir);
    let l = ui.global::<crate::Links>();
    ui.on_setting_act(|i| {
        later(move |app| match i {
            66..=79 => app.setting_press(i),
            _ => app.links_open_from(i),
        })
    });
    l.on_back(|| later(|app| app.links_back()));
    l.on_act(|i| later(move |app| app.links_act(i)));
    l.on_line(|i, on| later(move |app| app.links_line(i as usize, on)));
}

impl Door {
    /// A pass that holds, renewed when it was about to end.
    async fn pass(&self, net: &Net, who: &str, s: Service) -> Result<Pass, Trouble> {
        let _turn = self.turn.lock().await;
        let key = (who.to_string(), place(s));
        let old = self.held.lock().unwrap_or_else(|e| e.into_inner()).get(&key).cloned().ok_or(Trouble::Out)?;
        let new = apps().fresh(net, s, &old).await?;
        if new != old {
            self.held.lock().unwrap_or_else(|e| e.into_inner()).insert(key, new.clone());
            let (who, kept) = (who.to_string(), new.clone());
            on_screen(move |app| {
                if let Some(p) = app.links.all.get_mut(&who).and_then(|t| t.passes.get_mut(s.name())) {
                    *p = kept;
                    app.links_save();
                }
            });
        }
        Ok(new)
    }
}

impl App {
    pub fn ties(&self) -> Ties {
        self.links.all.get(&self.who()).cloned().unwrap_or_default()
    }

    fn ties_change(&mut self, f: impl FnOnce(&mut Ties)) {
        let who = self.who();
        f(self.links.all.entry(who).or_default());
        self.links_save();
    }

    fn links_save(&self) {
        let (dir, all) = (self.dir.clone(), self.links.all.clone());
        self.rt.spawn_blocking(move || {
            if let Ok(b) = serde_json::to_vec(&all) {
                let _ = mawj_core::cache::write_whole(&dir.join("links.json"), &b);
            }
        });
    }

    /// The service that opens torrents for the owner, and its key.
    pub fn debrid(&self) -> Option<(House, String)> {
        let t = self.links.all.get(&self.who())?;
        let of = |h: &House| t.houses.get(h.name()).filter(|k| !k.is_empty()).map(|k| (*h, k.clone()));
        HOUSES.iter().filter(|h| h.name() == t.first).chain(HOUSES.iter()).find_map(of)
    }

    pub fn rules(&self) -> Rules {
        self.links.all.get(&self.who()).map(|t| t.rules.clone()).unwrap_or_default()
    }

    pub fn device(&self) -> String {
        let path = self.dir.join("device");
        std::fs::read_to_string(&path).ok().filter(|d| d.len() == 16).unwrap_or_else(|| {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
            let id = format!("{:016x}", now.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let _ = mawj_core::cache::write_whole(&path, id.as_bytes());
            id
        })
    }

    // ------------------------------------------------------------ the page

    /// What stands beside each button in the settings.
    pub fn links_line_of(&self, id: i32) -> (String, String) {
        let t = self.ties();
        let or = |v: String, e: &str| if v.is_empty() { e.to_string() } else { v };
        match id - FIRST {
            n @ 0..=2 => {
                let s = SERVICES[n as usize];
                let what = ["تسجيل ما يُشاهد، وجلب ما شوهد وقائمة المشاهدة", "بديل عن Trakt، بالمزايا نفسها", "تسجيل حلقات الأنمي وجلب قوائمها"][n as usize];
                match t.passes.get(s.name()) {
                    Some(p) => (or(format!("مرتبط: {}", p.who), "مرتبط"), "إدارة".into()),
                    None => (what.into(), "ربط".into()),
                }
            }
            3 => (if t.rules.on { "مفعّل: يُشغَّل الأنسب دون قائمة المصادر".into() } else { "تُكتب قواعد الاختيار، ثم يُشغَّل الأنسب مباشرة".into() }, "تعديل".into()),
            4 => {
                let have: Vec<&str> = HOUSES.iter().map(|h| h.name()).filter(|n| t.houses.contains_key(*n)).collect();
                (or(have.join("، "), "تُفتح مصادر التورنت من الخدمة المدفوعة مباشرة"), "إدارة".into())
            }
            5 => (or(t.servers.iter().map(|s| s.name.clone()).collect::<Vec<_>>().join("، "), "مكتبة Jellyfin أو Emby ضمن مصادر العمل"), "إدارة".into()),
            _ => {
                let on = t.shops.iter().flat_map(|s| &s.scrapers).filter(|s| s.on).count();
                (if on > 0 { format!("المفعّل منها: {on}") } else { "مصادر إضافية من قوائم بلوقنز نوفيو".into() }, "إدارة".into())
            }
        }
    }

    fn links_open_from(&mut self, id: i32) {
        let page = match id - FIRST {
            n @ 0..=2 => Page::Tracker(SERVICES[n as usize]),
            3 => Page::Rules,
            4 => Page::Houses,
            5 => Page::Servers,
            6 => Page::Shops,
            _ => return,
        };
        self.links_show_page(page);
    }

    fn links_show_page(&mut self, page: Page) {
        let l = &mut self.links;
        l.turn += 1;
        l.page = page;
        l.note = Default::default();
        l.busy = false;
        l.code = None;
        let rules = self.rules();
        let Some(ui) = self.ui.upgrade() else { return };
        let g = ui.global::<crate::Links>();
        let (a, b) = if page == Page::Rules { (rules.wanted, rules.unwanted) } else { Default::default() };
        g.set_first(a.into());
        g.set_second(b.into());
        g.set_third("".into());
        self.links_show();
        g.set_visit(g.get_visit() + 1);
        g.set_open(true);
        if let Page::Tracker(s) = page {
            if s != Service::AniList && !self.ties().passes.contains_key(s.name()) {
                self.links_code(s);
            }
        }
    }

    fn links_back(&mut self) {
        if matches!(self.links.page, Page::House(_)) {
            return self.links_show_page(Page::Houses);
        }
        self.links.turn += 1;
        self.links.page = Page::None;
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<crate::Links>().set_open(false);
        }
        self.show_settings();
    }

    fn links_note(&mut self, text: impl Into<String>, bad: bool) {
        self.links.note = (text.into(), bad);
        self.links.busy = false;
        self.links_show();
    }

    fn links_show(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (g, t, page) = (ui.global::<crate::Links>(), self.ties(), self.links.page);
        let (mut lines, mut acts): (Vec<LinkLine>, Vec<Act>) = Default::default();
        let mut put = |act: Act, kind: i32, name: &str, about: String, value: &str, on: bool| {
            lines.push(LinkLine { id: acts.len() as i32, kind, name: name.into(), about: about.into(), value: value.into(), on, bad: false });
            acts.push(act);
        };
        let field = |label: &str, hint: &str, secret: bool| LinkField { label: label.into(), hint: hint.into(), secret };
        let (title, about): (String, String);
        let (mut fields, mut buttons): (Vec<LinkField>, Vec<(i32, &str)>) = Default::default();
        match page {
            Page::None => return,
            Page::Tracker(s) => {
                title = s.name().into();
                let tied = t.passes.get(s.name());
                about = match s {
                    _ if apps().number(s).is_none() => format!("لا تحمل هذه النسخة مفتاح {} بعد. تعمل الصفحة في أول نسخة تُبنى بعد إضافته إلى المستودع.", s.name()),
                    Service::AniList if tied.is_none() => "تُفتح صفحة AniList ويُوافَق على الربط، ثم يُنسخ الرمز الطويل الذي يظهر فيها ويُلصق هنا.".into(),
                    _ if tied.is_none() => format!("يُصوَّر الرمز بالجوال، أو تُفتح الصفحة على هذا الجهاز، ويُوافَق على الربط بحساب {}.", s.name()),
                    Service::AniList => "تُسجَّل حلقة الأنمي عند اكتمالها، وتظهر قوائم الأنمي في المكتبة.".into(),
                    Service::Simkl => "يُسجَّل ما يُشاهد أثناء العرض، ويُجلب ما شوهد، وتظهر قائمة المشاهدة في المكتبة. ما يُزال من المكتبة هنا يبقى في Simkl.".into(),
                    Service::Trakt => "يُسجَّل ما يُشاهد أثناء العرض، ويُجلب ما شوهد وموضع التوقف، وتظهر قائمة المشاهدة في المكتبة، ويُرسل التقييم.".into(),
                };
                match tied {
                    Some(p) => {
                        put(Act::Cut(s), 2, if p.who.is_empty() { "الحساب" } else { &p.who }, "مرتبط بهذا الملف وحده".into(), "فصل", true);
                        buttons = vec![(0, "مزامنة الآن")];
                    }
                    None if apps().number(s).is_none() => {}
                    None if s == Service::AniList => {
                        fields = vec![field("الرمز", "يُلصق هنا", true)];
                        buttons = vec![(0, "ربط"), (1, "فتح صفحة AniList"), (2, "لصق")];
                    }
                    None => buttons = vec![(0, "رمز جديد"), (1, "فتح الصفحة على هذا الجهاز")],
                }
            }
            Page::Houses => {
                title = "ديبريد".into();
                about = "خدمات مدفوعة تحفظ التورنت على خوادمها، فتبدأ مصادره كأنها روابط مباشرة. يلزم اشتراك في واحدة منها ومفتاحها.".into();
                for h in HOUSES {
                    let has = t.houses.contains_key(h.name());
                    put(Act::House(h), 2, h.name(), if has { "المفتاح مضاف" } else { "" }.into(), if has { "تغيير" } else { "إضافة المفتاح" }, has);
                }
                if t.houses.len() > 1 {
                    put(Act::Nothing, 3, "الخدمة المستعملة", String::new(), "", false);
                    let now = self.debrid().map(|d| d.0);
                    for h in HOUSES.into_iter().filter(|h| t.houses.contains_key(h.name())) {
                        put(Act::First(h), 4, h.name(), String::new(), "", now == Some(h));
                    }
                }
            }
            Page::House(h) => {
                title = h.name().into();
                about = "يُنسخ المفتاح من صفحة الحساب في الموقع ويُلصق هنا. يبقى المفتاح على هذا الجهاز، ولا يُرسل إلا إلى الخدمة نفسها.".into();
                fields = vec![field("المفتاح", "API Key", true)];
                buttons = vec![(0, "حفظ"), (2, "لصق"), (1, "فتح صفحة المفتاح")];
                if t.houses.contains_key(h.name()) {
                    buttons.push((3, "إزالة المفتاح"));
                }
            }
            Page::Servers => {
                title = "خادم المنزل".into();
                about = "تُعرض ملفات Jellyfin أو Emby أول مصادر العمل، ويُحفظ موضع التوقف في الخادم.".into();
                for (i, s) in t.servers.iter().enumerate() {
                    put(Act::Server(i), 2, &s.name, format!("{}  ·  {}", s.sort, s.who), "إزالة", true);
                }
                fields = vec![field("عنوان الخادم", "192.168.1.5:8096", false), field("اسم المستخدم", "", false), field("كلمة المرور", "تُترك فارغة إن لم توجد", true)];
                buttons = vec![(0, "إضافة الخادم")];
            }
            Page::Shops => {
                title = "البلوقنز".into();
                about = "برامج صغيرة تبحث عن روابط في مواقعها، من القوائم نفسها التي يقبلها نوفيو. بعضها يتوقف عن العمل حين تتغير مواقعها، ولا يؤثر ذلك في بقية المصادر.".into();
                for (i, shop) in t.shops.iter().enumerate() {
                    put(Act::Nothing, 3, &shop.name, String::new(), "", false);
                    for (n, s) in shop.scrapers.iter().enumerate() {
                        let kinds = match (s.films, s.series) { (true, true) => "أفلام ومسلسلات", (true, _) => "أفلام", _ => "مسلسلات" };
                        put(Act::Scraper(i, n), 1, &s.name, kinds.into(), "", s.on);
                    }
                    put(Act::Shop(i), 2, "هذه القائمة", shop.url.split('/').nth(2).unwrap_or("").into(), "إزالة", true);
                }
                fields = vec![field("رابط القائمة", "https://…/manifest.json", false)];
                buttons = vec![(0, "إضافة"), (2, "لصق")];
                if !t.shops.is_empty() {
                    buttons.push((1, "تحديث القوائم"));
                }
            }
            Page::Rules => {
                let r = &t.rules;
                title = "المصدر الذكي".into();
                about = "تُرتَّب المصادر حسب هذه القواعد، ثم يبدأ العرض بأفضلها مباشرة. تبقى قائمة المصادر متاحة بالرجوع من المشغّل.".into();
                put(Act::Rules, 1, "المصدر الذكي", "يبدأ العرض دون اختيار مصدر".into(), "", r.on);
                put(Act::Arabic, 1, "تفضيل الترجمة العربية", "تتقدم المصادر التي تذكر ترجمة عربية".into(), "", r.arabic);
                put(Act::Nothing, 3, "أدنى جودة", String::new(), "", false);
                for (q, n) in [(0, "أي جودة"), (720, "720p"), (1080, "1080p"), (2160, "4K")] {
                    put(Act::Quality(q), 4, n, String::new(), "", r.quality == q);
                }
                put(Act::Nothing, 3, "أقصى حجم", String::new(), "", false);
                for (s, n) in [(0, "دون حد"), (2, "2 جيجا"), (5, "5 جيجا"), (10, "10 جيجا"), (20, "20 جيجا")] {
                    put(Act::Size(s), 4, n, String::new(), "", r.size == s);
                }
                fields = vec![field("كلمات مفضّلة", "تُفصل بفواصل", false), field("كلمات مستبعدة", "تُفصل بفواصل", false)];
                buttons = vec![(0, "حفظ الكلمات")];
            }
        }
        self.links.acts = acts;
        let l = &self.links;
        g.set_title(title.into());
        g.set_about(about.into());
        g.set_lines(ModelRc::new(VecModel::from(lines)));
        // Written anew only when they are others: a field that is being filled must not lose its place.
        if g.get_fields().iter().map(|f| f.label).collect::<Vec<_>>() != fields.iter().map(|f| f.label.clone()).collect::<Vec<_>>() {
            g.set_fields(ModelRc::new(VecModel::from(fields)));
        }
        // Laid out from left to right, so the first comes last.
        g.set_buttons(ModelRc::new(VecModel::from(buttons.into_iter().rev().map(|(id, n)| Chip { id, label: n.into() }).collect::<Vec<_>>())));
        g.set_note(l.note.0.as_str().into());
        g.set_bad(l.note.1);
        g.set_busy(l.busy);
        let code = l.code.clone().unwrap_or_default();
        g.set_code_picture(if code.1.is_empty() { Image::default() } else { crate::me::qr(&code.1).unwrap_or_default() });
        g.set_code_note(code.2.into());
        g.set_code(code.0.into());
    }

    fn links_words(&self) -> [String; 3] {
        let Some(ui) = self.ui.upgrade() else { return Default::default() };
        let g = ui.global::<crate::Links>();
        [g.get_first(), g.get_second(), g.get_third()].map(|w| w.trim().to_string())
    }

    fn links_paste(&mut self) {
        let text = tablet::clipboard();
        if text.trim().is_empty() {
            return self.links_note("لا يوجد نص في الحافظة", true);
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<crate::Links>().set_first(text.trim().into());
        }
        self.links_note("", false);
    }

    fn links_act(&mut self, i: i32) {
        if self.links.busy {
            return;
        }
        let [first, second, third] = self.links_words();
        match (self.links.page, i) {
            (Page::Tracker(s), 0) if self.ties().passes.contains_key(s.name()) => {
                self.links.busy = true;
                self.links.asked.clear();
                self.links_show();
                self.links_sync(true);
            }
            (Page::Tracker(Service::AniList), 0) => self.links_word(&first),
            (Page::Tracker(Service::AniList), 1) => {
                if !apps().anilist_page().is_some_and(|p| tablet::open_page(&p)) {
                    self.links_note("تعذّر فتح المتصفح", true);
                }
            }
            (Page::Tracker(_) | Page::House(_) | Page::Shops, 2) => self.links_paste(),
            (Page::Tracker(s), 0) => self.links_code(s),
            (Page::Tracker(_), _) => {
                if !self.links.code.as_ref().is_some_and(|c| tablet::open_page(&c.1)) {
                    self.links_note("تعذّر فتح المتصفح", true);
                }
            }
            (Page::House(h), 0) => self.links_key(h, first),
            (Page::House(h), 1) => {
                tablet::open_page(h.page());
            }
            (Page::House(h), _) => {
                self.ties_change(|t| {
                    t.houses.remove(h.name());
                });
                self.links_show_page(Page::Houses);
            }
            (Page::Servers, _) => self.links_server(first, second, third),
            (Page::Shops, 0) => self.links_shop(vec![first]),
            (Page::Shops, _) => {
                let all = self.ties().shops.iter().map(|s| s.url.clone()).collect();
                self.links_shop(all);
            }
            (Page::Rules, _) => {
                self.ties_change(|t| (t.rules.wanted, t.rules.unwanted) = (first, second));
                self.links_note("حُفظت الكلمات", false);
            }
            _ => {}
        }
    }

    fn links_line(&mut self, i: usize, on: bool) {
        let Some(act) = self.links.acts.get(i).copied() else { return };
        match act {
            Act::Nothing => return,
            Act::Cut(s) => return self.links_cut(s),
            Act::House(h) => return self.links_show_page(Page::House(h)),
            _ => {}
        }
        self.ties_change(|t| match act {
            Act::First(h) => t.first = h.name().into(),
            Act::Server(i) if i < t.servers.len() => {
                t.servers.remove(i);
            }
            Act::Shop(i) if i < t.shops.len() => {
                t.shops.remove(i);
            }
            Act::Scraper(i, n) => {
                if let Some(s) = t.shops.get_mut(i).and_then(|s| s.scrapers.get_mut(n)) {
                    s.on = on;
                }
            }
            Act::Rules => t.rules.on = on,
            Act::Arabic => t.rules.arabic = on,
            Act::Quality(q) => t.rules.quality = q,
            Act::Size(s) => t.rules.size = s,
            _ => {}
        });
        self.links_show();
    }

    // ------------------------------------------------------------ joining

    /// Shows a code and waits until it is accepted elsewhere, for as long as the page is open.
    fn links_code(&mut self, s: Service) {
        if apps().number(s).is_none() {
            return;
        }
        self.links.turn += 1;
        let (net, turn) = (self.net.clone(), self.links.turn);
        self.links.code = None;
        self.links.busy = true;
        self.links_show();
        self.rt.spawn(async move {
            let apps = apps();
            let code = match apps.code(&net, s).await {
                Ok(c) => c,
                Err(e) => return on_screen(move |app| app.links_if(turn, |app| app.links_note(e.says(), true))),
            };
            let shown = (code.shown.clone(), code.page.clone(), format!("يُكتب في {}، وتُكمل هذه الصفحة وحدها بعد الموافقة", code.page.trim_start_matches("https://").split(['?', '#']).next().unwrap_or("")));
            on_screen(move |app| {
                app.links_if(turn, |app| {
                    app.links.code = Some(shown);
                    app.links_note("", false);
                })
            });
            let mut every = code.every;
            loop {
                tokio::time::sleep(mawj_core::trakt::pause(every)).await;
                let (tell, heard) = tokio::sync::oneshot::channel();
                on_screen(move |app| {
                    let _ = tell.send(app.links.turn == turn);
                });
                if !heard.await.unwrap_or(false) {
                    return;
                }
                match apps.heard(&net, s, &code).await {
                    Ok(Heard::Waiting) => {}
                    Ok(Heard::Slower) => every += 5,
                    Ok(Heard::In(p)) => return tied(&net, s, p, turn).await,
                    Ok(Heard::Over) => {
                        return on_screen(move |app| {
                            app.links_if(turn, |app| {
                                app.links.code = None;
                                app.links_note("انتهت مدة الرمز أو لم يُوافَق عليه. يُطلب رمز جديد.", true);
                            })
                        })
                    }
                    // The network may only have blinked.
                    Err(Trouble::Other(_)) => {}
                    Err(e) => return on_screen(move |app| app.links_if(turn, |app| app.links_note(e.says(), true))),
                }
            }
        });
    }

    fn links_if(&mut self, turn: u64, f: impl FnOnce(&mut App)) {
        if self.links.turn == turn {
            f(self)
        }
    }

    /// AniList shows a long word; some copy the whole address that holds it.
    fn links_word(&mut self, said: &str) {
        let word = said.split("access_token=").last().unwrap_or("").split('&').next().unwrap_or("").trim().to_string();
        if word.len() < 20 && std::env::var("MAWJ_TRAKT").is_err() {
            return self.links_note("الرمز المكتوب غير مكتمل", true);
        }
        self.links.busy = true;
        self.links_show();
        let (net, turn) = (self.net.clone(), self.links.turn);
        self.rt.spawn(async move { tied(&net, Service::AniList, Pass { access: word, ..Default::default() }, turn).await });
    }

    fn links_tied(&mut self, s: Service, p: Pass) {
        let key = (self.who(), place(s));
        self.links.door.held.lock().unwrap_or_else(|e| e.into_inner()).insert(key.clone(), p.clone());
        self.links.asked.remove(&key);
        self.ties_change(|t| {
            t.passes.insert(s.name().into(), p);
        });
        self.links.code = None;
        self.links.turn += 1;
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<crate::Links>().set_first("".into());
        }
        if self.links.page == Page::Tracker(s) {
            self.links_note("اكتمل الربط، ويُجلب ما شوهد الآن", false);
        } else {
            self.toast(&format!("اكتمل الربط مع {}", s.name()));
        }
        self.show_settings();
        self.links_sync(true);
    }

    fn links_cut(&mut self, s: Service) {
        self.links.door.held.lock().unwrap_or_else(|e| e.into_inner()).remove(&(self.who(), place(s)));
        self.ties_change(|t| {
            t.passes.remove(s.name());
        });
        self.links.lists.retain(|l| l.0 != s.name());
        self.show_library();
        self.links_show_page(Page::Tracker(s));
    }

    fn links_key(&mut self, h: House, key: String) {
        if key.is_empty() {
            return self.links_note("يلزم كتابة المفتاح أولاً", true);
        }
        self.links.busy = true;
        self.links_show();
        let (net, turn) = (self.net.clone(), self.links.turn);
        self.rt.spawn(async move {
            let got = debrid::check(&net, h, &key).await;
            on_screen(move |app| {
                app.links_if(turn, |app| match got {
                    Ok(state) => {
                        app.ties_change(|t| {
                            t.houses.insert(h.name().into(), key);
                            if t.houses.len() == 1 {
                                t.first = h.name().into();
                            }
                        });
                        app.links_show_page(Page::Houses);
                        app.links_note(format!("حُفظ مفتاح {}  ·  {state}", h.name()), false);
                    }
                    Err(e) => app.links_note(e.says(h), true),
                })
            });
        });
    }

    fn links_server(&mut self, base: String, who: String, pass: String) {
        let Some(base) = servers::address(&base) else { return self.links_note("يلزم كتابة عنوان الخادم، مثل 192.168.1.5:8096", true) };
        if who.is_empty() {
            return self.links_note("يلزم كتابة اسم المستخدم", true);
        }
        self.links.busy = true;
        self.links_show();
        let (net, turn, device) = (self.net.clone(), self.links.turn, self.device());
        self.rt.spawn(async move {
            let got = servers::enter(&net, &base, &who, &pass, &device).await;
            on_screen(move |app| {
                app.links_if(turn, |app| match got {
                    Ok(s) => {
                        let said = format!("أُضيف الخادم «{}»", s.name);
                        app.ties_change(|t| {
                            t.servers.retain(|o| !(o.base == s.base && o.user == s.user));
                            t.servers.push(s);
                        });
                        app.links_show_page(Page::Servers);
                        app.links_note(said, false);
                        app.isles_build();
                    }
                    Err(e) => app.links_note(e, true),
                })
            });
        });
    }

    fn links_shop(&mut self, said: Vec<String>) {
        let urls: Vec<String> = said.iter().filter_map(|u| plugins::address(u)).collect();
        if urls.is_empty() {
            return self.links_note("يلزم كتابة رابط صحيح للقائمة", true);
        }
        self.links.busy = true;
        self.links_show();
        let (net, turn) = (self.net.clone(), self.links.turn);
        self.rt.spawn(async move {
            let (mut shops, mut error) = (Vec::new(), None);
            for u in urls {
                match net.text(&u).await.map_err(|_| "تعذّر الوصول إلى القائمة".to_string()).and_then(|b| plugins::read(&u, &b)) {
                    Ok(s) => shops.push(s),
                    Err(e) => error = Some(e),
                }
            }
            on_screen(move |app| {
                app.links_if(turn, |app| {
                    let many = shops.iter().map(|s| s.scrapers.len()).sum::<usize>();
                    app.ties_change(|t| {
                        for new in shops {
                            match t.shops.iter_mut().find(|s| s.url == new.url) {
                                Some(old) => *old = plugins::renewed(old, new),
                                None => t.shops.push(new),
                            }
                        }
                    });
                    if let Some(ui) = app.ui.upgrade() {
                        ui.global::<crate::Links>().set_first("".into());
                    }
                    match error {
                        Some(e) => app.links_note(e, true),
                        None => app.links_note(format!("عدد البلوقنز في القائمة: {many}"), false),
                    }
                })
            });
        });
    }

    // ------------------------------------------------------------ what was watched

    /// The passes of the profile that is open, ready to be used.
    fn links_ready(&self) -> Vec<Service> {
        let (who, t) = (self.who(), self.ties());
        let mut held = self.links.door.held.lock().unwrap_or_else(|e| e.into_inner());
        SERVICES
            .into_iter()
            .filter(|s| {
                let Some(p) = t.passes.get(s.name()).filter(|_| apps().number(*s).is_some()) else { return false };
                held.entry((who.clone(), place(*s))).or_insert_with(|| p.clone());
                true
            })
            .collect()
    }

    /// Brings what was watched elsewhere, and the owner's lists there.
    pub fn links_sync(&mut self, now: bool) {
        for s in self.links_ready() {
            let key = (self.who(), place(s));
            if !now && self.links.asked.get(&key).is_some_and(|t| when::now() - t < FRESH) {
                continue;
            }
            self.links.asked.insert(key.clone(), when::now());
            let (net, door, who) = (self.net.clone(), self.links.door.clone(), key.0);
            self.rt.spawn(async move {
                let apps = apps();
                let got = async {
                    let p = door.pass(&net, &who, s).await?;
                    if s == Service::AniList {
                        let all = apps.anime_list(&net, &p).await?;
                        let of = |state: &str| all.iter().filter(|a| a.0 == state).map(|a| a.1.clone()).collect::<Vec<_>>();
                        return Ok((Vec::new(), vec![("قيد المشاهدة · AniList", of("CURRENT")), ("للمشاهدة لاحقاً · AniList", of("PLANNING"))]));
                    }
                    let (seen, wanted) = tokio::join!(apps.history(&net, s, &p), apps.wanted(&net, s, &p));
                    Ok((seen?, vec![(if s == Service::Trakt { "قائمة المشاهدة · Trakt" } else { "قائمة المشاهدة · Simkl" }, wanted?)]))
                }
                .await;
                on_screen(move |app| {
                    if app.who() != who {
                        return;
                    }
                    app.links_came(s, got)
                });
            });
        }
    }

    #[allow(clippy::type_complexity)]
    fn links_came(&mut self, s: Service, got: Result<(Vec<watching::Progress>, Vec<(&'static str, Vec<Title>)>), Trouble>) {
        let here = self.links.page == Page::Tracker(s);
        match got {
            Ok((seen, lists)) => {
                let many = seen.len();
                if many > 0 {
                    self.me.progress = watching::joined(seen, std::mem::take(&mut self.me.progress));
                    self.save_me();
                    self.build_going();
                }
                self.links.lists.retain(|l| l.0 != s.name());
                self.links.lists.extend(lists.into_iter().filter(|l| !l.1.is_empty()).map(|(n, t)| (s.name().to_string(), n.to_string(), t)));
                self.show_library();
                if here {
                    let kept: usize = self.links.lists.iter().filter(|l| l.0 == s.name()).map(|l| l.2.len()).sum();
                    self.links_note(if s == Service::AniList { format!("وصلت القوائم، وفيها {kept} من أعمال الأنمي") } else { format!("اكتملت المزامنة. ما شوهد: {many}، وقائمة المشاهدة: {kept}") }, false);
                }
            }
            Err(e) => {
                log::info!("{}: {e:?}", s.name());
                if here {
                    self.links_note(e.says(), true);
                } else if e == Trouble::Out {
                    self.toast(&out(s));
                }
            }
        }
    }

    fn item(&self, r: &Request) -> Item {
        let mut title = r.title.clone();
        if !title.id.starts_with("tt") {
            if let Some(id) = self.known_details(&title.id).and_then(|d| d.imdb.clone()) {
                title.id = id;
            }
        }
        Item { title, place: r.place }
    }

    /// Told with every piece of news from the player: when the film starts, stops and is left.
    pub fn links_film(&mut self) {
        let n = &self.cinema.news;
        if !n.loaded || n.duration < 60.0 || self.live_on() || self.cinema.auto.is_some() || self.private_on() {
            return;
        }
        let Some(r) = self.cinema.request.clone() else { return };
        let part = (n.position / n.duration * 100.0).clamp(0.0, 100.0);
        let how = if n.ended { "stop" } else if n.paused { "pause" } else { "start" };
        // A pass over the end of one film must not be told of the next.
        if self.links.said.as_ref().is_some_and(|o| o.1 != r.id) {
            self.links_left();
        }
        let before = self.links.said.as_ref().map(|s| s.3);
        if before == Some(how) || before.is_none() && how != "start" {
            if let Some(s) = &mut self.links.said {
                s.2 = part;
            }
            return;
        }
        let item = self.item(&r);
        self.links.said = Some((item.clone(), r.id, part, how));
        self.links_tell(item, how, part);
    }

    /// The film was left: how far it was watched is told for good.
    pub fn links_left(&mut self) {
        let Some((item, _, part, how)) = self.links.said.take() else { return };
        if how != "stop" {
            self.links_tell(item, "stop", part);
        }
    }

    fn links_tell(&mut self, item: Item, how: &'static str, part: f64) {
        for s in self.links_ready() {
            // There a whole episode is marked, and nothing before that.
            if s == Service::AniList && (how != "stop" || part < 80.0) {
                continue;
            }
            let (net, door, who, item) = (self.net.clone(), self.links.door.clone(), self.who(), item.clone());
            self.rt.spawn(async move {
                let done = async {
                    let p = door.pass(&net, &who, s).await?;
                    if s == Service::AniList {
                        return match mawj_core::trakt::anime_of(&net, &item).await {
                            Some((id, n)) => apps().anime_seen(&net, &p, id, n).await,
                            None => Ok(()),
                        };
                    }
                    apps().watching(&net, s, &p, how, &item, part).await
                }
                .await;
                if let Err(e) = done {
                    log::info!("{} {how}: {e:?}", s.name());
                    if e == Trouble::Out {
                        on_screen(move |app| app.links_out(s));
                    }
                }
            });
        }
    }

    /// Said once, and not with every film.
    fn links_out(&mut self, s: Service) {
        if !self.links.waits {
            self.links.waits = true;
            self.toast(&out(s));
        }
    }

    /// Put in the library or taken out of it.
    pub fn links_want(&self, t: &Title, on: bool) {
        self.links_send(t, move |a, n, s, p, i| Box::pin(async move { a.want(&n, s, &p, &i, on).await }));
    }

    /// From 1 to 10; 0 takes it back.
    pub fn links_rate(&self, t: &Title, score: u8) {
        self.links_send(t, move |a, n, s, p, i| Box::pin(async move { a.rate(&n, s, &p, &i, score).await }));
    }

    fn links_send(&self, t: &Title, f: impl Fn(Apps, Net, Service, Pass, Item) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), Trouble>> + Send>> + Send + Copy + 'static) {
        let item = self.item(&Request { title: t.clone(), ..Default::default() });
        for s in self.links_ready().into_iter().filter(|s| *s != Service::AniList) {
            let (net, door, who, item) = (self.net.clone(), self.links.door.clone(), self.who(), item.clone());
            self.rt.spawn(async move {
                let done = match door.pass(&net, &who, s).await {
                    Ok(p) => f(apps(), net, s, p, item).await,
                    Err(e) => Err(e),
                };
                if let Err(e) = done {
                    log::info!("{}: {e:?}", s.name());
                }
            });
        }
    }
}

/// Learns whose pass it is, and keeps it.
async fn tied(net: &Net, s: Service, mut p: Pass, turn: u64) {
    let who = apps().who(net, s, &p).await;
    on_screen(move |app| {
        app.links_if(turn, |app| match who {
            Ok((name, number)) => {
                (p.who, p.number) = (name, number);
                app.links_tied(s, p);
            }
            Err(Trouble::Out) => app.links_note("لم تقبل الخدمة هذا الرمز", true),
            Err(e) => app.links_note(e.says(), true),
        })
    });
}
