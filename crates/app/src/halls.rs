//! «القاعات»: small pages that help to choose, and that keep what was liked.

use crate::person::counted;
use crate::{later, on_screen, App, HallCard, Halls as Door, Pick};
use mawj_core::account::Profile;
use mawj_core::family::{self, RANKS};
use mawj_core::harvest;
use mawj_core::library;
use mawj_core::model::Title;
use slint::{ComponentHandle, Image, Model, ModelRc, Timer, TimerMode, VecModel};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

const TIME: i32 = 0;
const TOGETHER: i32 = 1;
const COMPASS: i32 = 2;
const RANKED: i32 = 3;
const GUESS: i32 = 4;
const LINES: i32 = 5;
const TIMES: [i64; 7] = [25, 45, 60, 90, 120, 150, 180];
/// As many as the compass holds.
const AROUND: usize = 8;
const ROUNDS: usize = 8;
const TURNS: Duration = Duration::from_millis(3450);
const MINUTES: [&str; 5] = ["دقيقة واحدة", "دقيقتان", "دقائق", "دقيقة", "دقيقة"];

type Kept = (Vec<Title>, HashSet<String>);

pub struct Halls {
    mode: i32,
    works: Vec<Title>,
    cards: Rc<VecModel<HallCard>>,
    minutes: i64,
    /// The profiles, and those who are here now.
    people: Vec<Profile>,
    here: Vec<i32>,
    kept: HashMap<i32, Kept>,
    asked: HashSet<i32>,
    ring: Vec<Title>,
    ring_cards: Rc<VecModel<HallCard>>,
    turn: f32,
    winner: Option<usize>,
    needle: Timer,
    ranks: [Rc<VecModel<HallCard>>; RANKS],
    ranked: [Vec<Title>; RANKS],
    held: Option<Title>,
    // ---- the game: what it was, its picture, and the names to choose from
    round: usize,
    right: usize,
    score: usize,
    scenes: Vec<(String, String)>,
    names: Vec<String>,
    answers: Vec<String>,
    turns: u64,
    learning: u64,
}

impl Default for Halls {
    fn default() -> Self {
        Halls {
            mode: TIME, works: Vec::new(), cards: Default::default(), minutes: 90, people: Vec::new(), here: Vec::new(), kept: HashMap::new(), asked: HashSet::new(), ring: Vec::new(), ring_cards: Default::default(),
            turn: 0.0, winner: None, needle: Timer::default(), ranks: Default::default(), ranked: Default::default(), held: None, round: 0, right: 0, score: 0, scenes: Vec::new(), names: Vec::new(),
            answers: Vec::new(), turns: 0, learning: 0,
        }
    }
}

/// Puts a picture on one card, or says that there is none.
pub fn card(all: &VecModel<HallCard>, at: usize, p: Option<Image>) {
    if let Some(mut c) = all.row_data(at) {
        c.state = if p.is_some() { 1 } else { 2 };
        c.picture = p.unwrap_or_default();
        all.set_row_data(at, c);
    }
}

fn plain(t: &Title) -> HallCard {
    HallCard { name: t.name.as_str().into(), ..Default::default() }
}

/// A number below `n` that nobody can foresee.
fn chance(n: usize) -> usize {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new().build_hasher().finish() as usize % n.max(1)
}

fn shuffled<T>(mut all: Vec<T>) -> Vec<T> {
    for i in (1..all.len()).rev() {
        all.swap(i, chance(i + 1));
    }
    all
}

fn said_minutes(m: i64) -> String {
    let left = |m: i64| counted(m as usize, MINUTES);
    let hours = |h: i64| ["", "ساعة", "ساعتان", "3 ساعات", "4 ساعات", "5 ساعات"][h.clamp(1, 5) as usize].to_string();
    match (m / 60, m % 60) {
        (0, m) => left(m),
        (h, 0) => hours(h),
        (h, 30) => format!("{} ونصف", hours(h)),
        (h, m) => format!("{} و{m} د", hours(h)),
    }
}

