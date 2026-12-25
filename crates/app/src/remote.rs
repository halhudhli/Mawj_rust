//! The remote of a television, and the arrows of a keyboard: a ring of light that goes from one thing that can
//! be pressed to the next. It knows no page by name. It looks at what stands on the screen, so that every
//! page can be reached, those of tomorrow too.

use crate::{tablet, MainWindow};
use i_slint_core::item_tree::{ItemRc, ItemWeak, ParentItemTraversalMode};
use i_slint_core::items::{BasicBorderRectangle, BorderRectangle, Clip, Flickable, Opacity, PropertyAnimation, TextInput, TouchArea};
use i_slint_core::lengths::{LogicalLength, LogicalPoint, LogicalRect, LogicalSize, LogicalVector};
use i_slint_core::window::WindowInner;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Timer, TimerMode, Weak};
use std::cell::RefCell;
use std::time::{Duration, Instant};

pub const UP: i32 = 1;
pub const DOWN: i32 = 2;
pub const LEFT: i32 = 3;
pub const RIGHT: i32 = 4;
pub const OK: i32 = 5;

const PLAYER: i32 = 5;
const RAIL: f32 = 76.0;

/// Something that can be pressed.
#[derive(Clone)]
struct Spot {
    item: ItemRc,
    at: LogicalRect,
    /// What holds it and can be moved, the outer first, with where each stands.
    holders: Vec<(ItemRc, LogicalRect)>,
}

/// Something that would take the press in its place.
struct Cover {
    at: LogicalRect,
    holders: usize,
    order: usize,
}

#[derive(Default)]
struct Look {
    spots: Vec<(usize, Spot)>,
    covers: Vec<Cover>,
    order: usize,
    window: LogicalSize,
    film: bool,
}

#[derive(Default)]
struct Remote {
    ui: Weak<MainWindow>,
    on: bool,
    at: Option<ItemWeak>,
    /// Where it has been, so that going back from a page finds the same poster.
    before: Vec<ItemWeak>,
    pressed: Option<LogicalPosition>,
    used: Option<Instant>,
    follow: Timer,
    beat: u32,
    /// Where the ring was last, and on which page: a row that is written anew has the same things in the same places.
    last: Option<(i32, LogicalRect)>,
    /// Until when the ring is on its way, and must not be hurried.
    glides: Option<Instant>,
    /// Where the thumb left it on each page. Rows are written anew while a title is open, and the poster with them.
    left: std::collections::HashMap<(i32, i32), LogicalRect>,
    /// Pages on their way, and where they will come to rest.
    going: Vec<(ItemWeak, bool, f32)>,
    /// Whether a key has been used on this page at all.
    moved: bool,
    television: bool,
}

thread_local! {
    static REMOTE: RefCell<Remote> = RefCell::default();
}

pub fn wire(ui: &MainWindow) {
    let television = tablet::television();
    ui.set_television(television);
    REMOTE.with(|r| {
        let mut r = r.borrow_mut();
        r.ui = ui.as_weak();
        r.television = television;
    });
    // Asked again once the key has been dealt with: a press made inside of one would go astray.
    ui.on_remote_key(|key, down| Timer::single_shot(Duration::ZERO, move || if down { press(key) } else { lift() }));
    if television {
        Timer::single_shot(Duration::from_millis(1500), wake);
    }
}

/// The light is on, somewhere sensible.
fn wake() {
    REMOTE.with(|r| {
        let mut r = r.borrow_mut();
        r.used = Some(Instant::now());
        if !r.on {
            r.on = true;
            r.follow.start(TimerMode::Repeated, Duration::from_millis(33), follow);
        }
    });
    follow();
}

fn look(ui: &MainWindow) -> Look {
    let inner = WindowInner::from_pub(ui.window());
    inner.ensure_tree_instantiated();
    let scale = ui.window().scale_factor();
    let size = ui.window().size().to_logical(scale);
    let mut l = Look { window: LogicalSize::new(size.width, size.height), film: ui.get_layer() == PLAYER, ..Default::default() };
    if let Some(tree) = inner.try_component() {
        let all = LogicalRect::from_size(l.window);
        walk(&ItemRc::new_root(tree), LogicalVector::zero(), all, &mut Vec::new(), &mut l);
    }
    l
}

