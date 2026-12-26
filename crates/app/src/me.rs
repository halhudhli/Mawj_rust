//! Who is watching: the account, its profiles, and what they bring to the home page.

use crate::{later, on_screen, wide, App, ProfileCard, HOME};
use mawj_core::account::{Account, LinkState, Profile, RowChoice, Trouble};
use mawj_core::cache::write_whole;
use mawj_core::details;
use mawj_core::library;
use mawj_core::model::Title;
use mawj_core::watching::{self, Continue, Progress};
use serde::{Deserialize, Serialize};
use slint::{Color, Image, Model, Rgba8Pixel, SharedPixelBuffer, VecModel};
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

const CONTINUE_LIMIT: usize = 15;
const DETAILS_AGE: Duration = Duration::from_secs(12 * 3600);

/// Kept on the tablet, so the app opens as this profile left it even without a network.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Me {
    guest: bool,
    pub profile: Option<Profile>,
    pub addons: Vec<String>,
    pub choices: Vec<RowChoice>,
    pub progress: Vec<Progress>,
    pub library: Vec<library::Kept>,
}

impl Me {
    pub fn load(dir: &Path) -> Me {
        std::fs::read(dir.join("me.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
}

#[derive(Default)]
pub struct People {
    list: Vec<Profile>,
    cards: Rc<VecModel<ProfileCard>>,
    asking_pin: Option<usize>,
    /// Changes whenever a sign-in from the phone is started or abandoned.
    link: u32,
    pub going: Vec<Continue>,
    going_cards: Rc<VecModel<crate::Wide>>,
}

impl People {
    pub fn count(&self) -> usize {
        self.list.len()
    }
}

pub fn wire(ui: &crate::MainWindow, people: &People, account: &Account) {
    ui.set_people(people.cards.clone().into());
    ui.set_going(people.going_cards.clone().into());
    ui.set_account_ready(account.available());
    ui.on_sign_in(|mail, pass| later(move |app| app.sign_in(&mail, &pass)));
    ui.on_sign_out(|| later(|app| app.sign_out()));
    ui.on_guest(|| later(|app| app.stay_guest()));
    ui.on_show_account(|| later(|app| app.show_account()));
    ui.on_new_link(|| later(|app| app.start_link()));
    ui.on_choose_person(|i| later(move |app| app.choose(i as usize)));
    ui.on_need_person(|i| later(move |app| app.need_person(i as usize)));
    ui.on_retry_people(|| later(|app| app.show_people()));
    ui.on_enter_pin(|p| later(move |app| app.enter_pin(&p)));
    ui.on_leave_pin(|| later(|app| app.leave_pin()));
    ui.on_need_going(|i| later(move |app| app.need_going(i as usize)));
    ui.on_hold_going(|i| {
        later(move |app| {
            if let Some(t) = app.going_title(i as usize) {
                app.mate_about(t);
            }
        })
    });
    ui.on_open_going(|i| later(move |app| app.open_going(i as usize)));
}

fn says(t: &Trouble) -> String {
    match t {
        Trouble::Refused(s) if s.contains("not_confirmed") => "لم يُؤكَّد البريد الإلكتروني بعد. يُرجى فتح رسالة التأكيد أولاً.".into(),
        Trouble::Refused(_) => "البريد الإلكتروني أو كلمة المرور غير صحيحة.".into(),
        Trouble::SignedOut => "انتهت الجلسة. يُرجى تسجيل الدخول من جديد.".into(),
        Trouble::Unreachable(s) => format!("تعذّر الوصول إلى خدمة الحساب. ({s})"),
    }
}

pub fn tint(hex: &str) -> Color {
    let n = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x2a3c52);
    // The profile's own colour, deepened to sit on the night sea.
    let part = |shift: u32| ((n >> shift & 0xff) * 3 / 5) as u8;
    Color::from_rgb_u8(part(16), part(8), part(0))
}

pub fn initial(name: &str) -> String {
    let name = name.trim();
    let bare = name.strip_prefix("ال").filter(|n| n.chars().count() > 1).unwrap_or(name);
    bare.chars().next().map(String::from).unwrap_or_default()
}

pub fn qr(text: &str) -> Option<Image> {
    let code = qrcode::QrCode::new(text).ok()?;
    let n = code.width() as u32;
    let mut px = SharedPixelBuffer::<Rgba8Pixel>::new(n, n);
    for (p, dark) in px.make_mut_slice().iter_mut().zip(code.to_colors()) {
        *p = if dark == qrcode::Color::Dark { Rgba8Pixel::new(7, 13, 20, 255) } else { Rgba8Pixel::new(238, 242, 246, 255) };
    }
    Some(Image::from_rgba8(px))
}

impl App {
    /// What was watched last, the latest first.
    pub fn mate_lately(&self) -> Vec<String> {
        self.people.going.iter().map(|g| g.name.clone()).collect()
    }

    /// What was being watched: its number, its name and whether it is a series.
    pub fn going_works(&self) -> Vec<(String, String, bool)> {
        self.people.going.iter().map(|g| (g.id.clone(), g.name.clone(), g.kind != "movie")).collect()
    }

    pub fn going_picture(&self, id: &str) -> Option<String> {
        self.people.going.iter().find(|g| g.id == id)?.picture.clone()
    }

    /// What to open with: the last profile, the choice of one, signing in, or simply the home page.
    pub fn begin(&mut self) {
        self.show_me();
        self.kids_sync();
        self.private_show();
        self.fresh_look();
        self.newer_look(false);
        if !self.account.available() {
            self.load(HOME, false);
        } else if self.account.signed_in_now() {
            match self.me.profile.clone() {
                Some(p) if self.settings.remember_profile && !p.pin_enabled => {
                    self.build_going();
                    self.load(HOME, false);
                    self.sync();
                }
                _ => self.show_people(),
            }
        } else {
            self.load(HOME, false);
            if !self.me.guest {
                self.show_sign_in();
            }
        }
    }

    pub fn save_me(&self) {
        if let Ok(b) = serde_json::to_vec(&self.me) {
            let path = self.dir.join("me.json");
            let _ = write_whole(&path, &b);
        }
    }

    fn show_me(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let signed = self.account.signed_in_now();
        let name = self.me.profile.as_ref().map(|p| p.name.clone()).unwrap_or_default();
        let mail = self.account.email_now().unwrap_or_default();
        let line: Vec<&str> = [name.as_str(), mail.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
        ui.set_signed_in(signed);
        ui.set_account_line(
            if !self.account.available() {
                "الحساب غير متاح في هذه النسخة".into()
            } else if signed {
                line.join("  ·  ")
            } else {
                "لم يُسجَّل الدخول".into()
            }
            .into(),
        );
        ui.set_me_initial(if signed { initial(&name) } else { String::new() }.into());
        ui.set_me_picture_ready(false);
        if let Some(url) = self.me.profile.as_ref().filter(|_| signed).and_then(|p| self.portrait(p)) {
            let size = self.pixels(42.0);
            self.ask_picture(vec![url], size, size, size as f32 / 2.0, |app, p| {
                if let (Some(ui), Some(p), true) = (app.ui.upgrade(), p, app.account.signed_in_now()) {
                    ui.set_me_picture(p);
                    ui.set_me_picture_ready(true);
                }
            });
        }
    }

    pub fn show_account(&mut self) {
        if self.account.signed_in_now() { self.show_people() } else { self.show_sign_in() }
    }

    fn show_sign_in(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_sign_error("".into());
        ui.set_sign_busy(false);
        ui.set_layer(2);
        self.start_link();
    }

    fn sign_in(&mut self, mail: &str, pass: &str) {
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_sign_busy(true);
        ui.set_sign_error("".into());
        let (account, mail, pass) = (self.account.clone(), mail.to_string(), pass.to_string());
        self.rt.spawn(async move {
            let result = account.sign_in(&mail, &pass).await;
            on_screen(move |app| {
                let Some(ui) = app.ui.upgrade() else { return };
                ui.set_sign_busy(false);
                match result {
                    Ok(()) => app.signed_in(),
                    Err(t) => ui.set_sign_error(says(&t).into()),
                }
            });
        });
    }

    fn signed_in(&mut self) {
        self.people.link += 1;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_password("".into());
        }
        self.me.guest = false;
        self.save_me();
        self.show_me();
        self.show_people();
    }

    fn start_link(&mut self) {
        self.people.link += 1;
        let turn = self.people.link;
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_link_code("".into());
        ui.set_link_note("جارٍ تجهيز الرمز…".into());
        let account = self.account.clone();
        self.rt.spawn(async move {
            // The tablet may still be joining the network, so the first refusals are not final.
            let mut tries = 0;
            let link = loop {
                match account.start_link().await {
                    Ok(l) => break l,
                    Err(t) => {
                        tries += 1;
                        if tries < 5 {
                            tokio::time::sleep(Duration::from_secs(2 * tries)).await;
                            continue;
                        }
                        let why = match t {
                            Trouble::Unreachable(s) => format!(" ({s})"),
                            _ => String::new(),
                        };
                        on_screen(move |app| app.link_note(turn, &format!("تعذّر تجهيز الرمز. بالضغط هنا تُعاد المحاولة.{why}"), true));
                        return;
                    }
                }
            };
            let (code, page) = (link.code.clone(), link.page.clone());
            on_screen(move |app| {
                app.link_note(turn, "يُصوَّر الرمز بالجوال المسجّل، أو يُكتب في nuvio.tv/link", false);
                if let (Some(ui), true) = (app.ui.upgrade(), app.people.link == turn) {
                    ui.set_link_picture(qr(&page).unwrap_or_default());
                    ui.set_link_code(code.into());
                }
            });
            // Asks until the phone answers, for as long as the page is open and the code is good.
            let (mut failures, mut turns) = (0, 0);
            while failures < 3 && turns < 120 {
                turns += 1;
                match account.follow_link(&link).await {
                    Ok(LinkState::Waiting) => failures = 0,
                    Ok(LinkState::Done) => {
                        on_screen(move |app| app.signed_in());
                        return;
                    }
                    Ok(LinkState::Over) => break,
                    Err(_) => failures += 1,
                }
                let (tell, heard) = tokio::sync::oneshot::channel();
                on_screen(move |app| {
                    let _ = tell.send(app.people.link == turn);
                });
                if !heard.await.unwrap_or(false) {
                    return;
                }
            }
            on_screen(move |app| app.link_note(turn, "انتهت مدة الرمز. بالضغط هنا يظهر رمز جديد.", true));
        });
    }

    fn link_note(&self, turn: u32, text: &str, clear: bool) {
        if let (Some(ui), true) = (self.ui.upgrade(), self.people.link == turn) {
            ui.set_link_note(text.into());
            if clear {
                ui.set_link_code("".into());
            }
        }
    }

    fn stay_guest(&mut self) {
        self.people.link += 1;
        self.me.guest = true;
        self.save_me();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_layer(0);
        }
    }

    /// The back key on the pages of this file.
    pub fn leave_layer(&mut self, layer: i32) {
        match layer {
            2 => self.stay_guest(),
            3 if self.people.asking_pin.is_some() => self.leave_pin(),
            3 if self.inside => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_layer(0);
                }
            }
            _ => {
                let _ = slint::quit_event_loop();
            }
        }
    }

    pub fn show_people(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        self.leave_pin();
        ui.set_people_editing(false);
        ui.set_people_error("".into());
        ui.set_people_loading(true);
        ui.set_layer(3);
        let account = self.account.clone();
        self.rt.spawn(async move {
            let result = account.profiles().await;
            on_screen(move |app| {
                let Some(ui) = app.ui.upgrade() else { return };
                ui.set_people_loading(false);
                match result {
                    Ok(list) if !list.is_empty() => app.set_people(list),
                    // An account nobody has opened yet has no profiles: it is watched as its first.
                    Ok(_) => app.enter(Profile { profile_index: 1, name: "الملف الأول".into(), ..Default::default() }),
                    Err(Trouble::SignedOut) => app.signed_out(true),
                    // Without a network the profile used last still opens.
                    Err(t) => match app.me.profile.clone().filter(|_| app.people.list.is_empty()) {
                        Some(p) if !p.pin_enabled => app.set_people(vec![p]),
                        _ => ui.set_people_error(says(&t).into()),
                    },
                }
            });
        });
    }

    fn set_people(&mut self, list: Vec<Profile>) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_people_can_add((list.len() as i32) < mawj_core::account::PROFILES);
        }
        let cards: Vec<ProfileCard> = list
            .iter()
            .map(|p| ProfileCard {
                id: p.profile_index,
                name: p.name.as_str().into(),
                initial: initial(&p.name).into(),
                tint: tint(&p.avatar_color_hex),
                locked: p.pin_enabled,
                picture: Image::default(),
                state: 0,
            })
            .collect();
        self.people.list = list;
        self.people.cards.set_vec(cards);
    }

    fn need_person(&mut self, at: usize) {
        let Some(p) = self.people.list.get(at).cloned() else { return };
        let Some(url) = self.portrait(&p) else { return };
        let size = self.pixels(128.0);
        self.ask_picture(vec![url], size, size, size as f32 / 2.0, move |app, i| {
            let same = app.people.list.get(at).is_some_and(|x| x.profile_index == p.profile_index);
            if let (true, Some(i), Some(mut c)) = (same, i, app.people.cards.row_data(at)) {
                c.picture = i;
                c.state = 1;
                app.people.cards.set_row_data(at, c);
            }
        });
    }

    fn choose(&mut self, at: usize) {
        let Some(p) = self.people.list.get(at).cloned() else { return };
        if self.ui.upgrade().is_some_and(|ui| ui.get_people_editing()) {
            return self.dress_ask(p);
        }
        if !p.pin_enabled {
            self.enter(p);
            return;
        }
        let Some(ui) = self.ui.upgrade() else { return };
        self.people.asking_pin = Some(at);
        ui.set_pin("".into());
        ui.set_pin_note("يُكتب رمز الملف".into());
        ui.set_locked_name(p.name.as_str().into());
        ui.set_people_finger(self.finger_opens(p.profile_index));
        ui.set_locked(at as i32);
        if self.finger_opens(p.profile_index) {
            self.people_finger();
        }
    }

    pub fn people_finger(&mut self) {
        let Some(p) = self.people.asking_pin.and_then(|at| self.people.list.get(at)).cloned() else { return };
        self.finger(&p.name.clone(), move |app| {
            app.leave_pin();
            app.enter(p);
        });
    }

    /// The profiles were changed: they are read once more where they are on screen.
    pub fn people_again(&mut self) {
        self.show_me();
        if self.ui.upgrade().is_some_and(|ui| ui.get_layer() == 3) {
            self.show_people();
        }
    }

    pub fn going(&self) -> &[Continue] {
        &self.people.going
    }

    fn leave_pin(&mut self) {
        self.people.asking_pin = None;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_pin("".into());
            ui.set_locked(-1);
        }
    }

    fn enter_pin(&mut self, pin: &str) {
        let Some(at) = self.people.asking_pin else { return };
        let Some(p) = self.people.list.get(at).cloned() else { return };
        if let Some(ui) = self.ui.upgrade() {
            ui.set_pin_note("جارٍ التحقق…".into());
        }
        let (account, pin) = (self.account.clone(), pin.to_string());
        self.rt.spawn(async move {
            let result = account.check_pin(p.profile_index, &pin).await;
            on_screen(move |app| {
                if app.people.asking_pin != Some(at) {
                    return;
                }
                let Some(ui) = app.ui.upgrade() else { return };
                ui.set_pin("".into());
                match result {
                    Ok((true, _)) => {
                        app.leave_pin();
                        app.enter(p);
                    }
                    Ok((false, wait)) if wait > 0 => ui.set_pin_note(format!("محاولات كثيرة. تُتاح المحاولة بعد {wait} ثانية.").into()),
                    Ok(_) => ui.set_pin_note("الرمز غير صحيح".into()),
                    Err(t) => ui.set_pin_note(says(&t).into()),
                }
            });
        });
    }

    fn enter(&mut self, p: Profile) {
        let same = self.me.profile.as_ref().is_some_and(|o| o.profile_index == p.profile_index);
        if !same {
            self.forget_pages();
            self.me.addons.clear();
            self.me.choices.clear();
            self.me.progress.clear();
            self.me.library.clear();
        }
        self.me.profile = Some(p);
        self.inside = true;
        self.save_me();
        self.show_me();
        self.kids_sync();
        self.home_doors_shut();
        self.build_going();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_layer(0);
            ui.set_tab(0);
        }
        if same {
            self.load(HOME, false);
        }
        self.sync();
    }

    /// Brings the profile's add-ons, row order and progress. The page reloads only if they changed.
    pub fn sync(&mut self) {
        let Some(p) = self.me.profile.clone() else { return };
        self.inside = true;
        self.isles_sync();
        self.links_sync(false);
        let account = self.account.clone();
        let turn = self.epoch;
        self.rt.spawn(async move {
            let (addons, choices, progress, kept) =
                tokio::join!(account.addons(&p), account.row_choices(p.profile_index), account.progress(p.profile_index), account.library(p.profile_index));
            on_screen(move |app| {
                if app.epoch != turn || app.me.profile.as_ref().map(|x| x.profile_index) != Some(p.profile_index) {
                    return;
                }
                let failure = [addons.as_ref().err(), choices.as_ref().err(), progress.as_ref().err()].into_iter().flatten().next().cloned();
                if failure == Some(Trouble::SignedOut) {
                    app.signed_out(true);
                    return;
                }
                let mut changed = false;
                if let Ok(a) = addons {
                    changed |= app.me.addons != a;
                    app.me.addons = a;
                }
                if let Ok(c) = choices {
                    changed |= app.me.choices != c;
                    app.me.choices = c;
                }
                if let Ok(k) = kept {
                    app.me.library = library::joined(k, std::mem::take(&mut app.me.library));
                    app.show_library();
                    app.send_library();
                }
                if let Ok(p) = progress {
                    app.me.progress = watching::joined(p, std::mem::take(&mut app.me.progress));
                    app.build_going();
                }
                app.save_me();
                if changed {
                    app.renew_pages();
                } else {
                    app.load(HOME, false);
                }
                if let Some(t) = failure {
                    app.toast(&says(&t));
                }
            });
        });
    }

    fn sign_out(&mut self) {
        let account = self.account.clone();
        self.rt.spawn(async move {
            account.sign_out().await;
            on_screen(|app| app.signed_out(false));
        });
    }

    fn signed_out(&mut self, by_server: bool) {
        self.forget_pages();
        self.me = Me::default();
        self.inside = false;
        self.people.list.clear();
        self.people.cards.set_vec(vec![]);
        self.people.going.clear();
        self.people.going_cards.set_vec(vec![]);
        self.save_me();
        self.show_me();
        self.load(HOME, true);
        self.show_sign_in();
        if by_server {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_sign_error(says(&Trouble::SignedOut).into());
            }
        }
    }

    pub fn build_going(&mut self) {
        let recent = watching::recent(&self.me.progress, CONTINUE_LIMIT);
        if recent.is_empty() {
            self.people.going.clear();
            self.people.going_cards.set_vec(vec![]);
            self.scene_tell();
            return;
        }
        let (net, disk, addons, turn) = (self.net.clone(), self.pages_disk.clone(), self.manifests.clone(), self.epoch);
        self.rt.spawn(async move {
            let asked: Vec<_> = recent
                .into_iter()
                .map(|p| {
                    let (net, disk, addons) = (net.clone(), disk.clone(), addons.clone());
                    tokio::spawn(async move {
                        let d = details::fetch(&net, &disk, &addons, &p.content_type, &p.content_id, DETAILS_AGE).await.ok()?;
                        watching::card(&p, &d, &details::today())
                    })
                })
                .collect();
            let mut out = Vec::new();
            for a in asked {
                if let Ok(Some(c)) = a.await {
                    out.push(c);
                }
            }
            on_screen(move |app| {
                if app.epoch == turn && app.people.going != out {
                    app.people.going_cards.set_vec(out.iter().map(going_card).collect::<Vec<_>>());
                    app.people.going = out;
                }
                if app.epoch == turn {
                    app.own_rows();
                    app.soon_followed();
                    app.scene_tell();
                }
            });
        });
    }

    fn need_going(&mut self, at: usize) {
        let Some(c) = self.people.going.get(at).cloned() else { return };
        if self.people.going_cards.row_data(at).is_none_or(|c| c.state != 0) {
            return;
        }
        let (w, h) = self.wide_size();
        self.ask_picture(c.picture.clone().into_iter().collect(), w, h, 0.0, move |app, p| {
            if let (Some(p), true, Some(mut card)) = (p, app.people.going.get(at) == Some(&c), app.people.going_cards.row_data(at)) {
                card.picture = p;
                card.state = 1;
                app.people.going_cards.set_row_data(at, card);
            }
        });
    }

    fn open_going(&mut self, at: usize) {
        if let Some(t) = self.going_title(at) {
            self.open_title(t);
        }
    }

    pub fn going_title(&self, at: usize) -> Option<Title> {
        let c = self.people.going.get(at)?.clone();
        Some(Title { id: c.id, kind: c.kind, name: c.name, background: c.picture, ..Default::default() })
    }
}

fn going_card(c: &Continue) -> crate::Wide {
    let tag = c.place.map(|(s, e)| format!("م{s} · ح{e}")).unwrap_or_default();
    let side = match c.minutes_left {
        _ if c.next => "الحلقة التالية".to_string(),
        Some(m) => format!("يتبقى {m} د"),
        None => String::new(),
    };
    let mut w = wide(tag, side, &c.name, String::new());
    w.fraction = c.fraction;
    w
}
