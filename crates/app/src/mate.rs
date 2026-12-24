//! «رفيق موج»: the talk about a work, about the moment of a film, or about nothing in particular.

use crate::pictures::Job;
use crate::{later, on_screen, poster_urls, tablet, App, Chip, MateTurn, MateWork};
use mawj_core::arabic;
use mawj_core::details::{self, Details};
use mawj_core::mate::{self, Answer, Named, Question, Riddle, Said};
use mawj_core::model::Title;
use mawj_core::subtitles;
use mawj_core::translate::Trouble;
use mawj_player::Command;
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

pub const MATE: usize = 7;
/// So much of the talk is sent along, for the questions that lean on what was said.
const REMEMBERED: usize = 8;
/// The parts of a subtitle that are put into Arabic side by side.
const HANDS: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode {
    #[default]
    Free,
    Describe,
    Compare,
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Next {
    #[default]
    Nothing,
    Ending,
    Tonight,
    /// The riddle that is on.
    Riddle(usize),
}

/// What a turn is besides its words.
#[derive(Clone, Debug, Default)]
struct Turn {
    mine: bool,
    text: String,
    works: Vec<Title>,
    next: Next,
    /// An answer, and not a word about what went wrong.
    aloud: bool,
}

#[derive(Default)]
struct Talk {
    turns: Vec<Turn>,
    shown: Rc<VecModel<MateTurn>>,
    riddles: Vec<Riddle>,
    score: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum About {
    #[default]
    Anything,
    Work(String),
    /// A film that is on: its work and its episode.
    Film(String),
}

#[derive(Default)]
pub struct Mate {
    talks: HashMap<String, Talk>,
    pub about: About,
    mode: Mode,
    busy: bool,
    /// Moves on when the page is left for another subject, so a late answer finds its own talk.
    number: u32,
    spoken: bool,
    speaking: Option<usize>,
    wait: Timer,
    keyboard: Timer,
    /// The film was stopped for the talk, and goes on after it.
    stopped: bool,
    putting: bool,
}

fn key(a: &About) -> String {
    match a {
        About::Anything => String::new(),
        About::Work(id) => format!("work {id}"),
        About::Film(id) => format!("film {id}"),
    }
}

pub fn wire(ui: &crate::MainWindow) {
    ui.set_mate_can_hear(tablet::can_hear());
    ui.set_mate_can_speak(tablet::can_hear());
    ui.on_mate_send(|t| later(move |app| app.mate_typed(&t, false)));
    ui.on_mate_quick(|i| later(move |app| app.mate_quick(i)));
    ui.on_mate_choose(|t, i| later(move |app| app.mate_choose(t as usize, i as usize)));
    ui.on_mate_open_work(|t, i| later(move |app| app.mate_open_work(t as usize, i as usize)));
    ui.on_mate_title(|| later(|app| app.mate_about_title()));
    ui.on_mate_back(|| later(|app| app.mate_close()));
    ui.on_mate_listen(|| later(|app| app.mate_listen()));
    ui.on_mate_look(|| later(|app| app.mate_look()));
    ui.on_mate_speak(|i| later(move |app| app.mate_speak(i as usize)));
    ui.on_mate_key(|| later(|app| app.toast("يُضاف مفتاح Gemini من الإعدادات بعد الخروج من المشغّل")));
    ui.on_mate_from_search(|picture| later(move |app| app.mate_from_search(picture)));
}

/// What went wrong, said to the owner.
fn says(t: &Trouble) -> String {
    match t {
        Trouble::Refused => "رفضت خدمة Gemini المفتاح. يُرجى تغييره من الإعدادات، ثم الذكاء الاصطناعي.".into(),
        Trouble::Place => "خدمة Gemini غير متاحة من هذا البلد.".into(),
        Trouble::DayOver => "انتهى حدّ المفتاح المجاني لهذا اليوم، ويتجدد غداً.".into(),
        Trouble::Busy => "خدمة Gemini مزدحمة الآن. تُرجى المحاولة بعد دقيقة.".into(),
        Trouble::Other(e) => format!("تعذّر الوصول إلى خدمة Gemini. يُرجى التحقق من الاتصال بالإنترنت.\n({e})"),
    }
}

/// Laid out from left to right, so the first is given last.
fn chips(all: &[(i32, &str)]) -> ModelRc<Chip> {
    ModelRc::new(VecModel::from(all.iter().rev().map(|c| Chip { id: c.0, label: c.1.into() }).collect::<Vec<_>>()))
}

fn words(list: &[String]) -> ModelRc<slint::SharedString> {
    ModelRc::new(VecModel::from(list.iter().map(|o| o.as_str().into()).collect::<Vec<_>>()))
}

const TONIGHT: &[(&str, &str)] = &[
    ("فيلم قصير، أقل من ساعتين", "فيلم مدته أقل من ساعتين"),
    ("فيلم طويل يستحق السهر", "فيلم طويل يستحق السهر"),
    ("مسلسل جديد يُبدأ به", "مسلسل لم يُشاهَد، يشدّ من حلقته الأولى"),
    ("شيء خفيف ومضحك", "عمل خفيف ومضحك"),
    ("مفاجأة", "أي نوع، على أن يكون مفاجئاً وغير متوقع"),
];

impl App {
    fn mate_model(&self) -> Option<Rc<VecModel<MateTurn>>> {
        self.mate.talks.get(&key(&self.mate.about)).map(|t| t.shown.clone())
    }

    /// The page is laid out for its subject.
    fn mate_show(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        self.mate.talks.entry(key(&self.mate.about)).or_default();
        if let Some(m) = self.mate_model() {
            ui.set_mate_turns(m.into());
        }
        ui.set_mate_busy(self.mate.busy);
        self.mate_mode(self.mate.mode);
        let (subject, list): (String, Vec<(i32, &str)>) = match &self.mate.about {
            About::Anything => (
                "عن كل ما يُشاهَد".into(),
                vec![(1, "ماذا أشاهد الليلة؟"), (2, "البحث بالوصف"), (3, "البحث بصورة"), (4, "المقارنة بين عملين"), (5, "مثل آخر ما شوهد"), (6, "اختبار سينمائي")],
            ),
            About::Work(_) => {
                let d = self.mate_work();
                let mut list = Vec::new();
                if self.mate_reached(&d).is_some() {
                    list.push((20, "ملخص ما سبق"));
                }
                list.extend([(21, "نبذة بلا كشف"), (22, "لماذا يُشاهَد؟"), (23, "أعمال تشبهه"), (24, "شرح النهاية"), (25, "الممثلون"), (26, "خلف الكواليس"), (27, "أماكن التصوير"), (28, "الموسيقى"), (29, "الكتاب والعمل"), (30, "للعائلة؟"), (31, "اختبار عنه")]);
                (self.said_name(&d.title.name), list)
            }
            About::Film(_) => (self.cinema.request.as_ref().map(|r| self.said_name(&r.title.name)).unwrap_or_default(), vec![(40, "من في المشهد؟"), (41, "ماذا يحدث الآن؟"), (42, "ملخص ما فات"), (43, "أين هذا المكان؟")]),
        };
        ui.set_mate_subject(subject.into());
        ui.set_mate_chips(chips(&list));
        ui.set_mate_picture_on(matches!(self.mate.about, About::Work(_)));
        ui.set_mate_visit(ui.get_mate_visit() + 1);
        // The system tells how much of the page its keyboard covers, and nothing else here needs it.
        self.mate.keyboard.start(TimerMode::Repeated, Duration::from_millis(120), || {
            crate::with_app(|app| {
                let Some(ui) = app.ui.upgrade() else { return };
                let covered = ui.window().virtual_keyboard(i_slint_core::InternalToken).map_or(0.0, |k| k.1.height);
                if (ui.get_mate_keyboard() - covered).abs() > 0.5 {
                    let gone = covered < 1.0;
                    ui.set_mate_keyboard(covered);
                    if gone {
                        ui.invoke_mate_written();
                    }
                }
            })
        });
    }

    fn mate_mode(&mut self, mode: Mode) {
        self.mate.mode = mode;
        let hint = match (mode, &self.mate.about) {
            (Mode::Describe, _) => "وصف العمل كما يُتذكَّر",
            (Mode::Compare, _) => "اسما العملين، مثل: Dark وStranger Things",
            (_, About::Anything) => "سؤال عن أي فيلم أو مسلسل أو ممثل",
            (_, About::Work(_)) => "سؤال عن هذا العمل",
            (_, About::Film(_)) => "سؤال عمّا يُعرض الآن",
        };
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_hint(hint.into());
        }
    }

    // ------------------------------------------------------------ ways in and out

    pub fn enter_mate(&mut self) {
        if self.mate.about != About::Anything {
            self.mate.mode = Mode::Free;
        }
        self.mate.about = About::Anything;
        self.mate_show();
        self.mate_greet("أهلاً. يمكن السؤال عن أي عمل، أو وصف فيلم نُسي اسمه، أو طلب اقتراح لهذه الليلة.");
    }

    fn mate_greet(&mut self, text: &str) {
        if self.mate.talks.get(&key(&self.mate.about)).is_none_or(|t| t.turns.is_empty()) {
            self.mate_tell(text);
        }
    }

    fn mate_about_title(&mut self) {
        let Some(id) = self.title_now().map(|t| t.id.clone()) else { return };
        self.mate.mode = Mode::Free;
        self.mate.about = About::Work(id);
        self.mate_show();
        self.mate_greet("يمكن اختيار سؤال جاهز من الأسفل، أو كتابة أي سؤال عن هذا العمل. ولا تُكشف الأحداث إلا عند طلب شرح النهاية.");
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_over(true);
        }
    }

    pub fn mate_about_film(&mut self) {
        let (Some(r), Some(ui)) = (&self.cinema.request, self.ui.upgrade()) else { return };
        self.mate.mode = Mode::Free;
        self.mate.about = About::Film(r.id.clone());
        self.mate.stopped = !self.cinema.news.paused;
        self.film_send(Command::Pause(true));
        ui.set_film_panel(0);
        self.mate_show();
        self.mate_greet("العرض متوقف، ويكمل من مكانه بعد الإغلاق. ولا يُذكر شيء مما يأتي بعد هذه اللحظة.");
        ui.set_mate_over(true);
    }

    pub fn mate_close(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        if !ui.get_mate_over() {
            return;
        }
        ui.set_mate_over(false);
        self.mate_quiet();
        self.mate.keyboard.stop();
        if matches!(self.mate.about, About::Film(_)) && std::mem::take(&mut self.mate.stopped) {
            self.film_send(Command::Pause(false));
        }
    }

    pub fn mate_is_over(&self) -> bool {
        self.ui.upgrade().is_some_and(|ui| ui.get_mate_over())
    }

    /// The page's tab was left.
    pub fn mate_left(&mut self) {
        self.mate.keyboard.stop();
        self.mate_quiet();
    }

    fn mate_from_search(&mut self, picture: bool) {
        let Some(ui) = self.ui.upgrade() else { return };
        let typed = ui.get_search_text().trim().to_string();
        ui.set_tab(MATE as i32);
        self.enter_mate();
        if picture {
            self.mate_quick(3);
        } else if typed.chars().count() > 5 {
            self.mate_mode(Mode::Describe);
            self.mate_typed(&typed, false);
        } else {
            self.mate_quick(2);
        }
    }

    // ------------------------------------------------------------ the talk

    fn mate_push(&mut self, t: Turn, options: &[String]) -> usize {
        let talk = self.mate.talks.entry(key(&self.mate.about)).or_default();
        Self::mate_put(talk, t, options);
        let at = talk.turns.len() - 1;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_visit(ui.get_mate_visit() + 1);
        }
        at
    }

    fn mate_put(talk: &mut Talk, t: Turn, options: &[String]) {
        talk.shown.push(MateTurn { mine: t.mine, text: t.text.as_str().into(), works: ModelRc::default(), options: words(options), chosen: -1, right: -1, aloud: t.aloud });
        talk.turns.push(t);
    }

    fn mate_tell(&mut self, text: &str) {
        self.mate_push(Turn { text: text.into(), ..Default::default() }, &[]);
    }

    /// The work on the title's page, with all that is known of it.
    fn mate_work(&self) -> Details {
        let id = match &self.mate.about {
            About::Work(id) => id.clone(),
            _ => self.cinema.request.as_ref().map(|r| r.title.id.clone()).unwrap_or_default(),
        };
        if let Some(d) = self.known_details(&id) {
            return self.in_words(d);
        }
        let title = match &self.mate.about {
            About::Film(_) => self.cinema.request.as_ref().map(|r| r.title.clone()),
            _ => self.title_now().cloned(),
        };
        Details { title: title.unwrap_or_default(), ..Default::default() }
    }

    /// The last episode of a series that was watched.
    fn mate_reached(&self, d: &Details) -> Option<(i32, i32)> {
        if d.title.kind != "series" {
            return None;
        }
        self.me.progress.iter().filter(|p| p.content_id == d.title.id).filter_map(|p| Some((p.season?, p.episode?))).max()
    }

    /// Names of what was kept or watched, and nothing more, for a suggestion that fits.
    fn mate_taste(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for n in self.mate_lately().into_iter().chain(self.me.library.iter().rev().filter(|k| !k.removed).map(|k| k.title.name.clone())) {
            if !n.is_empty() && !out.contains(&n) && out.len() < 25 {
                out.push(n);
            }
        }
        out
    }

    fn mate_typed(&mut self, typed: &str, spoken: bool) {
        let typed = typed.trim().to_string();
        if typed.is_empty() || self.mate.busy {
            return;
        }
        self.mate.spoken = spoken;
        let (ask, search) = match self.mate.mode {
            Mode::Describe => (mate::describe(&typed), false),
            Mode::Compare => (mate::compare(&typed), true),
            Mode::Free => match &self.mate.about {
                About::Film(_) => (format!("{}\nالسؤال: {typed}", self.mate_moment()), false),
                _ => (typed.clone(), true),
            },
        };
        self.mate_mode(Mode::Free);
        self.mate_ask(typed, ask, search, None);
    }

    fn mate_moment(&self) -> String {
        let (r, n) = (self.cinema.request.as_ref(), &self.cinema.news);
        mate::moment(r.and_then(|r| r.place), &crate::cinema::time_label(n.position), &n.line.replace('\n', " "))
    }

    fn mate_quick(&mut self, i: i32) {
        if self.mate.busy {
            return;
        }
        let Some(ui) = self.ui.upgrade() else { return };
        self.mate.spoken = false;
        self.mate_mode(Mode::Free);
        let simple = |app: &mut App, label: &str, ask: &str| app.mate_ask(label.into(), ask.into(), false, None);
        match i {
            1 => {
                let options: Vec<String> = TONIGHT.iter().map(|t| t.0.to_string()).collect();
                self.mate_push(Turn { text: "ما الأنسب لهذه الليلة؟".into(), next: Next::Tonight, ..Default::default() }, &options);
            }
            2 => {
                self.mate_tell("يُكتب الوصف كما يُتذكَّر، ولو كان ناقصاً. مثل: «فيلم عن رجل يعيش اليوم نفسه كل يوم»، أو «مسلسل كوري فيه محامية ولعبة حيتان».");
                self.mate_mode(Mode::Describe);
                ui.invoke_mate_write();
            }
            3 => self.mate_look(),
            4 => {
                self.mate_tell("يُكتب اسما العملين، ويمكن أن تكون ثلاثة.");
                self.mate_mode(Mode::Compare);
                ui.invoke_mate_write();
            }
            5 => match self.mate_lately().into_iter().next() {
                Some(n) => simple(self, &format!("أعمال تشبه «{n}»"), &format!("اقترح ستة أعمال تشبه «{n}»، مع سطر واحد يمهّد لها.")),
                None => self.mate_tell("لم يُشاهَد شيء بعد في هذا الملف."),
            },
            6 => self.mate_riddles("السينما والمسلسلات العالمية المشهورة"),
            20 => {
                if let Some((s, e)) = self.mate_reached(&self.mate_work()) {
                    simple(self, &format!("ملخص ما سبق، حتى الموسم {s} الحلقة {e}"), &mate::recap(s, e));
                }
            }
            21 => simple(self, "نبذة بلا كشف للأحداث", mate::SUMMARY),
            22 => simple(self, "لماذا يُشاهَد؟", mate::WHY),
            23 => simple(self, "أعمال تشبهه", mate::SIMILAR),
            24 => {
                self.mate_push(Turn { text: "يكشف شرح النهاية أحداث العمل كاملة. هل يُعرض الشرح؟".into(), next: Next::Ending, ..Default::default() }, &["عرض الشرح".into(), "إلغاء".into()]);
            }
            25 => simple(self, "الممثلون وصُنّاع العمل", mate::PEOPLE),
            // These lean on facts that are better looked up.
            26 => self.mate_ask("خلف الكواليس".into(), mate::MAKING.into(), true, None),
            27 => self.mate_ask("أماكن التصوير".into(), mate::PLACES.into(), true, None),
            28 => self.mate_ask("الموسيقى".into(), mate::MUSIC.into(), true, None),
            29 => self.mate_ask("الكتاب والعمل".into(), mate::BOOK.into(), true, None),
            30 => simple(self, "هل يناسب العائلة؟", mate::FAMILY),
            31 => {
                let t = self.mate_work().title;
                self.mate_riddles(&format!("«{}» ({})", t.name, t.year.unwrap_or_default()));
            }
            40 => self.mate_scene("من في المشهد؟", mate::WHO),
            41 => {
                let ask = format!("{}\n{}", self.mate_moment(), mate::HAPPENING);
                self.mate_ask("ماذا يحدث الآن؟".into(), ask, false, None);
            }
            42 => {
                let ask = format!("{}\n{}", self.mate_moment(), mate::SO_FAR);
                self.mate_ask("ملخص ما فات".into(), ask, false, None);
            }
            43 => self.mate_scene("أين هذا المكان؟", mate::WHERE),
            _ => {}
        }
    }

    fn mate_choose(&mut self, t: usize, i: usize) {
        let k = key(&self.mate.about);
        let Some(talk) = self.mate.talks.get_mut(&k) else { return };
        let (Some(turn), Some(mut shown)) = (talk.turns.get(t).cloned(), talk.shown.row_data(t)) else { return };
        if shown.chosen >= 0 || (self.mate.busy && !matches!(turn.next, Next::Riddle(_))) {
            return;
        }
        shown.chosen = i as i32;
        match turn.next {
            Next::Riddle(n) => {
                let Some(r) = talk.riddles.get(n).cloned() else { return };
                shown.right = r.right as i32;
                talk.shown.set_row_data(t, shown);
                let good = i == r.right;
                talk.score += good as usize;
                let (score, all) = (talk.score, talk.riddles.len());
                let next = talk.riddles.get(n + 1).cloned();
                let said = format!("{} {}", if good { "إجابة صحيحة." } else { "ليست هذه." }, r.why);
                match next {
                    Some(q) => {
                        self.mate_tell(said.trim());
                        self.mate_push(Turn { text: format!("{}.  {}", n + 2, q.ask), next: Next::Riddle(n + 1), ..Default::default() }, &q.options);
                    }
                    None => self.mate_tell(&format!("{}\n\nانتهى الاختبار، والنتيجة {score} من {all}.", said.trim())),
                }
            }
            Next::Ending => {
                talk.shown.set_row_data(t, shown);
                if i == 0 {
                    self.mate_ask("شرح النهاية".into(), mate::ENDING.into(), true, None);
                }
            }
            Next::Tonight => {
                talk.shown.set_row_data(t, shown);
                if let Some((label, wish)) = TONIGHT.get(i) {
                    self.mate_ask(label.to_string(), mate::tonight(wish), false, None);
                }
            }
            Next::Nothing => {}
        }
    }

    fn mate_manner(&self) -> String {
        match self.mate.about {
            About::Anything => mate::general(&self.mate_taste(), &details::today()),
            _ => mate::about(&self.mate_work(), &details::today()),
        }
    }

    fn mate_before(&self) -> Vec<Said> {
        let Some(t) = self.mate.talks.get(&key(&self.mate.about)) else { return Vec::new() };
        let from = t.turns.len().saturating_sub(REMEMBERED);
        let mut out: Vec<Said> = t.turns[from..].iter().filter(|t| t.next == Next::Nothing).map(|t| Said { mine: t.mine, text: t.text.chars().take(900).collect() }).collect();
        // A talk begins with the one who asks.
        while out.first().is_some_and(|s| !s.mine) {
            out.remove(0);
        }
        out
    }

    fn mate_ask(&mut self, label: String, ask: String, search: bool, picture: Option<String>) {
        let Some(secret) = self.said.secret() else { return };
        let (manner, before) = (self.mate_manner(), self.mate_before());
        self.mate_push(Turn { mine: true, text: label, ..Default::default() }, &[]);
        self.mate_busy(true);
        self.mate.number += 1;
        let (number, place) = (self.mate.number, key(&self.mate.about));
        let (net, addons) = (self.net.clone(), self.manifests.clone());
        self.rt.spawn(async move {
            let q = Question { manner: &manner, before: &before, ask: &ask, picture: picture.as_deref(), search, json: false };
            let got = mate::ask(&net, &crate::said::server(), &secret, &q).await.map(|t| mate::read(&t));
            let named = got.as_ref().map(|a| a.works.clone()).unwrap_or_default();
            let there = place.clone();
            on_screen(move |app| app.mate_answered(number, &there, got));
            // The works are looked for together, and take their places in the order they were named.
            let found: Vec<_> = named
                .into_iter()
                .map(|n| {
                    let (net, addons) = (net.clone(), addons.clone());
                    tokio::spawn(async move { mate::find(&net, &addons, &n).await.map(|t| (n, t)) })
                })
                .collect();
            for f in found {
                if let Ok(Some((n, t))) = f.await {
                    let place = place.clone();
                    on_screen(move |app| app.mate_found(number, &place, n, t));
                }
            }
        });
    }

    fn mate_busy(&mut self, on: bool) {
        self.mate.busy = on;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_busy(on);
        }
    }

    fn mate_answered(&mut self, number: u32, place: &str, got: Result<Answer, Trouble>) {
        if self.mate.number != number {
            return;
        }
        self.mate_busy(false);
        let aloud = got.is_ok();
        let text = match got {
            Ok(a) if a.text.is_empty() && !a.works.is_empty() => "هذه أقرب الأعمال:".to_string(),
            Ok(a) => a.text,
            Err(t) => {
                log::warn!("companion: {t:?}");
                self.mate.spoken = false;
                says(&t)
            }
        };
        let Some(talk) = self.mate.talks.get_mut(place) else { return };
        Self::mate_put(talk, Turn { text, aloud, ..Default::default() }, &[]);
        let at = talk.turns.len() - 1;
        if key(&self.mate.about) == place {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_mate_visit(ui.get_mate_visit() + 1);
            }
            // What was asked aloud is answered aloud.
            if std::mem::take(&mut self.mate.spoken) {
                self.mate_speak(at);
            }
        }
    }

    fn mate_found(&mut self, number: u32, place: &str, n: Named, t: Title) {
        if self.mate.number != number {
            return;
        }
        let Some(talk) = self.mate.talks.get_mut(place) else { return };
        let Some(at) = talk.turns.len().checked_sub(1).filter(|i| !talk.turns[*i].mine) else { return };
        if talk.turns[at].works.iter().any(|w| w.key() == t.key()) {
            return;
        }
        let year = t.year.as_deref().map(arabic::years).unwrap_or_default();
        let meta = [if t.kind == "series" { "مسلسل" } else { "فيلم" }, year.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
        let card = MateWork { name: t.name.as_str().into(), meta: meta.into(), why: n.why.as_str().into(), poster: Default::default(), state: 0 };
        let i = talk.turns[at].works.len();
        let urls = poster_urls(&t);
        talk.turns[at].works.push(t);
        let Some(mut shown) = talk.shown.row_data(at) else { return };
        if i == 0 {
            shown.works = ModelRc::new(VecModel::from(vec![card]));
            talk.shown.set_row_data(at, shown);
            // The page grew under the answer: the question goes up to make room.
            if let Some(ui) = self.ui.upgrade() {
                ui.set_mate_visit(ui.get_mate_visit() + 1);
            }
        } else if let Some(m) = shown.works.as_any().downcast_ref::<VecModel<MateWork>>() {
            m.push(card);
        }
        let place = place.to_string();
        let (w, h) = (self.pixels(128.0), self.pixels(192.0));
        let done = Box::new(move |p: Option<mawj_core::picture::Pixels>| {
            on_screen(move |app| {
                let Some(row) = app.mate.talks.get(&place).and_then(|t| t.shown.row_data(at)) else { return };
                if let (Some(p), Some(mut c)) = (p, row.works.row_data(i)) {
                    (c.poster, c.state) = (crate::to_image(p), 1);
                    row.works.set_row_data(i, c);
                }
            })
        });
        self.pictures.ask(Job { urls, width: w, height: h, radius: 0.0, whole: false, done });
    }

    fn mate_open_work(&mut self, t: usize, i: usize) {
        let Some(work) = self.mate.talks.get(&key(&self.mate.about)).and_then(|k| k.turns.get(t)?.works.get(i).cloned()) else { return };
        // From a film the page would cover the player.
        if matches!(self.mate.about, About::Film(_)) {
            return self.toast("تُفتح صفحة العمل بعد الخروج من المشغّل");
        }
        self.mate_close();
        self.open_title(work);
    }

    fn mate_riddles(&mut self, of: &str) {
        let Some(secret) = self.said.secret() else { return };
        self.mate_push(Turn { mine: true, text: "اختبار من خمسة أسئلة".into(), ..Default::default() }, &[]);
        self.mate_busy(true);
        self.mate.number += 1;
        let (number, place, net, ask) = (self.mate.number, key(&self.mate.about), self.net.clone(), mate::riddles(of));
        self.rt.spawn(async move {
            let q = Question { manner: "أنت خبير في السينما والمسلسلات، وتكتب بالعربية الفصحى.", before: &[], ask: &ask, picture: None, search: false, json: true };
            let got = mate::ask(&net, &crate::said::server(), &secret, &q).await.map(|t| mate::read_riddles(&t));
            on_screen(move |app| {
                if app.mate.number != number {
                    return;
                }
                app.mate_busy(false);
                if key(&app.mate.about) != place {
                    return;
                }
                match got {
                    Ok(r) if !r.is_empty() => {
                        let first = r[0].clone();
                        if let Some(t) = app.mate.talks.get_mut(&place) {
                            (t.riddles, t.score) = (r, 0);
                        }
                        app.mate_push(Turn { text: format!("1.  {}", first.ask), next: Next::Riddle(0), ..Default::default() }, &first.options);
                    }
                    Ok(_) => app.mate_tell("تعذّر إعداد الاختبار هذه المرة. تُرجى المحاولة من جديد."),
                    Err(t) => app.mate_tell(&says(&t)),
                }
            });
        });
    }

    // ------------------------------------------------------------ pictures and voice

    fn mate_scene(&mut self, label: &str, ask: &str) {
        let path = self.cache.join("scene.jpg");
        let _ = std::fs::remove_file(&path);
        self.film_send(Command::Shot(path.clone()));
        let (label, ask) = (label.to_string(), format!("{}\n{ask}", self.mate_moment()));
        self.mate_busy(true);
        self.mate_picture(path, 24, move |app, picture| {
            app.mate_busy(false);
            match picture {
                Some(p) => app.mate_ask(label, ask, false, Some(p)),
                None => app.mate_tell("تعذّر التقاط المشهد"),
            }
        });
    }

    /// Waits until a file is whole, makes it small, and hands it over ready to be sent.
    fn mate_picture(&mut self, path: PathBuf, tries: u32, done: impl FnOnce(&mut App, Option<String>) + Send + 'static) {
        self.rt.spawn_blocking(move || {
            let mut size = 0;
            for _ in 0..tries {
                let now = std::fs::metadata(&path).map_or(0, |m| m.len());
                if now > 0 && now == size {
                    break;
                }
                size = now;
                std::thread::sleep(Duration::from_millis(200));
            }
            use base64::Engine;
            let small = std::fs::read(&path).ok().and_then(|b| mawj_core::picture::small(&b, 1024).ok()).map(|b| base64::engine::general_purpose::STANDARD.encode(b));
            on_screen(move |app| done(app, small));
        });
    }

    fn mate_look(&mut self) {
        self.mate_pick("image", |app, file| {
            app.mate_busy(true);
            app.mate_picture(file, 2, |app, picture| {
                app.mate_busy(false);
                match picture {
                    Some(p) => app.mate_ask("ما هذا العمل؟ (صورة)".into(), mate::PICTURE.into(), false, Some(p)),
                    None => app.mate_tell("هذا الملف ليس صورة يمكن قراءتها."),
                }
            });
        });
    }

    fn mate_listen(&mut self) {
        self.mate_quiet();
        self.mate_pick("speech", |app, file| {
            let said = std::fs::read_to_string(&file).unwrap_or_default();
            app.mate_typed(&said, true);
        });
    }

    /// The system's own window, for a picture or for speech; what comes of it is a file.
    fn mate_pick(&mut self, what: &str, then: impl FnOnce(&mut App, PathBuf) + 'static) {
        if self.said.secret().is_some() {
            self.pick_then(what, move |app, file| {
                if let Some(f) = file {
                    then(app, f);
                }
            });
        }
    }

    /// `then` is told also when nothing was picked.
    pub fn pick_then(&mut self, what: &str, then: impl FnOnce(&mut App, Option<PathBuf>) + 'static) {
        let place = self.dir.join("picked");
        let _ = std::fs::remove_dir_all(&place);
        let failed = match what {
            "speech" => "لا يتوفر التعرّف على الصوت في هذا الجهاز",
            "image" => "تعذّر فتح الصور على هذا الجهاز",
            _ => "تعذّر فتح الملفات على هذا الجهاز",
        };
        if !tablet::pick(&place, what) {
            self.toast(failed);
            return then(self, None);
        }
        let mut then = Some(then);
        self.mate.wait.start(TimerMode::Repeated, Duration::from_millis(300), move || {
            let mut done = None;
            crate::with_app(|app| {
                let place = app.dir.join("picked");
                if place.join("done").exists() {
                    app.mate.wait.stop();
                    let file = place.join("file");
                    if place.join("none").exists() {
                        app.toast(failed);
                    }
                    done = Some(file.exists().then_some(file));
                }
            });
            let Some(file) = done else { return };
            if let Some(then) = then.take() {
                crate::with_app(|app| then(app, file));
            }
        });
    }

    fn mate_speak(&mut self, i: usize) {
        let same = self.mate.speaking == Some(i);
        self.mate_quiet();
        if same {
            return;
        }
        let Some(text) = self.mate.talks.get(&key(&self.mate.about)).and_then(|t| Some(t.turns.get(i)?.text.clone())) else { return };
        if tablet::speak(&text.replace('•', "")) {
            self.mate.speaking = Some(i);
            if let Some(ui) = self.ui.upgrade() {
                ui.set_mate_speaking(i as i32);
            }
        } else {
            self.toast("لا يتوفر صوت للقراءة في هذا الجهاز");
        }
    }

    fn mate_quiet(&mut self) {
        if self.mate.speaking.take().is_some() {
            tablet::speak("");
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mate_speaking(-1);
        }
    }

    // ------------------------------------------------------------ the subtitle in Arabic

    /// Takes a subtitle in another language and puts it into Arabic, from where the film is now to its end first.
    pub fn mate_subtitle(&mut self) {
        let Some(secret) = self.said.secret() else { return self.toast("يلزم مفتاح Gemini، ويُضاف من الإعدادات") };
        if self.mate.putting {
            return self.toast("الترجمة قيد الإعداد");
        }
        let Some(r) = self.cinema.request.clone() else { return };
        // The one that is on, when it is not Arabic; else an English one, else any.
        let on = match self.cinema.shown {
            crate::cinema::Shown::Added(i) => self.cinema.found.get(i).filter(|f| f.language != "ar"),
            _ => None,
        };
        let from = on.or_else(|| self.cinema.found.iter().find(|f| f.language == "en")).or_else(|| self.cinema.found.iter().find(|f| f.language != "ar" && f.language != "und")).cloned();
        let Some(from) = from else {
            self.find_subtitles();
            return self.toast("لا توجد ترجمة بلغة أخرى لتُنقل إلى العربية. تُجلب الترجمات الآن، وتُعاد المحاولة بعدها");
        };
        self.mate.putting = true;
        self.toast("يجري نقل الترجمة إلى العربية…");
        let (net, dir, number) = (self.net.clone(), self.cache.join("subtitles"), self.cinema.number);
        let work = r.place.map_or(r.title.name.clone(), |(s, e)| format!("{}، الموسم {s} الحلقة {e}", r.title.name));
        self.rt.spawn(async move {
            let got = put(&net, &secret, &dir, &from, &work).await;
            on_screen(move |app| {
                app.mate.putting = false;
                match got {
                    Ok((path, whole)) => {
                        if app.cinema.number != number {
                            return app.toast("اكتملت الترجمة، ويمكن طلبها من جديد لهذا المصدر");
                        }
                        let f = subtitles::Found { url: format!("file://{}", path.display()), language: "ar".into(), from: "رفيق موج".into() };
                        app.cinema.found.retain(|o| o.url != f.url);
                        app.cinema.found.push(f);
                        let last = app.cinema.found.len() - 1;
                        app.pick_subtitle(crate::cinema::ADDED + last as i32, true);
                        app.toast(if whole { "الترجمة العربية جاهزة" } else { "الترجمة جاهزة، وبقيت أسطر منها بلغتها" });
                    }
                    Err(e) => app.toast(&e),
                }
            });
        });
    }
}