pub fn wire(ui: &crate::MainWindow, app: &App) {
    let g = ui.global::<Door>();
    g.set_cards(app.halls.cards.clone().into());
    g.set_ring(app.halls.ring_cards.clone().into());
    let ranks: Vec<ModelRc<HallCard>> = app.halls.ranks.iter().map(|r| r.clone().into()).collect();
    g.set_ranks(ModelRc::new(VecModel::from(ranks)));
    g.on_enter(|i| later(move |app| app.hall_enter(i)));
    g.on_back(|| later(|app| app.home_doors_shut()));
    g.on_pick(|i| later(move |app| app.hall_pick(i)));
    g.on_need(|i| later(move |app| app.hall_need(i as usize)));
    g.on_open_card(|i| later(move |app| app.hall_open(i as usize)));
    g.on_need_ring(|i| later(move |app| app.hall_need_ring(i as usize)));
    g.on_ring_tap(|i| {
        later(move |app| {
            if let Some(t) = app.halls.ring.get(i as usize).cloned() {
                app.hall_ring(t);
            }
        })
    });
    g.on_add(|w| later(move |app| app.hall_add(w.to_string())));
    g.on_spin(|| later(|app| app.hall_spin()));
    g.on_need_rank(|r, i| later(move |app| app.hall_need_rank(r as usize, i as usize)));
    g.on_hold(|r, i| later(move |app| app.hall_hold(r, i as usize)));
    g.on_give(|r| later(move |app| app.hall_give(r as usize)));
    g.on_open_held(|| {
        later(|app| {
            let t = if app.halls.mode == COMPASS { app.halls.winner.and_then(|w| app.halls.ring.get(w).cloned()) } else { app.halls.held.clone() };
            if let Some(t) = t {
                app.open_title(t);
            }
        })
    });
    g.on_answer(|i| later(move |app| app.hall_answer(i as usize)));
    g.on_next(|| later(|app| app.hall_next()));
    g.on_drop(|i| later(move |app| app.hall_drop(i as usize)));
}

impl App {
    fn hall<T>(&self, f: impl FnOnce(Door) -> T) -> Option<T> {
        self.ui.upgrade().map(|ui| f(ui.global::<Door>()))
    }

    pub fn home_doors_shut(&mut self) {
        self.halls.needle.stop();
        self.halls.turns += 1;
        self.hall(|g| {
            g.set_open(false);
            g.set_held(-1);
        });
        self.keyboard_rest();
    }

    fn hall_enter(&mut self, which: i32) {
        match which {
            6 => return self.kids_door(),
            7 => return self.private_turn(),
            8 => return self.saver_open(),
            _ => {}
        }
        self.mine_load();
        self.halls.mode = which;
        self.halls.works.clear();
        self.halls.cards.set_vec(Vec::new());
        let (title, about) = match which {
            TIME => ("كم من الوقت؟", "يُختار الوقت المتاح، فيظهر ما ينتهي خلاله: ما بدأت مشاهدته، والحلقة التالية، وأفلام المكتبة."),
            TOGETHER => ("ماذا نشاهد معاً؟", "يُختار الحاضرون، فتظهر الأعمال المشتركة في مكتباتهم التي لم يشاهدها أحد منهم."),
            COMPASS => ("بوصلة الاختيار", "حين يتعدد المقترح ولا يُتفق على شيء، تُدار الإبرة فتستقر على عمل واحد."),
            RANKED => ("ترتيبي الخاص", "يُلمس العمل ثم تُختار مرتبته. تُحفظ المراتب على هذا الجهاز لكل ملف."),
            GUESS => ("خمّن العمل", "لقطات غامضة مما شوهد، ولكل لقطة أربعة أسماء."),
            _ => ("العبارات المحفوظة", "ما حُفظ من المشغّل بزر «حفظ العبارة»."),
        };
        self.hall(|g| {
            g.set_mode(which);
            g.set_title(title.into());
            g.set_about(about.into());
            g.set_note("".into());
            g.set_words("".into());
            g.set_picks(ModelRc::default());
            g.set_held(-1);
            g.set_visit(g.get_visit() + 1);
            g.set_open(true);
        });
        self.sound(crate::touches::OPEN);
        self.mate_watch_keyboard();
        match which {
            TIME => self.hall_time(),
            TOGETHER => self.hall_people(),
            COMPASS => self.hall_compass(),
            RANKED => self.hall_ranks(),
            GUESS => self.hall_scenes(),
            LINES => self.hall_lines(),
            _ => {}
        }
    }

    fn hall_picks(&self, all: Vec<Pick>) {
        // Laid out from left to right, so the first is given last.
        self.hall(|g| g.set_picks(ModelRc::new(VecModel::from(all.into_iter().rev().collect::<Vec<_>>()))));
    }

