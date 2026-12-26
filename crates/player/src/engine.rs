//! The thread that owns mpv.

use crate::gl::Shared;
use crate::mpv::{self, event, format, text, Api, Handle};
use crate::render::{OnFrame, Renderer};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Open files beyond this mean a decoder is leaking one with every picture; on some tablets the
/// system closes the app at about 32 000.
const TOO_MANY_FILES: usize = 6_000;
const TELL_EVERY: Duration = Duration::from_millis(200);

pub(crate) const AGENT: &str = "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0 Mobile Safari/537.36";

pub(crate) fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}

/// All but those with a property of their own, as mpv writes a list.
pub(crate) fn other_headers(headers: &[(String, String)]) -> String {
    let rest: Vec<String> = headers
        .iter()
        .filter(|(k, _)| !["user-agent", "referer", "range"].contains(&k.to_lowercase().as_str()))
        .map(|(k, v)| format!("{k}: {v}").replace('\\', "\\\\").replace(',', "\\,"))
        .collect();
    rest.join(",")
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub fonts: Option<PathBuf>,
    pub certificates: Option<PathBuf>,
    pub hardware: bool,
    pub cache_bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Aspect {
    #[default]
    Fit,
    Fill,
    Zoom,
}

/// How subtitles look. The defaults are the original app's.
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub size: i32,
    pub bold: bool,
    /// #AARRGGBB
    pub color: String,
    pub outline: bool,
    pub background: bool,
    pub offset: i32,
    pub font: String,
}