fn walk(item: &ItemRc, from: LogicalVector, clip: LogicalRect, holders: &mut Vec<(ItemRc, LogicalRect)>, l: &mut Look) {
    let own = item.geometry();
    let at = own.translate(from);
    l.order += 1;
    if item.downcast::<Opacity>().is_some_and(|o| o.as_pin_ref().opacity() < 0.05) {
        return;
    }
    let (mut clip, mut held) = (clip, false);
    if let Some(c) = item.downcast::<Clip>() {
        let c = c.as_pin_ref();
        if c.clip() {
            if c.is_visibility_clip() {
                return;
            }
            let Some(cut) = clip.intersection(&at) else { return };
            clip = cut;
        }
    } else if item.downcast::<Flickable>().is_some() {
        // What is out of sight in here can be brought into it.
        let Some(seen) = clip.intersection(&at) else { return };
        holders.push((item.clone(), seen));
        clip = LogicalRect::new(LogicalPoint::new(-1e6, -1e6), LogicalSize::new(2e6, 2e6));
        held = true;
    }
    let touch = item.downcast::<TouchArea>();
    let text = item.downcast::<TextInput>().is_some_and(|t| t.as_pin_ref().enabled());
    if touch.as_ref().is_some_and(|t| t.as_pin_ref().enabled()) || text {
        if let Some(at) = clip.intersection(&at) {
            let seen = seen(&at, holders);
            if let Some(seen) = seen {
                l.covers.push(Cover { at: seen, holders: holders.len(), order: l.order });
            }
            let answers = text || touch.is_some_and(|t| {
                let t = t.as_pin_ref();
                let t = t.get_ref();
                // What is only dragged is nothing for a remote, but for the time line of a film.
                t.clicked.has_handler() || l.film && t.moved.has_handler()
            });
            let wide = at.width() > l.window.width * 0.55 && at.height() > l.window.height * 0.5;
            if answers && !wide && at.width() > 12.0 && at.height() > 12.0 {
                l.spots.push((l.order, Spot { item: item.clone(), at, holders: holders.clone() }));
            }
        }
    }
    let from = at.origin.to_vector();
    let mut next = item.first_child();
    while let Some(child) = next {
        walk(&child, from, clip, holders, l);
        next = child.next_sibling();
    }
    if held {
        holders.pop();
    }
}

/// The part of it that is in sight.
fn seen(at: &LogicalRect, holders: &[(ItemRc, LogicalRect)]) -> Option<LogicalRect> {
    holders.iter().try_fold(*at, |a, h| a.intersection(&h.1))
}

impl Spot {
    fn in_sight(&self) -> bool {
        seen(&self.at, &self.holders).is_some_and(|s| s.contains(self.at.center()))
    }

    /// Out of sight, but inside something that the one we are at is inside of too.
    fn within_reach_of(&self, a: &Spot, key: i32) -> bool {
        let c = self.at.center();
        self.holders.iter().all(|(h, seen)| {
            let across = c.x < seen.min_x() || c.x > seen.max_x();
            let along = c.y < seen.min_y() || c.y > seen.max_y();
            let ways = !across && !along || across && !along && (key == LEFT || key == RIGHT) || along && !across && (key == UP || key == DOWN);
            ways && (!across && !along || a.holders.iter().any(|o| o.0 == *h))
        })
    }
}

/// Those that a finger could press, or could after moving what holds them.
fn open_spots(l: Look) -> Vec<Spot> {
    let covered = |order: usize, s: &Spot| {
        let point = match seen(&s.at, &s.holders) {
            Some(p) if p.contains(s.at.center()) => s.at.center(),
            // Out of sight: what holds it has to be free.
            _ => match s.holders.first() {
                Some(h) => return l.covers.iter().any(|c| c.order > order && c.holders == 0 && c.at.contains(h.1.center()) && c.at.area() > h.1.area() * 0.5),
                None => return true,
            },
        };
        l.covers.iter().any(|c| c.order > order && c.at.contains(point))
    };
    let free: Vec<Spot> = l.spots.iter().filter(|(o, s)| !covered(*o, s)).map(|(_, s)| s.clone()).collect();
    // A wide floor with many things standing on it is not one of them.
    let floor = |s: &Spot| free.iter().filter(|o| o.item != s.item && s.at.contains_rect(&o.at)).count() > 2;
    free.iter().filter(|s| !floor(s)).cloned().collect()
}