    fn hall_put(&mut self, all: Vec<(Title, HallCard)>, none: &str) {
        self.hall(|g| {
            g.set_note(if all.is_empty() { none } else { "" }.into());
            g.set_visit(g.get_visit() + 1);
        });
        let (works, cards): (Vec<_>, Vec<_>) = all.into_iter().unzip();
        self.halls.works = works;
        self.halls.cards.set_vec(cards);
    }

    fn hall_pick(&mut self, id: i32) {
        if self.halls.mode == TIME {
            self.halls.minutes = i64::from(id);
            return self.hall_time();
        }
        if !self.halls.here.iter().any(|h| *h == id) {
            self.halls.here.push(id);
        } else if self.halls.here.len() > 1 {
            self.halls.here.retain(|h| *h != id);
        }
        self.hall_together();
    }

    fn hall_need(&mut self, at: usize) {
        let Some(t) = self.halls.works.get(at).cloned() else { return };
        let (w, h) = if self.halls.mode < COMPASS { (self.pixels(60.0), self.pixels(88.0)) } else { (self.pixels(130.0), self.pixels(195.0)) };
        self.ask_picture(t.poster.clone().into_iter().chain(t.background.clone()).collect(), w, h, 0.0, move |app, p| {
            if app.halls.works.get(at).is_some_and(|x| x.id == t.id) {
                card(&app.halls.cards, at, p);
            }
        });
    }

    fn hall_open(&mut self, at: usize) {
        let Some(t) = self.halls.works.get(at).cloned() else { return };
        if self.halls.mode == COMPASS { self.hall_ring(t) } else { self.open_title(t) }
    }

    // ------------------------------------------------------------ the time there is

    fn hall_time(&mut self) {
        let now = self.halls.minutes;
        self.hall_picks(TIMES.iter().map(|m| Pick { id: *m as i32, label: said_minutes(*m).into(), on: *m == now }).collect());
        let films: Vec<Title> = library::shown(&self.me.library, Some("movie"));
        // How long a film is comes from the films' own service, and is kept.
        let unknown: Vec<(String, bool)> = films.iter().take(60).filter(|t| !self.mine.knows(&t.id)).map(|t| (t.id.clone(), false)).collect();
        let mut out: Vec<(i32, i64, Title, HallCard)> = Vec::new();
        for (i, c) in self.going().iter().enumerate() {
            let Some(t) = self.going_title(i) else { continue };
            let place = c.place.map(|(s, e)| format!("الموسم {s}، الحلقة {e}")).unwrap_or_default();
            let last = self.me.progress.iter().filter(|p| p.content_id == c.id && p.duration > 0).max_by_key(|p| p.last_watched).map(|p| p.duration / 60_000).unwrap_or(0).max(1);
            let begun = !c.next && c.fraction > 0.0;
            let (rank, minutes, line) = if begun {
                let left = c.minutes_left.unwrap_or(((1.0 - c.fraction) * last as f32) as i64).max(1);
                (0, left, format!("يتبقى {}", said_minutes(left)))
            } else {
                let n = (now / last).clamp(1, 8);
                (1, last * n, if n > 1 { format!("{} تقريباً، كل حلقة نحو {last} د", counted(n as usize, ["حلقة", "حلقتان", "حلقات", "حلقة", "حلقة"])) } else { format!("حلقة من نحو {}", said_minutes(last)) })
            };
            if minutes <= now {
                let tag = match (rank, place.is_empty()) {
                    (0, true) => "إكمال الفيلم".to_string(),
                    (0, false) => format!("إكمال {place}"),
                    _ => format!("التالية: {place}"),
                };
                out.push((rank, minutes, t.clone(), HallCard { name: t.name.as_str().into(), line: line.into(), tag: tag.into(), ..Default::default() }));
            }
        }
        for t in films {
            let Some(m) = self.mine.minutes(&t.id).filter(|m| *m <= now) else { continue };
            if out.iter().all(|o| o.2.id != t.id) && !self.was_watched(&t.id) {
                let c = HallCard { name: t.name.as_str().into(), line: format!("ينتهي {}", crate::tablet::clock(m as f64 * 60.0)).into(), tag: format!("فيلم من المكتبة  ·  {}", said_minutes(m)).into(), ..Default::default() };
                out.push((2, m, t, c));
            }
        }
        out.sort_by_key(|o| (o.0, -o.1));
        let waits = !unknown.is_empty();
        self.hall_put(out.into_iter().map(|o| (o.2, o.3)).collect(), if waits { "تُجمع مدد أفلام المكتبة…" } else { "لا يوجد في المتابعة ولا في المكتبة ما ينتهي خلال هذا الوقت. يمكن اختيار مدة أطول، أو إضافة أفلام إلى المكتبة." });
        if waits {
            self.hall_learn(unknown);
        }
    }

