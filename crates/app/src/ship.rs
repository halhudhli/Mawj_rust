//! «السفينة»: watching with others. What is played, stopped or moved here is so for everyone aboard.

use crate::cinema::Request;
use crate::{later, on_screen, tablet, App, Mate, Said};
use mawj_core::party::{self, Event, Fix, Media, Me, Order, Playback};
use mawj_player::Command;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

/// After a change of one's own, or after moving to where the others are, the film is given this long to settle.
const SETTLE: Duration = Duration::from_millis(1800);

#[derive(Default)]
pub struct Aboard {
    ship: Option<party::Ship>,
    orders: Option<UnboundedSender<Order>>,
    /// Played a little faster or slower to come level with the others.
    leaning: bool,
    calm: Option<Instant>,
    said: Option<&'static str>,
    note: String,
    busy: bool,
    picture: String,
    lines: usize,
    turn: u64,
}

pub fn wire(ui: &crate::MainWindow) {
    let g = ui.global::<crate::Ship>();
    g.on_back(|| {
        later(|app| {
            if let Some(ui) = app.ui.upgrade() {
                ui.global::<crate::Ship>().set_open(false);
            }
            app.keyboard_rest();
        })
    });
    g.on_act(|i| later(move |app| app.ship_act(i)));
    g.on_say(|w| later(move |app| app.ship_say(&w)));
    g.on_only(|on| later(move |app| app.ship_order(Order::HostOnly(on))));
}

fn stands(state: Option<&str>) -> &'static str {
    match state {
        Some("ready") => "جاهز",
        Some("loading") => "يُفتح المصدر",
        Some("buffering") => "جارٍ التحميل",
        Some("browsing") => "لم يُختر المصدر",
        _ => "غير متصل",
    }
}

impl App {
    fn ship_media(&self) -> Option<Media> {
        let r = self.cinema.request.as_ref().filter(|_| self.cinema.playing.is_some() && !self.live_on())?;
        let mut m = Media::of(&r.title, r.place, &r.id, &r.name);
        if m.background.is_none() {
            m.background = self.known_details(&r.title.id).and_then(|d| d.title.background.clone());
        }
        Some(m)
    }

    pub fn is_aboard(&self) -> bool {
        self.ship.ship.is_some()
    }

    pub fn aboard(&self) -> usize {
        self.ship.ship.as_ref().map_or(0, |s| s.members.len())
    }