/// How far it is that way; the nearest is the least. None where it is not that way at all.
fn far(a: &LogicalRect, b: &LogicalRect, key: i32) -> Option<f32> {
    // Everything is looked at as if the way were to the right.
    let turn = |r: &LogicalRect| match key {
        RIGHT => (r.min_x(), r.max_x(), r.min_y(), r.max_y()),
        LEFT => (-r.max_x(), -r.min_x(), r.min_y(), r.max_y()),
        DOWN => (r.min_y(), r.max_y(), r.min_x(), r.max_x()),
        _ => (-r.max_y(), -r.min_y(), r.min_x(), r.max_x()),
    };
    let (a, b) = (turn(a), turn(b));
    let (mid, other) = ((a.0 + a.1) / 2.0, (b.0 + b.1) / 2.0);
    if other <= mid + 2.0 || b.1 <= a.1 + 1.0 && b.0 <= a.0 + 1.0 {
        return None;
    }
    let ahead = (b.0 - a.1).max(0.0);
    // One that begins beside us and not before us lies on the way only when it stands clear of us.
    let overlaps = b.0 < a.1 - 4.0;
    let aside = (b.2 - a.3).max(a.2 - b.3).max(0.0);
    if overlaps && aside > 0.0 {
        return None;
    }
    let level = key == LEFT || key == RIGHT;
    // Lines begin at the right: what begins where this begins is below it.
    let lean = if level { ((b.2 + b.3) - (a.2 + a.3)).abs() / 2.0 } else { (b.3 - a.3).abs() };
    Some(if level { ahead + aside * 4.0 + lean * 0.3 + if aside > 0.0 { 160.0 } else { 0.0 } } else { ahead + aside * 0.45 + lean * 0.05 })
}

fn where_now(r: &Remote, spots: &[Spot]) -> Option<Spot> {
    let item = r.at.as_ref()?.upgrade()?;
    spots.iter().find(|s| s.item == item).cloned()
}

/// What stands where the ring was: the same thing, written anew.
fn same_place(r: &Remote, spots: &[Spot], ui: &MainWindow) -> Option<Spot> {
    let (_, last) = r.last.filter(|l| l.0 == ui.get_layer() && r.moved)?;
    spots.iter().find(|s| stands(s, &last)).cloned()
}

fn stands(s: &Spot, there: &LogicalRect) -> bool {
    (s.at.center() - there.center()).length() < 10.0 && (s.at.width() - there.width()).abs() < 4.0 && (s.at.height() - there.height()).abs() < 4.0
}

/// Where to begin on a page that was not here before.
fn first(r: &Remote, spots: &[Spot], ui: &MainWindow) -> Option<Spot> {
    let width = ui.window().size().to_logical(ui.window().scale_factor()).width;
    let here = |s: &&Spot| s.in_sight();
    let rail = |s: &Spot| s.at.min_x() >= width - RAIL - 1.0;
    if ui.get_layer() == PLAYER && ui.get_film_panel() == 0 && !ui.get_mate_over() {
        let size = ui.window().size().to_logical(ui.window().scale_factor());
        let mid = LogicalPoint::new(size.width / 2.0, size.height / 2.0);
        return spots.iter().filter(here).min_by(|a, b| (a.at.center() - mid).length().total_cmp(&(b.at.center() - mid).length())).cloned();
    }
    if let Some(s) = r.left.get(&(ui.get_layer(), ui.get_tab())).and_then(|there| spots.iter().find(|s| stands(s, there) && !rail(s) && s.in_sight())) {
        return Some(s.clone());
    }
    // Back to where it was, when that can be seen again.
    for old in r.before.iter().rev() {
        let Some(item) = old.upgrade() else { continue };
        if let Some(s) = spots.iter().find(|s| s.item == item && !rail(s) && s.in_sight()) {
            return Some(s.clone());
        }
    }
    // Otherwise the uppermost that is more than a sign, and of those the one at the right.
    // What floats over a page is not where it begins.
    let held = spots.iter().any(|s| s.in_sight() && !s.holders.is_empty() && s.at.width() >= 84.0);
    let content = || spots.iter().filter(here).filter(|s| !rail(s) && (!held || !s.holders.is_empty()));
    let big = || content().filter(|s| s.at.width() >= 84.0);
    let top = big().map(|s| s.at.min_y()).min_by(f32::total_cmp);
    match top {
        Some(top) => big().filter(|s| s.at.min_y() < top + 40.0).max_by(|a, b| a.at.max_x().total_cmp(&b.at.max_x())).cloned(),
        None => content().next().or_else(|| spots.iter().find(here)).cloned(),
    }
}