    /// Asks for what is not known of some works, then draws the page once more.
    fn hall_learn(&mut self, works: Vec<(String, bool)>) {
        let Some(f) = crate::title::films(self.settings.translate) else { return };
        self.halls.learning += 1;
        let turn = self.halls.learning;
        let asked: Vec<String> = works.iter().map(|w| w.0.clone()).collect();
        let mut got = {
            let _in = self.rt.enter();
            harvest::learn(&self.net, &f, works)
        };
        self.rt.spawn(async move {
            let mut all = Vec::new();
            while let Some(one) = got.recv().await {
                all.push(one);
            }
            on_screen(move |app| {
                app.mine_told(all, asked);
                if app.halls.learning == turn && app.halls.mode == TIME && app.hall(|g| g.get_open()) == Some(true) {
                    app.hall_time();
                }
            });
        });
    }

    // ------------------------------------------------------------ together

    fn hall_people(&mut self) {
        if !self.account.signed_in_now() {
            return self.hall_put(Vec::new(), "تعمل هذه القاعة بحساب نوفيو فيه أكثر من ملف، ويُسجَّل الدخول من «حسابي».");
        }
        self.halls.kept.clear();
        self.halls.asked.clear();
        let me = self.me.profile.as_ref().map_or(1, |p| p.profile_index);
        if self.halls.here.is_empty() {
            self.halls.here = vec![me];
        }
        self.hall_put(Vec::new(), "لحظات…");
        let account = self.account.clone();
        self.rt.spawn(async move {
            let got = account.profiles().await;
            on_screen(move |app| match got {
                Ok(all) => {
                    let locked = all.iter().any(|p| p.pin_enabled && p.profile_index != me);
                    // What a locked profile keeps is its own.
                    app.halls.people = all.into_iter().filter(|p| !p.pin_enabled || p.profile_index == me).collect();
                    let ids: Vec<i32> = app.halls.people.iter().map(|p| p.profile_index).collect();
                    app.halls.here.retain(|h| ids.contains(h));
                    if app.halls.here.len() < 2 {
                        // At first everyone is thought to be here.
                        app.halls.here = ids;
                    }
                    if locked {
                        app.hall(|g| g.set_about("يُختار الحاضرون، فتظهر الأعمال المشتركة في مكتباتهم التي لم يشاهدها أحد منهم. الملفات المقفلة لا تظهر هنا.".into()));
                    }
                    app.hall_together();
                }
                Err(_) => app.hall_put(Vec::new(), "تعذّر الوصول إلى الحساب. يُرجى التحقق من الاتصال."),
            });
        });
    }