async fn put(net: &mawj_core::net::Net, secret: &str, dir: &std::path::Path, from: &subtitles::Found, work: &str) -> Result<(PathBuf, bool), String> {
    let file = subtitles::fetch(net, dir, from, "").await.map_err(|_| "تعذّر جلب الترجمة الأصلية".to_string())?;
    let out = file.with_extension("ar.srt");
    // Put into Arabic before, and still here.
    if out.exists() {
        return Ok((out, true));
    }
    let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
    let cues = mate::cues(&text);
    if cues.is_empty() {
        return Err("صيغة هذه الترجمة لا يمكن نقلها. تُجرَّب ترجمة أخرى".into());
    }
    let parts: Vec<Vec<mate::Cue>> = cues.chunks(mate::LINES).map(<[mate::Cue]>::to_vec).collect();
    let hands = std::sync::Arc::new(tokio::sync::Semaphore::new(HANDS));
    let tasks: Vec<_> = parts
        .iter()
        .cloned()
        .map(|p| {
            let (net, secret, work, hands) = (net.clone(), secret.to_string(), work.to_string(), hands.clone());
            tokio::spawn(async move {
                let _turn = hands.acquire().await;
                let mut last = Trouble::Busy;
                for wait in [0, 8, 25] {
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                    match mate::arabic(&net, &crate::said::server(), &secret, &p, &work).await {
                        Ok(c) => return Ok(c),
                        Err(t @ (Trouble::Refused | Trouble::Place | Trouble::DayOver)) => return Err(t),
                        Err(t) => last = t,
                    }
                }
                Err(last)
            })
        })
        .collect();
    let (mut all, mut lost, mut trouble) = (Vec::new(), 0, None);
    for (t, p) in tasks.into_iter().zip(&parts) {
        match t.await {
            Ok(Ok(c)) => all.extend(c),
            Ok(Err(e)) => {
                (lost, trouble) = (lost + 1, Some(e));
                all.extend(p.iter().cloned());
            }
            Err(_) => {
                lost += 1;
                all.extend(p.iter().cloned());
            }
        }
    }
    if lost * 3 > parts.len() {
        return Err(trouble.map_or("تعذّر نقل الترجمة".into(), |t| says(&t).lines().next().unwrap_or("").to_string()));
    }
    // A file with holes is good for now, and not to be taken for the whole one next time.
    let to = if lost == 0 { out } else { file.with_extension("part.srt") };
    mawj_core::cache::write_whole(&to, mate::srt(&all).as_bytes()).map_err(|e| e.to_string())?;
    Ok((to, lost == 0))
}