impl Remote {
    fn go(&mut self, s: &Spot) {
        let new = s.item.downgrade();
        if self.at.as_ref().and_then(|a| a.upgrade()).as_ref() != Some(&s.item) {
            if let Some(old) = self.at.replace(new) {
                self.before.retain(|o| *o != old && o.upgrade().is_some());
                self.before.push(old);
                if self.before.len() > 24 {
                    self.before.remove(0);
                }
            }
        }
    }
}

/// Moves what holds it until it stands well inside. Gives how far it goes with that.
fn bring(s: &Spot) -> LogicalVector {
    let mut at = s.at;
    for (h, seen) in s.holders.iter().rev() {
        let Some(f) = h.downcast::<Flickable>() else { continue };
        let f = f.as_pin_ref();
        let size = h.geometry().size;
        let step = |lo: f32, hi: f32, from: f32, to: f32, keep: f32| {
            let keep = keep.min(((to - from) - (hi - lo)).max(0.0) / 2.0);
            if lo < from + keep { from + keep - lo } else if hi > to - keep { to - keep - hi } else { 0.0 }
        };
        let (dx, dy) = (step(at.min_x(), at.max_x(), seen.min_x(), seen.max_x(), 70.0), step(at.min_y(), at.max_y(), seen.min_y(), seen.max_y(), 130.0));
        let to = |now: LogicalLength, by: f32, content: LogicalLength, view: f32| (now.get() + by).max(view - content.get()).min(0.0);
        let smooth = PropertyAnimation { duration: 200, easing: i_slint_core::animations::EasingCurve::CubicBezier([0.2, 0.8, 0.3, 1.0]), ..Default::default() };
        if dx.abs() > 1.0 && f.content_width().get() > size.width + 1.0 {
            let x = to(f.content_x(), dx, f.content_width(), size.width);
            at = at.translate(LogicalVector::new(x - f.content_x().get(), 0.0));
            Flickable::FIELD_OFFSETS.content_x().apply_pin(f).set_animated_value(LogicalLength::new(x), smooth.clone());
            REMOTE.with(|r| r.borrow_mut().going.push((h.downgrade(), false, x)));
        }
        if dy.abs() > 1.0 && f.content_height().get() > size.height + 1.0 {
            let y = to(f.content_y(), dy, f.content_height(), size.height);
            at = at.translate(LogicalVector::new(0.0, y - f.content_y().get()));
            Flickable::FIELD_OFFSETS.content_y().apply_pin(f).set_animated_value(LogicalLength::new(y), smooth);
            REMOTE.with(|r| r.borrow_mut().going.push((h.downgrade(), true, y)));
        }
    }
    at.origin - s.at.origin
}

/// The ring goes at once to where the thing will be, while the page still moves.
fn glide(ui: &MainWindow, s: &Spot, by: LogicalVector) {
    draw(ui, &s.item, by);
    ui.set_ring_round(round(&s.item));
    REMOTE.with(|r| r.borrow_mut().glides = Some(Instant::now() + Duration::from_millis(260)));
}