    fn hall_together(&mut self) {
        let h = &self.halls;
        self.hall_picks(h.people.iter().map(|p| Pick { id: p.profile_index, label: p.name.as_str().into(), on: h.here.contains(&p.profile_index) }).collect());
        let missing: Vec<i32> = h.here.iter().filter(|i| !h.kept.contains_key(i)).copied().collect();
        if !missing.is_empty() {
            for n in missing.into_iter().filter(|n| self.halls.asked.insert(*n)).collect::<Vec<_>>() {
                let account = self.account.clone();
                self.rt.spawn(async move {
                    let (kept, seen, going) = tokio::join!(account.library(n), account.watched(n), account.progress(n));
                    let mut watched: HashSet<String> = seen.unwrap_or_default().into_iter().map(|w| w.content_id).collect();
                    watched.extend(going.unwrap_or_default().into_iter().filter(|p| p.done()).map(|p| p.content_id));
                    let works = library::shown(&kept.unwrap_or_default(), None);
                    on_screen(move |app| {
                        app.halls.kept.insert(n, (works, watched));
                        if app.halls.mode == TOGETHER {
                            app.hall_together();
                        }
                    });
                });
            }
            return self.hall_put(Vec::new(), "تُقرأ المكتبات…");
        }
        let me = self.me.profile.as_ref().map_or(1, |p| p.profile_index);
        let here = self.halls.here.clone();
        let mut present: Vec<Kept> = here.iter().map(|i| self.halls.kept[i].clone()).collect();
        if let Some(i) = here.iter().position(|i| *i == me) {
            // Of one's own, this tablet knows more than the account.
            present[i].0 = library::shown(&self.me.library, None);
            present[i].1.extend(self.me.progress.iter().filter(|p| p.done()).map(|p| p.content_id.clone()));
        }
        let name = |n: usize| self.halls.people.iter().find(|p| p.profile_index == here[n]).map(|p| p.name.clone()).unwrap_or_default();
        let all: Vec<(Title, HallCard)> = family::together(&present)
            .into_iter()
            .map(|(t, who)| {
                let of: Vec<String> = who.iter().map(|w| name(*w)).collect();
                let line = if who.len() == here.len() && here.len() > 1 { "في مكتبات الجميع".to_string() } else { format!("عند {}", of.join("، ")) };
                let tag = [t.year.as_deref().map(mawj_core::arabic::years), t.rating.as_ref().map(|r| format!("★ {r}"))].into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
                (t.clone(), HallCard { name: t.name.as_str().into(), line: line.into(), tag: tag.into(), ..Default::default() })
            })
            .collect();
        self.hall_put(all, if here.len() > 1 { "لا يوجد عمل مشترك بعد. حين يضيف أكثر من ملف العمل نفسه إلى مكتبته، يظهر هنا." } else { "المكتبة خالية مما لم يُشاهَد." });
    }

    // ------------------------------------------------------------ the compass

    fn hall_compass(&mut self) {
        self.halls.winner = None;
        self.hall(|g| {
            g.set_winner(-1);
            g.set_turning(false);
        });
        let mut all: Vec<Title> = (0..self.going().len()).filter_map(|i| self.going_title(i)).collect();
        for t in library::shown(&self.me.library, None) {
            if all.iter().all(|a| a.id != t.id) {
                all.push(t);
            }
        }
        all.truncate(80);
        let cards = all.iter().map(|t| HallCard { on: self.halls.ring.iter().any(|r| r.id == t.id), ..plain(t) }).collect::<Vec<_>>();
        self.hall_put(all.into_iter().zip(cards).collect(), "المكتبة فارغة، ويُضاف العمل باسمه.");
    }

    /// A work comes to the ring, or leaves it.
    fn hall_ring(&mut self, t: Title) {
        if self.hall(|g| g.get_turning()) == Some(true) {
            return;
        }
        let had = self.halls.ring.iter().position(|r| r.id == t.id);
        match had {
            Some(i) => {
                self.halls.ring.remove(i);
                self.halls.ring_cards.remove(i);
            }
            None if self.halls.ring.len() == AROUND => return self.toast("تتسع البوصلة لثمانية أعمال"),
            None => {
                self.halls.ring_cards.push(plain(&t));
                self.halls.ring.push(t.clone());
            }
        }
        if let Some(i) = self.halls.works.iter().position(|w| w.id == t.id) {
            if let Some(mut c) = self.halls.cards.row_data(i) {
                c.on = had.is_none();
                self.halls.cards.set_row_data(i, c);
            }
        }
        self.halls.winner = None;
        self.hall(|g| {
            g.set_winner(-1);
            g.set_note("".into());
        });
        // Those that moved up one place have their pictures already.
        for i in 0..self.halls.ring.len() {
            if self.halls.ring_cards.row_data(i).is_some_and(|c| c.state == 0) {
                self.hall_need_ring(i);
            }
        }
    }

    fn hall_need_ring(&mut self, at: usize) {
        let Some(t) = self.halls.ring.get(at).cloned() else { return };
        let size = self.pixels(96.0);
        self.ask_picture(t.poster.clone().into_iter().chain(t.background.clone()).collect(), size, size, size as f32 / 2.0, move |app, p| {
            if let Some(i) = app.halls.ring.iter().position(|r| r.id == t.id) {
                card(&app.halls.ring_cards, i, p);
            }
        });
    }