impl Default for Style {
    fn default() -> Self {
        Style { size: 18, bold: false, color: "#FFFFFFFF".into(), outline: true, background: false, offset: 20, font: "sans-serif".into() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrackKind {
    Audio,
    Subtitle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: i64,
    pub kind: TrackKind,
    pub title: String,
    pub language: String,
    pub codec: String,
    pub channels: i64,
    pub selected: bool,
    pub external: bool,
    pub forced: bool,
}

#[derive(Clone, Debug)]
pub enum Command {
    Load { number: u64, url: String, headers: Vec<(String, String)>, start: f64, audio: String },
    Pause(bool),
    Seek(f64),
    Speed(f64),
    Audio(i64),
    /// None turns subtitles off.
    Subtitle(Option<i64>),
    AddSubtitle { number: u64, path: PathBuf, title: String, language: String },
    Delay(f64),
    Style(Style),
    Aspect(Aspect),
    Hardware(bool),
    Picture(Picture),
    /// Sound filters in mpv's own words; empty for the sound as it is.
    Sound(String),
    /// Louder than the tablet's own maximum: 100 is untouched, 200 is twice as loud.
    Boost(i64),
    Loop(Option<f64>, Option<f64>),
    /// Saves what is on screen, with the subtitle.
    Shot(PathBuf),
    /// The same without it.
    Still(PathBuf),
    /// Pictures between the pictures, for a screen that shows so many in a second.
    Smooth(Option<f64>),
    /// The interface's drawing context came or went (it goes when the app leaves the screen).
    Attach(Option<Shared>),
    /// Lets go of the drawing context and says so: the system takes the window away right after.
    Detach(std::sync::mpsc::Sender<()>),
    Resize(u32, u32),
    /// By two fingers: 1 is the picture as it is.
    Closer(f64),
}

/// How the picture is changed. The numbers go from -50 to 50, and 0 leaves things alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
    pub gamma: i32,
    pub warmth: i32,
    pub smooth_colors: bool,
    pub sharp: bool,
    /// Where the small program that warms the colours is kept.
    pub folder: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chapter {
    pub time: f64,
    pub title: String,
}

/// What the interface shows. Times are in seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub number: u64,
    pub loaded: bool,
    pub paused: bool,
    pub busy: bool,
    pub percent: i64,
    pub ended: bool,
    pub position: f64,
    pub duration: f64,
    pub buffered: f64,
    pub speed: f64,
    pub width: i64,
    pub height: i64,
    /// Pictures in a second, as the file says.
    pub rate: f64,
    pub video: String,
    pub audio: String,
    pub decoder: String,
    pub tracks: Vec<Track>,
    pub chapters: Vec<Chapter>,
    /// The subtitle on screen now.
    pub line: String,
    pub error: Option<String>,
}

pub type OnNews = Arc<dyn Fn(Snapshot) + Send + Sync>;

struct Door {
    letters: Mutex<VecDeque<Command>>,
    /// Empty once mpv is about to be closed, so no one can wake a handle that is gone.
    handle: Mutex<Option<usize>>,
}

pub struct Player {
    door: Arc<Door>,
    quit: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    pub fn open(options: Options, on_news: OnNews, on_frame: OnFrame) -> Result<Player, String> {
        let api = mpv::api()?;
        let door = Arc::new(Door { letters: Mutex::new(VecDeque::new()), handle: Mutex::new(None) });
        let quit = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (told, ready) = std::sync::mpsc::channel();
        let (d, q) = (door.clone(), quit.clone());
        let thread = std::thread::Builder::new()
            .name("mawj-player".into())
            .spawn(move || match Desk::open(api, options, on_news, on_frame) {
                Ok(mut desk) => {
                    *d.handle.lock().unwrap_or_else(|e| e.into_inner()) = Some(desk.handle as usize);
                    let _ = told.send(Ok(()));
                    desk.work(&d, &q);
                    *d.handle.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    desk.close();
                }
                Err(e) => {
                    let _ = told.send(Err(e));
                }
            })
            .map_err(|e| e.to_string())?;
        ready.recv().map_err(|e| e.to_string())??;
        Ok(Player { door, quit, thread: Some(thread) })
    }

    pub fn send(&self, c: Command) {
        self.door.letters.lock().unwrap_or_else(|e| e.into_inner()).push_back(c);
        self.wake();
    }

    /// Returns once nothing of the player draws any more, or after a moment at most.
    pub fn detach(&self) {
        let (told, done) = std::sync::mpsc::channel();
        self.send(Command::Detach(told));
        let _ = done.recv_timeout(std::time::Duration::from_millis(1500));
    }

    fn wake(&self) {
        let slot = self.door.handle.lock().unwrap_or_else(|e| e.into_inner());
        if let (Some(h), Ok(api)) = (*slot, mpv::api()) {
            // SAFETY: the handle is taken out of the slot before it is closed.
            unsafe { (api.wakeup)(h as Handle) };
        }
    }
}

impl Drop for Player {
    /// Closing can take a moment on a slow network, so it goes on behind the interface.
    fn drop(&mut self) {
        self.quit.store(true, std::sync::atomic::Ordering::SeqCst);
        self.wake();
        drop(self.thread.take());
    }
}

struct Desk {
    api: &'static Api,
    handle: Handle,
    renderer: Option<Renderer>,
    size: (u32, u32),
    on_news: OnNews,
    on_frame: OnFrame,
    now: Snapshot,
    told: Snapshot,
    told_at: Instant,
    /// The load mpv is working on; it lags behind `now.number` until mpv says it has begun.
    started: u64,
    waiting: Option<Command>,
    flags: Flags,
    last_words: String,
    files_checked: Instant,
    /// The address being played, to open it anew when its connection has died.
    address: String,
    lost: bool,
    reopened: Option<Instant>,
}

#[derive(Default)]
struct Flags {
    starved: bool,
    seeking: bool,
    eof: bool,
}

fn number(s: &str) -> f64 {
    s.parse().unwrap_or(0.0)
}

impl Desk {
    fn open(api: &'static Api, o: Options, on_news: OnNews, on_frame: OnFrame) -> Result<Desk, String> {
        // SAFETY: created and used on this thread only.
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err("mpv_create".into());
        }
        let mut desk = Desk {
            api,
            handle,
            renderer: None,
            size: (0, 0),
            on_news,
            on_frame,
            now: Snapshot { busy: true, speed: 1.0, ..Default::default() },
            told: Snapshot::default(),
            told_at: Instant::now(),
            started: 0,
            waiting: None,
            flags: Flags::default(),
            last_words: String::new(),
            files_checked: Instant::now(),
            address: String::new(),
            lost: false,
            reopened: None,
        };
        let cache = o.cache_bytes.max(32 << 20);
        let mut list: Vec<(&str, String)> = vec![
            ("profile", "fast".into()),
            ("vo", "libmpv".into()),
            ("hwdec", if o.hardware { "mediacodec-copy,auto-copy-safe" } else { "no" }.into()),
            ("config", "no".into()),
            ("ytdl", "no".into()),
            ("load-scripts", "no".into()),
            ("terminal", "no".into()),
            ("idle", "yes".into()),
            ("force-window", "no".into()),
            ("keep-open", "yes".into()),
            ("osd-level", "0".into()),
            ("input-default-bindings", "no".into()),
            ("audio-fallback-to-null", "yes".into()),
            ("volume-max", "200".into()),
            // Applied only to text that is not valid UTF-8.
            ("sub-codepage", "cp1256".into()),
            ("sub-auto", "no".into()),
            ("volume-max", "200".into()),
            ("screenshot-format", "jpg".into()),
            ("screenshot-jpeg-quality", "92".into()),
            // Each line takes its own direction, so an Arabic full stop lands on the left.
            ("sub-ass-style-overrides", "Encoding=-1".into()),
            ("sid", "no".into()),
            ("vd-lavc-film-grain", "cpu".into()),
            ("demuxer-lavf-o", "protocol_whitelist=[file,crypto,data,http,https,tcp,tls,httpproxy]".into()),
            ("demuxer-max-bytes", cache.to_string()),
            ("demuxer-max-back-bytes", (cache / 3).to_string()),
            ("demuxer-readahead-secs", "30".into()),
            ("cache", "yes".into()),
            ("cache-pause-wait", "2".into()),
            ("network-timeout", "30".into()),
            // One request for each connection: a move inside the film never waits for, or trips over,
            // what is left of the previous one.
            ("stream-lavf-o", "multiple_requests=0".into()),
        ];
        if let Some(f) = &o.fonts {
            list.push(("sub-fonts-dir", f.display().to_string()));
            list.push(("osd-fonts-dir", f.display().to_string()));
        }
        if let Some(c) = &o.certificates {
            list.push(("tls-verify", "yes".into()));
            list.push(("tls-ca-file", c.display().to_string()));
        }
        for (k, v) in &list {
            // An option a given build lacks is no reason not to play.
            unsafe { (api.set_option_string)(handle, text(k).as_ptr(), text(v).as_ptr()) };
        }
        let code = unsafe { (api.initialize)(handle) };
        if code < 0 {
            desk.close();
            return Err(unsafe { mpv::read((api.error_string)(code)) });
        }
        unsafe { (api.request_log_messages)(handle, c"warn".as_ptr()) };
        for (name, kind) in [
            ("pause", format::FLAG),
            ("paused-for-cache", format::FLAG),
            ("seeking", format::FLAG),
            ("eof-reached", format::FLAG),
            ("time-pos", format::DOUBLE),
            ("duration", format::DOUBLE),
            ("demuxer-cache-time", format::DOUBLE),
            ("speed", format::DOUBLE),
            ("cache-buffering-state", format::STRING),
            ("video-params/w", format::STRING),
            ("video-params/h", format::STRING),
            ("container-fps", format::STRING),
            ("video-codec", format::STRING),
            ("audio-codec-name", format::STRING),
            ("hwdec-current", format::STRING),
            ("track-list", format::STRING),
            ("chapter-list", format::STRING),
            ("sub-text", format::STRING),
        ] {
            unsafe { (api.observe_property)(handle, 0, text(name).as_ptr(), kind) };
        }
        Ok(desk)
    }

    /// The drawing side first, then mpv itself.
    fn close(&mut self) {
        self.renderer = None;
        if !self.handle.is_null() {
            unsafe { (self.api.terminate_destroy)(self.handle) };
            self.handle = std::ptr::null_mut();
        }
    }

    fn set(&self, name: &str, value: &str) {
        let code = unsafe { (self.api.set_property_string)(self.handle, text(name).as_ptr(), text(value).as_ptr()) };
        if code < 0 {
            log::warn!("{name}={value}: {code}");
        }
    }

    /// Commands do not wait for their end: a slow server must not hold up "pause".
    fn command(&self, words: &[&str]) {
        let kept: Vec<_> = words.iter().map(|w| text(w)).collect();
        let mut list: Vec<_> = kept.iter().map(|w| w.as_ptr()).collect();
        list.push(std::ptr::null());
        unsafe { (self.api.command_async)(self.handle, 0, list.as_ptr()) };
    }

    fn work(&mut self, door: &Door, quit: &std::sync::atomic::AtomicBool) {
        loop {
            // With nothing new to tell, sleep until mpv or the interface speaks.
            let wait = if self.now != self.told { 0.1 } else { 1.0 };
            let e = unsafe { &*(self.api.wait_event)(self.handle, wait) };
            if quit.load(std::sync::atomic::Ordering::SeqCst) || e.id == event::SHUTDOWN {
                return;
            }
            if e.id != event::NONE {
                self.hear(e);
            }
            loop {
                let next = door.letters.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
                match next {
                    Some(c) => self.obey(c),
                    None => break,
                }
            }
            if self.lost {
                self.open_again();
            }
            self.count_files();
            self.tell();
        }
    }

    fn obey(&mut self, c: Command) {
        match c {
            Command::Load { .. } if self.renderer.is_none() => {
                if let Command::Load { number, .. } = &c {
                    self.begin(*number);
                }
                self.waiting = Some(c);
            }
            Command::Load { number, url, headers, start, audio } => {
                self.begin(number);
                self.headers(&headers);
                self.set("start", &if start > 0.5 { format!("{start:.3}") } else { "none".into() });
                // What this device gathers itself may take its time; the others have no such reason.
                self.set("network-timeout", if url.starts_with("http://127.0.0.1") { "300" } else { "30" });
                self.set("pause", "no");
                self.set("sid", "no");
                self.set("sub-delay", "0");
                self.set("alang", &audio);
                self.set("aid", "auto");
                self.set("ab-loop-a", "no");
                self.set("ab-loop-b", "no");
                self.command(&["loadfile", &url, "replace"]);
                self.address = url;
                self.reopened = None;
            }
            Command::Pause(p) => {
                if !p && self.flags.eof {
                    self.command(&["seek", "0", "absolute"]);
                }
                self.set("pause", if p { "yes" } else { "no" });
            }
            Command::Seek(to) => {
                let end = if self.now.duration > 1.0 { self.now.duration - 0.5 } else { f64::MAX };
                self.now.position = to.clamp(0.0, end);
                self.command(&["seek", &format!("{:.3}", self.now.position), "absolute"]);
            }
            Command::Speed(s) => self.set("speed", &format!("{s}")),
            Command::Audio(id) => self.set("aid", &id.to_string()),
            Command::Subtitle(Some(id)) => self.set("sid", &id.to_string()),
            Command::Subtitle(None) => self.set("sid", "no"),
            Command::AddSubtitle { number, path, title, language } => {
                // A subtitle fetched for the previous source must not land on this one.
                if number == self.now.number {
                    self.command(&["sub-add", &path.display().to_string(), "select", &title, &language]);
                }
            }
            Command::Delay(s) => self.set("sub-delay", &format!("{s:.3}")),
            Command::Style(s) => self.style(&s),
            Command::Aspect(a) => {
                self.set("keepaspect", if a == Aspect::Fill { "no" } else { "yes" });
                self.set("panscan", if a == Aspect::Zoom { "1" } else { "0" });
            }
            Command::Closer(z) => self.set("video-zoom", &format!("{:.4}", z.max(0.1).log2())),
            Command::Hardware(on) => self.set("hwdec", if on { "mediacodec-copy,auto-copy-safe" } else { "no" }),
            Command::Resize(w, h) => {
                self.size = (w, h);
                if let Some(r) = &self.renderer {
                    r.resize(self.size);
                }
            }
            Command::Detach(done) => {
                self.obey(Command::Attach(None));
                let _ = done.send(());
            }
            Command::Picture(p) => self.picture(&p),
            Command::Sound(filters) => self.set("af", &filters),
            Command::Boost(v) => self.set("volume", &v.clamp(0, 200).to_string()),
            Command::Loop(a, b) => {
                let word = |t: Option<f64>| t.map_or("no".to_string(), |t| format!("{t:.3}"));
                self.set("ab-loop-a", &word(a));
                self.set("ab-loop-b", &word(b));
            }
            Command::Shot(path) => self.command(&["screenshot-to-file", &path.display().to_string(), "subtitles"]),
            Command::Still(path) => self.command(&["screenshot-to-file", &path.display().to_string(), "video"]),
            Command::Smooth(Some(rate)) => {
                self.set("display-fps-override", &format!("{rate:.3}"));
                self.set("video-sync", "display-resample");
                self.set("tscale", "oversample");
                self.set("interpolation", "yes");
            }
            Command::Smooth(None) => {
                self.set("interpolation", "no");
                self.set("video-sync", "audio");
            }
            Command::Attach(None) => {
                self.set("pause", "yes");
                self.set("vid", "no");
                self.renderer = None;
            }
            Command::Attach(Some(shared)) => {
                self.renderer = None;
                log::info!("screen {shared:?} size {:?} loaded {}", self.size, self.now.loaded);
                match Renderer::start(self.handle, shared, self.size, self.on_frame.clone()) {
                    Ok(r) => {
                        self.renderer = Some(r);
                        // «auto» means "none" once a film is open, so its track is named outright.
                        self.set("vid", if self.now.loaded { "1" } else { "auto" });
                        if let Some(c) = self.waiting.take() {
                            self.obey(c);
                        }
                    }
                    Err(e) => self.now.error = Some(format!("تعذّر تجهيز الرسم: {e}")),
                }
            }
        }
    }

    /// A server, or the system while the app was away, may have closed the connection. The film is
    /// opened again at the same moment instead of running to its end without a picture.
    fn open_again(&mut self) {
        self.lost = false;
        if !self.now.loaded || self.reopened.is_some_and(|t| t.elapsed().as_secs() < 8) {
            return;
        }
        self.reopened = Some(Instant::now());
        let was = self.now.clone();
        log::info!("the connection died; opening again at {:.0} s", was.position);
        self.begin(was.number);
        (self.now.position, self.now.duration, self.now.paused) = (was.position, was.duration, was.paused);
        self.set("start", &format!("{:.3}", was.position));
        self.set("vid", "auto");
        let address = self.address.clone();
        self.command(&["loadfile", &address, "replace"]);
    }

    fn begin(&mut self, number: u64) {
        let speed = self.now.speed;
        self.now = Snapshot { number, busy: true, speed, ..Default::default() };
        self.flags = Flags::default();
        self.last_words.clear();
        self.tell_now();
    }

    /// The agent has a property of its own; everything else goes in one list, which is written even
    /// when empty so that nothing of the previous source is sent to this one.
    fn headers(&self, headers: &[(String, String)]) {
        self.set("user-agent", header(headers, "user-agent").unwrap_or(AGENT));
        self.set("referrer", header(headers, "referer").unwrap_or(""));
        self.set("http-header-fields", &other_headers(headers));
    }

    fn style(&self, s: &Style) {
        let size = (s.size as f64 * 55.0 / 18.0).clamp(36.0, 122.0);
        let none = "#00000000";
        for (k, v) in [
            ("sub-ass-override", "yes".to_string()),
            ("sub-font", s.font.clone()),
            ("sub-font-size", format!("{size:.0}")),
            ("sub-bold", if s.bold { "yes" } else { "no" }.into()),
            ("sub-color", s.color.clone()),
            ("sub-outline-color", "#FF000000".into()),
            ("sub-border-color", "#FF000000".into()),
            ("sub-outline-size", if s.outline { "3" } else { "0" }.into()),
            ("sub-border-size", if s.outline { "3" } else { "0" }.into()),
            ("sub-shadow-offset", "0".into()),
            ("sub-back-color", if s.background { "#B3000000" } else { none }.into()),
            ("sub-border-style", if s.background && !s.outline { "opaque-box" } else { "outline-and-shadow" }.into()),
            ("sub-pos", format!("{}", (100.0 - s.offset as f64 / 10.0).clamp(0.0, 100.0))),
        ] {
            self.set(k, &v);
        }
    }

    fn picture(&self, p: &Picture) {
        for (name, v) in [("brightness", p.brightness), ("contrast", p.contrast), ("saturation", p.saturation), ("gamma", p.gamma)] {
            self.set(name, &v.to_string());
        }
        self.set("deband", if p.smooth_colors { "yes" } else { "no" });
        self.set("scale", if p.sharp { "ewa_lanczossharp" } else { "bilinear" });
        let mut program = String::new();
        if p.warmth != 0 {
            let w = p.warmth as f64 / 100.0 * 0.36;
            let path = p.folder.join(format!("warmth-{}.glsl", p.warmth));
            let words = format!(
                "//!HOOK OUTPUT\n//!BIND HOOKED\n//!DESC warmth\nvec4 hook() {{\n    vec4 c = HOOKED_tex(HOOKED_pos);\n    c.rgb *= vec3({:.3}, {:.3}, {:.3});\n    return c;\n}}\n",
                1.0 + w * 0.5, 1.0 + w * 0.08, 1.0 - w
            );
            if path.exists() || std::fs::create_dir_all(&p.folder).and_then(|_| std::fs::write(&path, words)).is_ok() {
                program = path.display().to_string();
            }
        }
        self.set("glsl-shaders", &program);
    }

    fn hear(&mut self, e: &mpv::Event) {
        match e.id {
            event::START_FILE => self.started = self.now.number,
            event::FILE_LOADED if self.started == self.now.number => {
                self.now.loaded = true;
                self.now.error = None;
            }
            event::PLAYBACK_RESTART => {
                self.now.error = None;
                self.flags.seeking = false;
            }
            event::END_FILE if self.started == self.now.number => {
                let end = unsafe { &*(e.data as *const mpv::EventEndFile) };
                const FAILED: i32 = 4;
                if end.reason == FAILED {
                    let why = unsafe { mpv::read((self.api.error_string)(end.error)) };
                    let words = std::mem::take(&mut self.last_words);
                    let reason = match end.error {
                        -13 => "لم يفتح الرابط: قد يكون منتهيًا أو محذوفًا، أو أن الخادم لا يرد",
                        -14 => "لا يعمل صوت الجهاز الآن",
                        -15 => "تعذّر عرض الصورة",
                        -16 => "لا يوجد في هذا الملف صورة ولا صوت",
                        -17 => "صيغة هذا الملف غير معروفة",
                        _ => "توقّف التشغيل فجأة",
                    };
                    let more = if words.is_empty() { why } else { words };
                    self.now.error = Some(format!("{reason}\n{more} ({})", end.error));
                    self.now.loaded = false;
                }
            }
            event::LOG => {
                let l = unsafe { &*(e.data as *const mpv::EventLog) };
                // Errors only; the text may hold the address, which is not for the screen.
                if l.level_number <= 20 {
                    let words = unsafe { mpv::read(l.text) };
                    self.lost |= words.contains("Seek failed");
                    // Never the address of a source: it may carry the owner's key.
                    let bare: Vec<&str> = words.split_whitespace().map(|w| if w.contains("://") { "<address>" } else { w }).collect();
                    log::warn!("mpv: {}", bare.join(" "));
                    if !words.contains("://") && !words.trim().is_empty() {
                        self.last_words = words.trim().chars().take(160).collect();
                    }
                }
            }
            event::PROPERTY => self.property(unsafe { &*(e.data as *const mpv::EventProperty) }),
            _ => {}
        }
        self.now.ended = self.flags.eof && self.now.loaded;
        self.now.busy = self.now.error.is_none() && (!self.now.loaded || self.flags.starved || self.flags.seeking);
    }

    fn property(&mut self, p: &mpv::EventProperty) {
        let name = unsafe { mpv::read(p.name) };
        let (mut flag, mut num, mut words) = (false, 0.0f64, String::new());
        // SAFETY: mpv says which shape the value has.
        unsafe {
            match p.format {
                format::FLAG => flag = *(p.data as *const i32) != 0,
                format::DOUBLE => num = *(p.data as *const f64),
                format::STRING => words = mpv::read(*(p.data as *const *const std::ffi::c_char)),
                format::NONE => {}
                _ => return,
            }
        }
        // Until mpv has begun the new load, its values are still the old one's.
        let ours = self.started == self.now.number;
        let n = &mut self.now;
        match name.as_str() {
            "pause" => n.paused = flag,
            "speed" if num > 0.0 => n.speed = num,
            _ if !ours => {}
            "paused-for-cache" => self.flags.starved = flag,
            "seeking" => self.flags.seeking = flag,
            "eof-reached" => self.flags.eof = flag,
            "time-pos" if p.format != format::NONE => n.position = num.max(0.0),
            "duration" => n.duration = num,
            "demuxer-cache-time" => n.buffered = num,
            "cache-buffering-state" => n.percent = words.parse().unwrap_or(0),
            "video-params/w" => n.width = number(&words) as i64,
            "container-fps" => n.rate = number(&words),
            "video-params/h" => n.height = number(&words) as i64,
            "video-codec" => n.video = words,
            "audio-codec-name" => n.audio = words,
            "hwdec-current" => n.decoder = words,
            "track-list" => n.tracks = tracks(&words),
            "chapter-list" => n.chapters = chapters(&words),
            "sub-text" => n.line = words.trim().to_string(),
            _ => {}
        }
    }

    fn tell(&mut self) {
        if self.now == self.told {
            return;
        }
        // Time alone moves many times a second; everything else is news at once.
        let mut same_time = self.now.clone();
        same_time.position = self.told.position;
        same_time.buffered = self.told.buffered;
        if same_time != self.told || self.told_at.elapsed() >= TELL_EVERY {
            self.tell_now();
        }
    }

    fn tell_now(&mut self) {
        self.told = self.now.clone();
        self.told_at = Instant::now();
        (self.on_news)(self.now.clone());
    }

    fn count_files(&mut self) {
        if self.files_checked.elapsed() < Duration::from_secs(10) {
            return;
        }
        self.files_checked = Instant::now();
        let open = std::fs::read_dir("/proc/self/fd").map(|d| d.count()).unwrap_or(0);
        if open > TOO_MANY_FILES && !self.now.decoder.is_empty() && self.now.decoder != "no" {
            self.set("hwdec", "no");
        }
    }
}

fn tracks(list: &str) -> Vec<Track> {
    let Ok(serde_json::Value::Array(all)) = serde_json::from_str(list) else { return Vec::new() };
    all.iter()
        .filter_map(|t| {
            let word = |k: &str| t.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let yes = |k: &str| t.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
            Some(Track {
                kind: match t.get("type")?.as_str()? {
                    "audio" => TrackKind::Audio,
                    "sub" => TrackKind::Subtitle,
                    _ => return None,
                },
                id: t.get("id")?.as_i64()?,
                title: word("title"),
                language: word("lang"),
                codec: word("codec"),
                channels: t.get("demux-channel-count").and_then(|v| v.as_i64()).unwrap_or(0),
                selected: yes("selected"),
                external: yes("external"),
                forced: yes("forced"),
            })
        })
        .collect()
}

fn chapters(list: &str) -> Vec<Chapter> {
    let Ok(serde_json::Value::Array(all)) = serde_json::from_str(list) else { return Vec::new() };
    all.iter()
        .filter_map(|c| Some(Chapter { time: c.get("time")?.as_f64()?, title: c.get("title").and_then(|t| t.as_str()).unwrap_or("").to_string() }))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lists() {
        let t = tracks(r#"[{"id":1,"type":"video"},{"id":1,"type":"audio","lang":"eng","selected":true,"demux-channel-count":6},{"id":2,"type":"sub","lang":"ara","external":true}]"#);
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].channels, t[1].external), (6, true));
        let c = chapters(r#"[{"time":0.0,"title":"Intro"},{"time":61.5}]"#);
        assert_eq!((c.len(), c[0].title.as_str(), c[1].time), (2, "Intro", 61.5));
    }
}