/// Something to type in is ringed with the box it lies in.
fn body(item: &ItemRc) -> ItemRc {
    let mut up = item.clone();
    for _ in 0..if item.downcast::<TextInput>().is_some() { 5 } else { 0 } {
        let Some(p) = up.parent_item(ParentItemTraversalMode::StopAtPopups) else { break };
        let (a, b) = (item.geometry().size, p.geometry().size);
        if b.width > a.width + 170.0 || b.height > 80.0 {
            break;
        }
        if p.downcast::<BorderRectangle>().is_some() || p.downcast::<BasicBorderRectangle>().is_some() {
            return p;
        }
        up = p;
    }
    item.clone()
}

fn draw(ui: &MainWindow, item: &ItemRc, by: LogicalVector) {
    let item = &body(item);
    let own = item.geometry();
    let at = LogicalRect::new(item.map_to_window(own.origin) + by, own.size);
    // At the edge of the screen it stays whole.
    let size = ui.window().size().to_logical(ui.window().scale_factor());
    let whole = LogicalRect::new(LogicalPoint::new(8.0, 8.0), LogicalSize::new(size.width - 16.0, size.height - 16.0));
    let at = at.intersection(&whole).filter(|_| at.min_x() < 8.0 && at.min_x() > -20.0 || at.max_x() > size.width - 8.0 && at.max_x() < size.width + 20.0).unwrap_or(at);
    ui.set_ring_x(at.min_x());
    ui.set_ring_y(at.min_y());
    ui.set_ring_width(at.width());
    ui.set_ring_height(at.height());
    ui.set_ring_on(true);
    REMOTE.with(|r| r.borrow_mut().last = Some((ui.get_layer(), at)));
}

/// Nothing more to press that way, but maybe more to read.
fn read_on(spots: &[Spot], now: &Spot, key: i32) {
    if key != UP && key != DOWN {
        return;
    }
    let tall = |s: &Spot| {
        s.holders.iter().rev().find_map(|(h, _)| {
            let f = h.downcast::<Flickable>()?;
            (f.as_pin_ref().content_height().get() > h.geometry().height() + 2.0).then(|| h.clone())
        })
    };
    let Some(h) = tall(now).or_else(|| spots.iter().filter(|s| s.in_sight()).find_map(tall)) else { return };
    let Some(f) = h.downcast::<Flickable>() else { return };
    let (f, view) = (f.as_pin_ref(), h.geometry().height());
    let y = (f.content_y().get() + if key == DOWN { -0.5 } else { 0.5 } * view).max(view - f.content_height().get()).min(0.0);
    Flickable::FIELD_OFFSETS.content_y().apply_pin(f).set_animated_value(LogicalLength::new(y), PropertyAnimation { duration: 240, ..Default::default() });
    REMOTE.with(|r| {
        let mut r = r.borrow_mut();
        r.going.push((h.downgrade(), true, y));
        r.glides = Some(Instant::now() + Duration::from_millis(100));
    });
}

/// A quick thumb does not wait for the page: what still moves is put where it was going.
fn settle() {
    let (going, late) = REMOTE.with(|r| {
        let mut r = r.borrow_mut();
        (std::mem::take(&mut r.going), r.used.is_none_or(|u| u.elapsed() > Duration::from_millis(400)))
    });
    for (h, tall, to) in going.into_iter().filter(|_| !late) {
        let Some(f) = h.upgrade().and_then(|h| h.downcast::<Flickable>()) else { continue };
        let f = f.as_pin_ref();
        if tall { f.content_y.set(LogicalLength::new(to)) } else { f.content_x.set(LogicalLength::new(to)) }
    }
}