    fn hall_add(&mut self, words: String) {
        let words = words.trim().to_string();
        self.keyboard_rest();
        let Some(f) = crate::title::films(self.settings.translate).filter(|_| !words.is_empty()) else { return };
        self.hall(|g| g.set_note("يُبحث عنه…".into()));
        let (net, disk) = (self.net.clone(), self.pages_disk.clone());
        self.rt.spawn(async move {
            let (film, show) = tokio::join!(f.find(&net, &words, None, false, false), f.find(&net, &words, None, true, false));
            let mut found: Vec<Title> = Vec::new();
            for (n, series) in [(film, false), (show, true)] {
                let Some(n) = n else { continue };
                if let Ok(w) = f.work(&net, &disk, &format!("tmdb:{n}"), series).await {
                    let id = w.imdb.clone().unwrap_or(format!("tmdb:{n}"));
                    found.push(mawj_core::films::page(&w, &id).title);
                }
            }
            on_screen(move |app| {
                // A name that is exactly the one written goes before one that is only like it.
                let same = |t: &Title| t.name.to_lowercase() == words.to_lowercase();
                let at = found.iter().position(same).unwrap_or(0);
                if found.is_empty() {
                    app.hall(|g| g.set_note(format!("لم يُعثر على «{words}».").into()));
                    return;
                }
                let t = found.swap_remove(at);
                app.hall(|g| g.set_words("".into()));
                if app.halls.ring.iter().all(|r| r.id != t.id) {
                    app.hall_ring(t);
                }
                app.hall(|g| g.set_note("".into()));
            });
        });
    }

    fn hall_spin(&mut self) {
        let n = self.halls.ring.len();
        if n < 2 || self.hall(|g| g.get_turning()) == Some(true) {
            return;
        }
        let won = chance(n);
        self.halls.winner = Some(won);
        let to = 360.0 * won as f32 / n as f32;
        // Onward from where it stands, several times around, and to rest at the one it chose.
        self.halls.turn = (self.halls.turn / 360.0).ceil() * 360.0 + 360.0 * 4.0 + to;
        let turn = self.halls.turn;
        self.hall(|g| {
            g.set_turning(true);
            g.set_winner(won as i32);
            g.set_turn(turn);
        });
        self.halls.needle.start(TimerMode::SingleShot, TURNS, || {
            later(|app| {
                app.hall(|g| g.set_turning(false));
                app.sound(crate::touches::GLINT);
            })
        });
    }

    // ------------------------------------------------------------ ranks

    fn hall_ranks(&mut self) {
        let who = self.who();
        let ranks = self.home.all.rooms.get(&who).map(|r| r.ranks.clone()).unwrap_or_default();
        for r in 0..RANKS {
            let works: Vec<Title> = ranks.iter().filter(|x| x.0 == r).map(|x| x.1.clone()).collect();
            if works.iter().map(|t| &t.id).ne(self.halls.ranked[r].iter().map(|t| &t.id)) {
                // The pictures that are here already go with their works.
                let old: Vec<(String, HallCard)> = (0..RANKS).flat_map(|i| self.halls.ranked[i].iter().map(|t| t.id.clone()).zip(self.halls.ranks[i].iter())).chain(self.halls.works.iter().map(|t| t.id.clone()).zip(self.halls.cards.iter())).collect();
                let cards: Vec<HallCard> = works.iter().map(|t| old.iter().find(|o| o.0 == t.id && o.1.state == 1).map(|o| o.1.clone()).unwrap_or_else(|| plain(t))).collect();
                self.halls.ranked[r] = works;
                self.halls.ranks[r].set_vec(cards);
            }
        }
        let rest: Vec<Title> = self.mine.watched_works().into_iter().filter(|t| ranks.iter().all(|r| r.1.id != t.id)).take(200).collect();
        let same = rest.iter().map(|t| &t.id).eq(self.halls.works.iter().map(|t| &t.id));
        if !same {
            let gone = self.halls.works.iter().position(|w| rest.iter().all(|t| t.id != w.id));
            if let Some(i) = gone.filter(|_| rest.len() + 1 == self.halls.works.len()) {
                self.halls.works.remove(i);
                self.halls.cards.remove(i);
            } else {
                let cards: Vec<HallCard> = rest.iter().map(plain).collect();
                self.halls.works = rest;
                self.halls.cards.set_vec(cards);
            }
        }
        if ranks.is_empty() && self.halls.works.is_empty() {
            self.hall(|g| g.set_about("تظهر هنا الأعمال بعد مشاهدتها، فيُلمس العمل وتُختار مرتبته.".into()));
        }
    }

