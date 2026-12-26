//! «المشهد», what was left half-way on the tablet's own home screen: what it says is written here, the
//! system draws it, and a touch on it comes back here.

use crate::{later, tablet, with_app, App};
use mawj_core::cache::write_whole;
use mawj_core::model::Title;
use serde_json::{json, Value};
use slint::TimerMode;
use std::time::Duration;

impl App {
    /// Written again only when it says something else.
    pub fn scene_tell(&mut self) {
        // What is watched without a trace leaves none there either, and a locked profile stays closed.
        let shut = self.private_on() || self.me.profile.as_ref().is_some_and(|p| p.pin_enabled);
        let of = if shut { None } else { self.people.going.first().cloned() };
        let said = of.as_ref().map_or(json!({}), |c| {
            let place = c.place.map(|(s, e)| format!("الموسم {s} · الحلقة {e}"));
            let left = match c.minutes_left {
                _ if c.next => Some("الحلقة التالية".to_string()),
                Some(m) => Some(format!("يتبقى {m} د")),
                None => None,
            };
            let under = [place, left].into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
            json!({ "id": c.id, "kind": c.kind, "name": c.name, "part": c.fraction, "under": under })
        })
        .to_string();
        if self.touches.scene_said == said {
            return;
        }
        self.touches.scene_said = said.clone();
        let picture = of.and_then(|c| c.picture);
        let (dir, disk, net) = (self.dir.clone(), self.pictures.disk.clone(), self.net.clone());
        self.rt.spawn(async move {
            let mut bytes: Option<Vec<u8>> = picture.as_ref().and_then(|p| disk.get(p));
            if let (None, Some(p)) = (&bytes, &picture) {
                bytes = net.picture(p).await.ok();
            }
            let _ = tokio::task::spawn_blocking(move || {
                let at = dir.join("scene.img");
                match bytes {
                    Some(b) => drop(write_whole(&at, &b)),
                    None => drop(std::fs::remove_file(&at)),
                }
                if write_whole(&dir.join("scene.json"), said.as_bytes()).is_ok() {
                    log::info!("scene: shown in {}", tablet::scene_renew());
                }
            })
            .await;
        });
    }

    /// Whether the app was opened by a touch on «المشهد»; the work is opened as soon as there is a page to open it from.
    pub fn jump_look(&mut self) -> bool {
        let path = self.dir.join("jump.json");
        let Some(v) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return false };
        let _ = std::fs::remove_file(path);
        let word = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let t = Title { id: word("id"), kind: word("kind"), name: word("name"), ..Default::default() };
        if t.id.is_empty() {
            return false;
        }
        log::info!("scene: touched");
        self.touches.jump = Some(t);
        self.touches.jump_clock.start(TimerMode::Repeated, Duration::from_millis(350), || with_app(|app| app.jump_go()));
        true
    }

    fn jump_go(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        // A film that is on, a code or a page of the account comes first.
        if self.touches.jump.is_none() || ui.get_layer() == 5 {
            self.touches.jump = None;
            self.touches.jump_clock.stop();
        } else if ui.get_layer() < 2 && !self.manifests.is_empty() {
            self.touches.jump_clock.stop();
            if let Some(t) = self.touches.jump.take() {
                let t = self.people.going.iter().find(|c| c.id == t.id).map(|c| Title { background: c.picture.clone(), ..t.clone() }).unwrap_or(t);
                self.open_title(t);
            }
        }
    }
}

/// The app is in front again.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn returned() {
    later(|app| {
        app.jump_look();
    });
}