fn press(key: i32) {
    let Some(ui) = REMOTE.with(|r| r.borrow().ui.upgrade()) else { return };
    settle();
    let film = ui.get_layer() == PLAYER && !ui.get_mate_over();
    let lit = REMOTE.with(|r| {
        let mut r = r.borrow_mut();
        r.moved = true;
        r.on
    });
    wake();
    // While the film has the whole screen the keys speak to it.
    if film && ui.invoke_film_remote(key) {
        return;
    }
    let spots = open_spots(look(&ui));
    let now = REMOTE.with(|r| where_now(&r.borrow(), &spots));
    let Some(now) = now.filter(|_| lit) else {
        // The first key only shows where we are.
        let to = REMOTE.with(|r| {
            let r = r.borrow();
            where_now(&r, &spots).or_else(|| same_place(&r, &spots, &ui)).or_else(|| first(&r, &spots, &ui))
        });
        if let Some(s) = to {
            REMOTE.with(|r| r.borrow_mut().go(&s));
            glide(&ui, &s, bring(&s));
        }
        return;
    };
    let page_now = (ui.get_layer(), ui.get_tab());
    REMOTE.with(|r| r.borrow_mut().left.insert(page_now, now.at));
    if film && now.at.height() < 60.0 && now.at.width() > 300.0 && ui.get_film_panel() == 0 && (key == LEFT || key == RIGHT || key == OK) {
        // On the time line the arrows move the film itself.
        return if key == OK { ui.invoke_film_toggle() } else { ui.invoke_film_skip_by(if key == LEFT { -1 } else { 1 } * ui.get_film_skip()) };
    }
    if key == OK {
        let c = seen(&now.at, &now.holders).unwrap_or(now.at).center();
        let position = LogicalPosition::new(c.x, c.y);
        REMOTE.with(|r| r.borrow_mut().pressed = Some(position));
        ui.window().dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
        return;
    }
    // On a page that is taller than the screen, up and down stay on it while there is more of it that way.
    let page = (key == UP || key == DOWN).then(|| now.holders.iter().find_map(|(h, seen)| {
        let f = h.downcast::<Flickable>()?;
        let (y, all, view) = (f.as_pin_ref().content_y().get(), f.as_pin_ref().content_height().get(), h.geometry().height());
        (all > view + 2.0).then(|| (h.clone(), seen.height(), if key == DOWN { y > view - all + 2.0 } else { y < -2.0 }))
    })).flatten();
    let there = |s: &Spot| match &page {
        Some((h, _, true)) => s.holders.iter().any(|o| o.0 == *h),
        _ => true,
    };
    let edge = ui.window().size().to_logical(ui.window().scale_factor()).width - RAIL - 1.0;
    let beside = |s: &Spot| ui.get_layer() == 0 && s.holders.is_empty() && s.at.min_x() >= edge;
    let rail = beside(&now);
    let level = |s: &Spot| s.at.max_x().min(now.at.max_x()) > s.at.min_x().max(now.at.min_x());
    let to = spots
        .iter()
        .filter(|s| there(s) && s.item != now.item && (key == LEFT || key == RIGHT || rail == beside(s)) && (s.in_sight() || s.within_reach_of(&now, key)))
        .filter_map(|s| {
            let far = far(&now.at, &s.at, key)?;
            // A row is gone through to its end before it is left.
            let row = (key == LEFT || key == RIGHT) && !now.holders.is_empty() && s.holders.len() == now.holders.len() && s.holders.last().map(|h| &h.0) == now.holders.last().map(|h| &h.0);
            // On the way down a small sign beside a heading is passed by; on the way up it is met.
            let sign = key == DOWN && s.at.width() < 54.0 && s.at.height() < 54.0 && now.at.width() > 60.0;
            // What floats over a page, or stands beside it, is not above or below what is on it.
            let apart = (key == UP || key == DOWN) && !level(s) && (s.holders.is_empty() || rail);
            let far = if apart { far + 500.0 } else { far };
            Some((if row { far * 0.5 } else if sign { far + 100.0 } else { far }, s))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        // What lies further than a screen away is read towards, not jumped to.
        .filter(|(_, s)| page.as_ref().is_none_or(|p| !p.2 || (s.at.min_y() - now.at.max_y()).max(now.at.min_y() - s.at.max_y()) < p.1 * 0.9));
    match to {
        Some((_, s)) => {
            REMOTE.with(|r| r.borrow_mut().go(s));
            let by = bring(s);
            REMOTE.with(|r| r.borrow_mut().left.insert(page_now, s.at.translate(by)));
            glide(&ui, s, by);
        }
        None => read_on(&spots, &now, key),
    }
}

fn lift() {
    let (ui, at) = REMOTE.with(|r| {
        let mut r = r.borrow_mut();
        (r.ui.upgrade(), r.pressed.take())
    });
    if let (Some(ui), Some(position)) = (ui, at) {
        ui.window().dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
        ui.window().dispatch_event(WindowEvent::PointerExited);
        REMOTE.with(|r| r.borrow_mut().beat = 0);
    }
}

/// The roundness of what the ring goes around.
fn round(item: &ItemRc) -> f32 {
    let item = &body(item);
    let at = item.geometry();
    let of = |i: &ItemRc| {
        if let Some(b) = i.downcast::<BorderRectangle>() {
            return Some(b.as_pin_ref().border_radius().get());
        }
        i.downcast::<BasicBorderRectangle>().map(|b| b.as_pin_ref().border_radius().get())
    };
    let same = |i: &ItemRc| (i.geometry().width() - at.width()).abs() < 6.0 && (i.geometry().height() - at.height()).abs() < 6.0;
    if let Some(r) = of(item).filter(|r| *r > 0.0) {
        return r;
    }
    let mut up = item.parent_item(ParentItemTraversalMode::StopAtPopups);
    for _ in 0..4 {
        let Some(p) = up else { break };
        if !same(&p) {
            break;
        }
        if let Some(r) = of(&p).filter(|r| *r > 0.0) {
            return r;
        }
        up = p.parent_item(ParentItemTraversalMode::StopAtPopups);
    }
    (at.height() / 2.0).min(16.0)
}

fn follow() {
    let Some(ui) = REMOTE.with(|r| r.borrow().ui.upgrade()) else { return };
    let (on, look_again) = REMOTE.with(|r| {
        let mut r = r.borrow_mut();
        r.beat = r.beat.wrapping_add(1);
        // With a finger at hand the light goes out by itself.
        if r.on && !r.television && r.used.is_some_and(|u| u.elapsed() > Duration::from_secs(9)) {
            r.on = false;
            r.follow.stop();
        }
        if r.on && r.glides.is_some_and(|g| g > Instant::now()) {
            return (true, None);
        }
        (r.on, Some(r.beat % 9 == 1))
    });
    if !on {
        return ui.set_ring_on(false);
    }
    let Some(look_again) = look_again else { return };
    if look_again {
        let spots = open_spots(look(&ui));
        REMOTE.with(|r| {
            let mut r = r.borrow_mut();
            // A page still filling itself has better places to begin than the first that came.
            if !r.moved {
                r.at = None;
            }
            if where_now(&r, &spots).is_none() {
                let again = same_place(&r, &spots, &ui);
                r.moved = again.is_some();
                match again.or_else(|| first(&r, &spots, &ui)) {
                    Some(s) => r.go(&s),
                    None => {
                        if let Some(old) = r.at.take() {
                            r.before.push(old);
                        }
                    }
                }
            }
        });
    }
    let Some(item) = REMOTE.with(|r| r.borrow().at.as_ref().and_then(|a| a.upgrade())) else { return ui.set_ring_on(false) };
    if look_again || !ui.get_ring_on() {
        ui.set_ring_round(round(&item));
    }
    draw(&ui, &item, LogicalVector::zero());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f32, y: f32, w: f32, h: f32) -> LogicalRect {
        LogicalRect::new(LogicalPoint::new(x, y), LogicalSize::new(w, h))
    }

    #[test]
    fn the_nearest_that_way() {
        let here = r(500.0, 300.0, 100.0, 150.0);
        let near = |key, all: &[LogicalRect]| all.iter().enumerate().filter_map(|(i, b)| Some((far(&here, b, key)?, i))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|b| b.1);
        // Its neighbour before one that is nearer but in the row below.
        assert_eq!(near(LEFT, &[r(280.0, 300.0, 100.0, 150.0), r(420.0, 480.0, 70.0, 150.0)]), Some(0));
        // The next row, even where nothing in it lies straight below.
        assert_eq!(near(DOWN, &[r(480.0, 800.0, 100.0, 150.0), r(900.0, 480.0, 100.0, 40.0)]), Some(1));
        assert_eq!(near(UP, &[r(480.0, 800.0, 100.0, 150.0)]), None);
        assert_eq!(near(RIGHT, &[r(1200.0, 100.0, 48.0, 48.0), r(1200.0, 340.0, 48.0, 48.0)]), Some(1));
    }
}