    fn hall_need_rank(&mut self, r: usize, at: usize) {
        let Some(t) = self.halls.ranked.get(r).and_then(|x| x.get(at)).cloned() else { return };
        if self.halls.ranks[r].row_data(at).is_some_and(|c| c.state == 1) {
            return;
        }
        let (w, h) = (self.pixels(78.0), self.pixels(116.0));
        self.ask_picture(t.poster.clone().into_iter().chain(t.background.clone()).collect(), w, h, 0.0, move |app, p| {
            if app.halls.ranked[r].get(at).is_some_and(|x| x.id == t.id) {
                card(&app.halls.ranks[r], at, p);
            }
        });
    }

    fn hall_hold(&mut self, rank: i32, at: usize) {
        let from = if rank < 0 { self.halls.works.get(at) } else { self.halls.ranked[rank as usize].get(at) };
        let Some(t) = from.cloned() else { return };
        let again = self.halls.held.as_ref().is_some_and(|h| h.id == t.id) && self.hall(|g| g.get_held()) != Some(-1);
        self.hall(|g| {
            g.set_held(if again { -1 } else if rank < 0 { at as i32 } else { (rank + 1) * 1000 + at as i32 });
            g.set_held_name(t.name.as_str().into());
            g.set_held_rank(rank);
        });
        self.halls.held = Some(t);
    }

    fn hall_give(&mut self, rank: usize) {
        let Some(t) = self.halls.held.clone() else { return };
        let who = self.who();
        self.room_change(&who, |r| r.rank(&t, rank));
        self.hall(|g| g.set_held(-1));
        self.hall_ranks();
    }

    // ------------------------------------------------------------ the game

    fn hall_scenes(&mut self) {
        self.halls.turns += 1;
        let mut all: Vec<(String, String)> = Vec::new();
        for t in self.mine.watched_works() {
            if let Some(b) = t.background.filter(|b| !t.name.is_empty() && all.iter().all(|a| a.0 != t.name && a.1 != *b)) {
                all.push((t.name, b));
            }
        }
        self.halls.names = all.iter().map(|a| a.0.clone()).collect();
        let ready = all.len() >= 4;
        self.halls.scenes = shuffled(all);
        self.halls.scenes.truncate(ROUNDS);
        (self.halls.round, self.halls.score) = (0, 0);
        self.hall(|g| {
            g.set_over(false);
            g.set_scene_ready(false);
            g.set_answers(ModelRc::default());
            g.set_answered(-1);
            g.set_score("".into());
            g.set_note(if ready { "" } else { "تبدأ اللعبة بعد مشاهدة أربعة أعمال على الأقل." }.into());
        });
        if ready {
            self.hall_scene();
        }
    }

    fn hall_scene(&mut self) {
        let h = &mut self.halls;
        let Some((name, url)) = h.scenes.get(h.round).cloned() else { return };
        h.turns += 1;
        let turn = h.turns;
        let others: Vec<String> = shuffled(h.names.iter().filter(|n| **n != name).cloned().collect()).into_iter().take(3).collect();
        h.answers = shuffled(others.into_iter().chain([name.clone()]).collect());
        h.right = h.answers.iter().position(|a| *a == name).unwrap_or(0);
        let said = format!("اللقطة {} من {}  ·  الصحيح {}", h.round + 1, h.scenes.len(), h.score);
        let answers: Vec<slint::SharedString> = h.answers.iter().map(Into::into).collect();
        self.hall(|g| {
            g.set_scene_ready(false);
            g.set_answered(-1);
            g.set_right(-1);
            g.set_answers(ModelRc::new(VecModel::from(answers)));
            g.set_score(said.into());
        });
        // So few points that only its light and colours can be told.
        self.ask_picture(vec![url], 30, 17, 0.0, move |app, p| {
            if let (Some(p), true) = (p, app.halls.turns == turn) {
                app.hall(|g| {
                    g.set_scene(p);
                    g.set_scene_ready(true);
                });
            }
        });
    }

