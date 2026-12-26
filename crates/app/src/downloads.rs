//! «التنزيلات». The tablet's own download service does the work, so it goes on with the app closed
//! and shows its progress among the notifications; here is only what was asked for and what it became.

use crate::cinema::Request;
use crate::{later, on_screen, tablet, App, DownLine};
use mawj_core::cache::{name_for, write_whole};
use mawj_core::model::Title;
use mawj_core::streams::{self, Stream};
use mawj_core::subtitles;
use serde::{Deserialize, Serialize};
use slint::{ModelRc, Timer, TimerMode, VecModel};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum State {
    #[default]
    Waiting,
    Running,
    Paused,
    Done,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Download {
    /// The number the tablet's service knows it by.
    pub id: i64,
    pub title: Title,
    pub place: Option<(i32, i32)>,
    pub video_id: String,
    pub name: String,
    pub file: String,
    pub about: String,
    pub quality: u32,
    pub state: State,
    pub got: i64,
    pub size: i64,
    pub subtitle: Option<PathBuf>,
    #[serde(skip)]
    pub misses: u32,
}

#[derive(Default)]
pub struct Downloads {
    pub all: Vec<Download>,
    clock: Timer,
}

pub fn load(dir: &Path) -> Vec<Download> {
    std::fs::read(dir.join("downloads.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn wire(ui: &crate::MainWindow, app: &mut App) {
    app.downloads.all = load(&app.dir);
    ui.on_download_source(|id| later(move |app| app.download_source(id)));
    ui.on_play_download(|i| later(move |app| app.play_download(i as usize)));
    ui.on_drop_download(|i| later(move |app| app.drop_download(i as usize)));
    app.watch_downloads();
}

fn label(d: &Download) -> String {
    let size = |n: i64| streams::size_label(n.max(0) as u64);
    match d.state {
        State::Waiting => "في الانتظار".into(),
        State::Running if d.size > 0 => format!("{}%  ·  {} من {}", d.got * 100 / d.size, size(d.got), size(d.size)),
        State::Running => format!("نُزّل {}", size(d.got)),
        State::Paused => "متوقف إلى أن يعود الاتصال".into(),
        State::Done => format!("جاهز  ·  {}", size(d.size.max(d.got))),
        State::Failed => "تعذّر التنزيل".into(),
    }
}

impl App {
    fn save_downloads(&self) {
        let (path, all) = (self.dir.join("downloads.json"), self.downloads.all.clone());
        self.rt.spawn_blocking(move || write_whole(&path, &serde_json::to_vec(&all).unwrap_or_default()));
    }

    pub fn show_downloads(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let lines: Vec<DownLine> = self
            .downloads
            .all
            .iter()
            .map(|d| DownLine {
                name: d.title.name.as_str().into(),
                sub: [d.place.map(|(s, e)| format!("الموسم {s}  ·  الحلقة {e}")).unwrap_or_default(), d.about.clone()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("  ·  ").into(),
                state: label(d).into(),
                fraction: if d.state == State::Done { 1.0 } else if d.size > 0 { d.got as f32 / d.size as f32 } else { 0.0 },
                ready: d.state == State::Done,
                failed: d.state == State::Failed,
            })
            .collect();
        ui.set_downloads(ModelRc::new(VecModel::from(lines)));
    }

    fn download_source(&mut self, id: i32) {
        let (Some(s), Some(r)) = (self.stream(id), self.cinema.request.clone()) else { return };
        if s.torrent.is_some() {
            return self.toast("التورنت يُشاهد مباشرة، ولا يُنزَّل في هذه النسخة");
        }
        let Some(url) = s.url.clone().filter(|u| u.starts_with("http")) else { return self.toast("هذا المصدر لا يُنزَّل") };
        let path = url.split(['?', '#']).next().unwrap_or("").to_lowercase();
        if path.ends_with(".m3u8") || path.ends_with(".mpd") {
            return self.toast("هذا المصدر بث متقطّع لا يُنزَّل. يُختار مصدر آخر.");
        }
        if self.downloads.all.iter().any(|d| d.video_id == r.id && d.state != State::Failed) {
            return self.toast("موجود في التنزيلات");
        }
        let end = ["mkv", "mp4", "avi", "webm", "ts", "m4v", "mov"].into_iter().find(|e| path.ends_with(&format!(".{e}"))).unwrap_or("mkv");
        let file = format!("{}.{end}", name_for(&format!("{}{url}", r.id)));
        let shown = match r.place {
            Some((s, e)) => format!("{} — م{s} ح{e}", r.title.name),
            None => r.title.name.clone(),
        };
        let Some(id) = tablet::download(&url, &s.headers, &file, &shown, self.settings.wifi_only) else {
            return self.toast("تعذّر بدء التنزيل");
        };
        self.downloads.all.retain(|d| d.video_id != r.id);
        self.downloads.all.insert(
            0,
            Download { id, title: r.title.clone(), place: r.place, video_id: r.id.clone(), name: r.name.clone(), file, about: s.quality_label(), quality: s.quality, size: s.size.unwrap_or(0) as i64, ..Default::default() },
        );
        self.save_downloads();
        self.show_downloads();
        self.watch_downloads();
        self.toast("بدأ التنزيل، ويظهر في المكتبة");
        // A subtitle now, because add-ons cannot be asked where there is no network.
        let (net, addons, dir) = (self.net.clone(), self.manifests.clone(), self.dir.join("kept-subtitles"));
        self.rt.spawn(async move {
            let found = subtitles::find(&net, &addons, &r.title.kind, &r.id).await;
            for f in found.iter().filter(|f| f.language == "ar").take(3) {
                if let Ok(path) = subtitles::fetch(&net, &dir, f, "").await {
                    return on_screen(move |app| {
                        if let Some(d) = app.downloads.all.iter_mut().find(|d| d.video_id == r.id) {
                            d.subtitle = Some(path);
                        }
                        app.save_downloads();
                    });
                }
            }
        });
    }

    /// Asks the service how things stand, as long as something is still on its way.
    pub fn watch_downloads(&mut self) {
        let going = |d: &Download| !matches!(d.state, State::Done | State::Failed);
        if !self.downloads.all.iter().any(going) {
            return self.downloads.clock.stop();
        }
        if !self.downloads.clock.running() {
            self.downloads.clock.start(TimerMode::Repeated, Duration::from_millis(1500), || later(|app| app.watch_downloads()));
        }
        let mut finished = false;
        let before = self.downloads.all.clone();
        for d in self.downloads.all.iter_mut().filter(|d| going(d)) {
            match tablet::download_state(d.id, &d.file) {
                Some((state, got, size)) => {
                    (d.state, d.got, d.misses) = (state, got, 0);
                    if size > 0 {
                        d.size = size;
                    }
                }
                // Taken off the list from the notifications, unless the service was only busy.
                None => {
                    d.misses += 1;
                    if d.misses >= 4 {
                        d.state = State::Failed;
                    }
                }
            }
            finished |= !going(d);
        }
        if before != self.downloads.all {
            self.show_downloads();
        }
        if finished {
            self.save_downloads();
        }
    }

    fn drop_download(&mut self, i: usize) {
        if i >= self.downloads.all.len() {
            return;
        }
        let d = self.downloads.all.remove(i);
        tablet::drop_download(d.id, &d.file);
        if let Some(p) = d.subtitle {
            let _ = std::fs::remove_file(p);
        }
        self.save_downloads();
        self.show_downloads();
        self.toast("حُذف التنزيل");
    }

    fn play_download(&mut self, i: usize) {
        let Some(d) = self.downloads.all.get(i).cloned() else { return };
        if d.state != State::Done {
            return self.toast(if d.state == State::Failed { "تعذّر تنزيله. يُحذف ثم يُنزَّل من مصدر آخر." } else { "لم يكتمل التنزيل بعد" });
        }
        let Some(s) = kept_stream(&d) else { return self.toast("ملف التنزيل غير موجود") };
        if !self.kids_allow(&d.title) {
            return;
        }
        self.play_kept(Request { title: d.title, place: d.place, id: d.video_id, name: d.name }, s);
    }

    /// The downloaded copy of a film or episode, offered before any other source.
    pub fn kept_copy(&self, video_id: &str) -> Option<Stream> {
        self.downloads.all.iter().find(|d| d.video_id == video_id && d.state == State::Done).and_then(kept_stream)
    }
}

fn kept_stream(d: &Download) -> Option<Stream> {
    let path = tablet::downloads_folder()?.join(&d.file);
    path.exists().then(|| Stream {
        addon: "من التنزيلات".into(),
        name: d.about.clone(),
        about: "يعمل دون اتصال".into(),
        url: Some(path.display().to_string()),
        size: Some(d.size.max(d.got).max(0) as u64),
        quality: d.quality,
        cached: true,
        arabic: d.subtitle.is_some(),
        subtitles: d.subtitle.iter().map(|p| (format!("file://{}", p.display()), "ara".to_string())).collect(),
        ..Default::default()
    })
}