    pub fn ship_open(&mut self) {
        self.ship.note.clear();
        self.ship_show();
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<crate::Ship>().set_open(true);
        }
        self.mate_watch_keyboard();
    }

    pub fn ship_is_open(&self) -> bool {
        self.ui.upgrade().is_some_and(|ui| ui.global::<crate::Ship>().get_open())
    }

    fn ship_show(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let g = ui.global::<crate::Ship>();
        let here = self.ship_media();
        let can = self.account.signed_in_now();
        g.set_can(can);
        g.set_busy(self.ship.busy);
        g.set_over_film(here.is_some());
        let mut note = self.ship.note.clone();
        let (media, name, line, button) = match &self.ship.ship {
            Some(s) => {
                let crew: Vec<Mate> = s
                    .members
                    .iter()
                    // Laid out from left to right, so the host comes last.
                    .rev()
                    .map(|m| Mate {
                        name: if m.id == s.me { "أنا".into() } else { m.display_name.as_str().into() },
                        initial: m.display_name.trim().chars().next().map(String::from).unwrap_or_default().into(),
                        state: if m.id == s.host { format!("المضيف · {}", stands(s.states.get(&m.id).map(String::as_str))) } else { stands(s.states.get(&m.id).map(String::as_str)).into() }.into(),
                        here: s.states.contains_key(&m.id),
                        host: m.id == s.host,
                        tint: crate::me::tint(m.avatar_color.as_deref().unwrap_or("")),
                    })
                    .collect();
                g.set_crew(ModelRc::new(VecModel::from(crew)));
                g.set_said(ModelRc::new(VecModel::from(s.lines.iter().rev().take(40).rev().map(|l| Said { who: l.who.as_str().into(), words: l.words.as_str().into(), mine: l.mine }).collect::<Vec<_>>())));
                g.set_code(party::spaced(&s.code).into());
                g.set_host(s.is_host());
                g.set_host_only(s.host_only);
                let same = here.as_ref().is_some_and(|h| h.key() == s.media.key());
                let place = s.media.season.zip(s.media.episode).map(|(a, b)| format!("الموسم {a}، الحلقة {b}  ·  ")).unwrap_or_default();
                let who = crate::person::counted(s.members.len(), ["شخص واحد", "شخصان", "أشخاص", "شخصاً", "شخص"]);
                let line = format!("{place}على متن السفينة {who}{}", if s.linked { "" } else { "  ·  يُعاد الاتصال…" });
                let name = self.said_name(&s.media.title);
                (Some(s.media.clone()), name, line, if same { "متابعة العرض" } else { "اختيار المصدر" })
            }
            None => match here {
                Some(m) => (Some(m.clone()), self.said_name(&m.title), "يُشاهد العمل في اللحظة نفسها على كل جهاز: التشغيل والإيقاف والتقديم للجميع. يدخل الآخرون بالرمز من موج أو نوفيو، كلٌّ بمصدره.".to_string(), if can { "إبحار بهذا العمل" } else { "" }),
                None => (None, "مشاهدة جماعية".into(), "يُشغَّل العمل أولاً، ثم تُفتح السفينة من أدوات المشغّل فتظهر دعوة بالرمز. وللصعود إلى سفينة قائمة يُكتب رمزها هنا.".into(), ""),
            },
        };
        if !can && note.is_empty() {
            note = "تعمل المشاهدة الجماعية بحساب نوفيو، ويُسجَّل الدخول من الإعدادات.".into();
        }
        g.set_aboard(self.ship.ship.is_some());
        g.set_name(name.into());
        g.set_line(line.into());
        g.set_button(button.into());
        g.set_note(note.into());
        let url = media.and_then(|m| m.background.or(m.poster)).unwrap_or_default();
        if url != self.ship.picture {
            self.ship.picture = url.clone();
            g.set_picture_ready(false);
            if !url.is_empty() {
                let w = ui.window().size().width.clamp(640, 1920);
                self.ask_picture(vec![url.clone()], w, w * 9 / 21, 0.0, move |app, p| {
                    if let (true, Some(p), Some(ui)) = (app.ship.picture == url, p, app.ui.upgrade()) {
                        let g = ui.global::<crate::Ship>();
                        g.set_picture(p);
                        g.set_picture_ready(true);
                    }
                });
            }
        }
    }

    fn ship_note(&mut self, text: impl Into<String>) {
        self.ship.busy = false;
        self.ship.note = text.into();
        self.ship_show();
    }

    fn ship_shut(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<crate::Ship>().set_open(false);
        }
        self.keyboard_rest();
    }

    fn ship_act(&mut self, i: i32) {
        match i {
            0 if self.ship.ship.is_some() => {
                let same = self.ship_media().map(|m| m.key()) == self.ship.ship.as_ref().map(|s| s.media.key());
                self.ship_shut();
                if !same {
                    self.ship_follow();
                }
            }
            0 => {
                let Some(m) = self.ship_media() else { return };
                self.ship_board(Ok(m));
            }
            1 => {
                let typed = self.ui.upgrade().map(|ui| ui.global::<crate::Ship>().get_typed().to_string()).unwrap_or_default();
                match party::code(&typed) {
                    Some(c) => self.ship_board(Err(c)),
                    None => self.ship_note("الرمز ستة أحرف وأرقام"),
                }
            }
            2 => {
                self.ship_order(Order::Leave);
                self.ship_over("");
            }
            3 => {
                self.ship_order(Order::End);
                self.ship_over("انتهت الرحلة للجميع");
            }
            _ => {
                let Some(s) = &self.ship.ship else { return };
                let words = format!("مشاهدة جماعية لـ«{}» في موج أو نوفيو. رمز الدعوة: {}", self.said_name(&s.media.title), party::spaced(&s.code));
                if !tablet::share(&words) {
                    self.toast("تعذّر فتح المشاركة على هذا الجهاز");
                }
            }
        }
    }

    fn ship_board(&mut self, how: Result<Media, String>) {
        if self.ship.busy {
            return;
        }
        self.ship.busy = true;
        self.ship.note.clear();
        self.ship.turn += 1;
        let turn = self.ship.turn;
        self.ship_show();
        let p = self.me.profile.clone().unwrap_or_default();
        let me = Me { device: self.device(), name: if p.name.trim().is_empty() { "موج".into() } else { p.name.clone() }, avatar: p.avatar_url.clone(), color: Some(p.avatar_color_hex.clone()).filter(|c| !c.is_empty()), profile: p.profile_index };
        let account = self.account.clone();
        self.rt.spawn(async move {
            let s = match party::board(&account, &me, how).await {
                Ok(s) => s,
                Err(e) => return on_screen(move |app| if app.ship.turn == turn { app.ship_note(party::says(&e)) }),
            };
            let (tell, orders) = tokio::sync::mpsc::unbounded_channel();
            let first = s.clone();
            on_screen(move |app| {
                if app.ship.turn == turn {
                    app.ship = Aboard { ship: Some(first), orders: Some(tell), turn, ..Default::default() };
                    app.ship_show();
                    app.show_tools();
                }
            });
            party::sail(account, me, s, orders, move |e| on_screen(move |app| if app.ship.turn == turn { app.ship_event(e) })).await;
        });
    }

    fn ship_order(&self, o: Order) {
        if let Some(t) = &self.ship.orders {
            let _ = t.send(o);
        }
    }

    fn ship_event(&mut self, e: Event) {
        match e {
            Event::Now(s) => {
                let old = self.ship.ship.replace(s.clone());
                if s.lines.len() > self.ship.lines {
                    self.ship.lines = s.lines.len();
                    if let Some(l) = s.lines.last().filter(|l| !l.mine && !self.ship_is_open()) {
                        self.toast(&format!("{}: {}", l.who, l.words));
                    }
                }
                let other = old.is_some_and(|o| o.media.key() != s.media.key());
                if other && self.ship_media().map(|m| m.key()) != Some(s.media.key()) {
                    self.toast(&format!("انتقلت السفينة إلى «{}»", self.said_name(&s.media.title)));
                    if self.cinema.playing.is_some() && !s.is_host() {
                        self.ship_follow();
                    }
                }
                if self.ship_is_open() {
                    self.ship_show();
                }
            }
            Event::Note(n) => self.toast(&n),
            Event::Over(why) => self.ship_over(&why),
        }
    }

    fn ship_over(&mut self, why: &str) {
        if self.ship.leaning {
            self.film_send(Command::Speed(self.cinema.speed()));
        }
        self.ship = Aboard { turn: self.ship.turn + 1, note: why.into(), ..Default::default() };
        if self.ship_is_open() {
            self.ship_show();
        } else if !why.is_empty() {
            self.toast(why);
        }
        self.show_tools();
    }

    /// Opens the sources of what the others watch.
    fn ship_follow(&mut self) {
        let Some(m) = self.ship.ship.as_ref().map(|s| s.media.clone()) else { return };
        let place = m.season.zip(m.episode);
        let title = m.work();
        let id = m.video_id.clone().unwrap_or_else(|| place.map_or(title.id.clone(), |(s, e)| format!("{}:{s}:{e}", title.id)));
        if self.cinema.player.is_some() {
            self.close_player();
        }
        self.open_sources(Request { title, place, id, name: m.episode_title.unwrap_or_default() });
    }

    fn ship_say(&mut self, words: &str) {
        let words = words.trim();
        if words.is_empty() {
            return;
        }
        self.ship_order(Order::Say(words.chars().take(300).collect()));
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<crate::Ship>().set_words("".into());
        }
    }

    // ------------------------------------------------------------ the film

    /// True, and said so, when the film is the host's alone to steer.
    pub fn ship_bars(&mut self) -> bool {
        let barred = self.ship.ship.as_ref().is_some_and(|s| !s.steers() && self.ship_media().is_some_and(|m| m.key() == s.media.key()));
        if barred {
            self.toast("التحكم للمضيف وحده");
        }
        barred
    }

    /// The owner played, stopped, moved or changed the speed: everyone is told, if that is allowed.
    pub fn ship_tell(&mut self) {
        let Some(s) = self.ship.ship.as_ref().filter(|s| self.ship_media().is_some_and(|m| m.key() == s.media.key())) else { return };
        if !s.steers() {
            return;
        }
        let n = &self.cinema.news;
        let order = Order::Play { paused: n.paused, position: (n.position * 1000.0) as i64, rate: self.cinema.speed() };
        self.ship.leaning = false;
        self.ship.calm = Some(Instant::now());
        self.ship_order(order);
    }

    /// Another film was opened here. Only the host takes the ship with it.
    pub fn ship_new_film(&mut self) {
        self.ship.said = None;
        self.ship.leaning = false;
        let (Some(s), Some(m)) = (&self.ship.ship, self.ship_media()) else { return };
        if m.key() != s.media.key() && s.is_host() {
            self.ship_order(Order::Media(m, 0));
        }
    }

    /// Told with every piece of news from the player.
    pub fn ship_film(&mut self) {
        let Some(s) = &self.ship.ship else { return };
        let same = self.ship_media().is_some_and(|m| m.key() == s.media.key());
        let n = &self.cinema.news;
        let how = if !same { "browsing" } else if !n.loaded { "loading" } else if n.busy { "buffering" } else { "ready" };
        if self.ship.said != Some(how) {
            self.ship.said = Some(how);
            self.ship_order(Order::State(how));
        }
        let Some(s) = &self.ship.ship else { return };
        if !same || !n.loaded || n.busy || self.cast_on() || self.ship.calm.is_some_and(|t| t.elapsed() < SETTLE) {
            return;
        }
        let Some(p) = s.playback.clone() else {
            // The first to have a picture says where the film stands.
            if s.is_host() {
                self.ship_tell();
            }
            return;
        };
        let there = p.now(s.clock());
        self.ship_level(&p, there);
    }

    fn ship_level(&mut self, p: &Playback, there: i64) {
        let end = (self.cinema.news.duration * 1000.0) as i64;
        if self.cinema.news.ended || end > 0 && there >= end - 1000 {
            return;
        }
        if self.cinema.speed() != p.rate {
            self.cinema.set_speed(p.rate);
            self.film_send(Command::Speed(p.rate));
        }
        if self.cinema.news.paused != p.paused {
            self.cinema.news.paused = p.paused;
            self.film_send(Command::Pause(p.paused));
            self.ship.calm = Some(Instant::now() - SETTLE / 2);
            self.show_news();
        }
        let here = (self.cinema.news.position * 1000.0) as i64;
        match party::fix(here, there, p, self.ship.leaning) {
            Fix::Seek(to) => {
                self.ship.leaning = false;
                self.ship.calm = Some(Instant::now());
                self.film_send(Command::Speed(p.rate));
                // While it is on its way the others go on.
                self.film_moved(to as f64 / 1000.0 + if p.paused { 0.0 } else { 0.4 });
            }
            Fix::Speed(s) => {
                self.ship.leaning = true;
                self.film_send(Command::Speed(s));
            }
            Fix::Nothing if self.ship.leaning => {
                self.ship.leaning = false;
                self.film_send(Command::Speed(p.rate));
            }
            Fix::Nothing => {}
        }
    }
}