    fn hall_answer(&mut self, at: usize) {
        if self.hall(|g| g.get_answered()) != Some(-1) {
            return;
        }
        let h = &mut self.halls;
        h.score += usize::from(at == h.right);
        h.turns += 1;
        let (turn, right) = (h.turns, h.right);
        let Some((_, url)) = h.scenes.get(h.round).cloned() else { return };
        self.sound(if at == right { crate::touches::GLINT } else { crate::touches::WRONG });
        self.hall(|g| {
            g.set_answered(at as i32);
            g.set_right(right as i32);
        });
        let w = self.pixels(900.0).min(1600);
        self.ask_picture(vec![url], w, w * 9 / 16, 0.0, move |app, p| {
            if let (Some(p), true) = (p, app.halls.turns == turn) {
                app.hall(|g| g.set_scene(p));
            }
        });
    }

    fn hall_next(&mut self) {
        if self.hall(|g| g.get_over()) == Some(true) {
            return self.hall_scenes();
        }
        self.halls.round += 1;
        if self.halls.round < self.halls.scenes.len() {
            return self.hall_scene();
        }
        let (n, all) = (self.halls.score, self.halls.scenes.len());
        let word = if n == all { "كلها صحيحة" } else if n * 2 >= all { "ذاكرة جيدة" } else { "جولة أخرى تُنعش الذاكرة" };
        self.hall(|g| {
            g.set_score(format!("{n} من {all}\n{word}").into());
            g.set_over(true);
        });
    }

    // ------------------------------------------------------------ lines that were kept

    fn hall_lines(&mut self) {
        let all: Vec<(Title, HallCard)> = self
            .cinema
            .tools
            .marks
            .iter()
            .rev()
            .filter(|m| !m.line.is_empty())
            .map(|m| {
                let work = if m.work.is_empty() { self.mine.name_of(&m.content_id).unwrap_or_default() } else { m.work.clone() };
                let at = m.at as i64;
                let clock = if at >= 3600 { format!("{}:{:02}:{:02}", at / 3600, at / 60 % 60, at % 60) } else { format!("{}:{:02}", at / 60, at % 60) };
                let line: Vec<String> = [work.clone(), m.title.clone(), clock].into_iter().filter(|x| !x.is_empty()).collect();
                let series = m.series || !m.title.is_empty();
                (Title { id: m.content_id.clone(), kind: if series { "series" } else { "movie" }.into(), name: work, ..Default::default() }, HallCard { name: m.line.as_str().into(), line: line.join("  ·  ").into(), ..Default::default() })
            })
            .collect();
        self.hall_put(all, "لا عبارات بعد. أثناء المشاهدة تُفتح الأدوات، ثم «حفظ العبارة»، فتبقى هنا مع موضعها.");
    }

    fn hall_drop(&mut self, at: usize) {
        let marks = &mut self.cinema.tools.marks;
        let lines: Vec<usize> = marks.iter().enumerate().rev().filter(|m| !m.1.line.is_empty()).map(|m| m.0).collect();
        let Some(i) = lines.get(at).copied() else { return };
        let gone = marks.remove(i);
        self.save_marks();
        self.hall_lines();
        self.toast_with("حُذفت العبارة", "تراجع", move |app| {
            let i = i.min(app.cinema.tools.marks.len());
            app.cinema.tools.marks.insert(i, gone);
            app.save_marks();
            app.hall_lines();
        });
    }

    // ------------------------------------------------------------ watching without a trace

    pub fn private_on(&self) -> bool {
        self.home.all.private
    }

    pub fn private_turn(&mut self) {
        self.home.all.private ^= true;
        self.home_save();
        self.private_show();
        self.toast(if self.home.all.private { "الوضع الخاص يعمل: لا يُسجَّل شيء مما يُشاهد أو يُبحث عنه" } else { "أُوقف الوضع الخاص، ويُسجَّل ما يُشاهد من الآن" });
    }

    pub fn private_show(&self) {
        let on = self.home.all.private;
        self.hall(|g| g.set_private(on));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_chance() {
        assert_eq!([25, 60, 90, 120, 150, 100].map(said_minutes), ["25 دقيقة", "ساعة", "ساعة ونصف", "ساعتان", "ساعتان ونصف", "ساعة و40 د"]);
        let mut all = shuffled((0..50).collect::<Vec<_>>());
        assert_ne!(all, (0..50).collect::<Vec<_>>());
        all.sort_unstable();
        assert_eq!(all, (0..50).collect::<Vec<_>>());
        assert!((0..200).map(|_| chance(3)).collect::<HashSet<_>>().len() == 3);
    }
}
