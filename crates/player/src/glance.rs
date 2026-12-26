//! Small pictures from elsewhere in the film, for the strip above the time line. A second, silent mpv
//! opens the same source, goes to the nearest whole picture and draws it in memory.

use crate::mpv::{self, event, param, text, Api, Handle, RenderContext, RenderParam};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 180;
const PATIENCE: Duration = Duration::from_secs(20);

/// The time asked for, and its picture as RGBA, or nothing when it could not be had.
pub type OnGlance = Box<dyn Fn(f64, Option<Vec<u8>>) + Send>;

/// Dropping it ends the thread and with it the connection.
pub struct Glance {
    ask: Sender<f64>,
}

impl Glance {
    pub fn open(url: String, headers: Vec<(String, String)>, certificates: Option<PathBuf>, told: OnGlance) -> Result<Glance, String> {
        let api = mpv::api()?;
        let (ask, asked) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("mawj-glance".into())
            .spawn(move || {
                let Some(mut eye) = Eye::open(api, &headers, certificates, (WIDTH, HEIGHT), &[]) else { return };
                eye.run(&url, &asked, &told);
            })
            .map_err(|e| e.to_string())?;
        Ok(Glance { ask })
    }

    /// Only the newest wish counts; the ones it overtook are not looked for.
    pub fn at(&self, time: f64) {
        let _ = self.ask.send(time);
    }
}

/// Pictures one after another from `from` on, `rate` of them in a second, each `size` large, as RGBA.
/// It takes its time and is not for the interface's thread.
pub fn burst(url: &str, headers: &[(String, String)], certificates: Option<PathBuf>, from: f64, many: usize, rate: u32, size: (usize, usize)) -> Result<Vec<Vec<u8>>, String> {
    let api = mpv::api()?;
    let exact = [("hr-seek", "yes".to_string()), ("panscan", "0".into()), ("vf", format!("fps={rate}")), ("vd-lavc-skiploopfilter", "default".into()), ("vd-lavc-fast", "no".into())];
    let mut eye = Eye::open(api, headers, certificates, size, &exact).ok_or("mpv")?;
    let (_keep, asked) = std::sync::mpsc::channel();
    let mut out = vec![eye.go(url, from, &asked).unwrap_or(None).ok_or("no picture")?];
    while out.len() < many {
        eye.command(&["frame-step"]);
        let begun = Instant::now();
        let next = loop {
            // SAFETY: the event lives until the next call, and the drawing side is used on this thread only.
            let (id, fresh) = unsafe { ((*(eye.api.wait_event)(eye.handle, 0.004)).id, (eye.api.render_context_update)(eye.render) & 1 != 0) };
            if fresh {
                break eye.draw();
            }
            if id == event::END_FILE || id == event::SHUTDOWN || begun.elapsed() > Duration::from_secs(8) {
                break None;
            }
        };
        // The film may end in the middle of it.
        let Some(p) = next else { break };
        out.push(p);
    }
    if out.len() * 2 < many { Err("too few pictures".into()) } else { Ok(out) }
}

struct Eye {
    size: (usize, usize),
    api: &'static Api,
    handle: Handle,
    render: RenderContext,
    loaded: bool,
    /// Asked for while another picture was on its way.
    next: Option<f64>,
}

impl Eye {
    fn open(api: &'static Api, headers: &[(String, String)], certificates: Option<PathBuf>, size: (usize, usize), other: &[(&'static str, String)]) -> Option<Eye> {
        // SAFETY: created, used and closed on this thread only.
        unsafe {
            let handle = (api.create)();
            if handle.is_null() {
                return None;
            }
            let mut eye = Eye { size, api, handle, render: std::ptr::null_mut(), loaded: false, next: None };
            let agent = crate::engine::header(headers, "user-agent").unwrap_or(crate::engine::AGENT);
            let mut list: Vec<(&str, String)> = [
                ("profile", "fast"),
                ("vo", "libmpv"),
                ("hwdec", "no"),
                ("aid", "no"),
                ("sid", "no"),
                ("pause", "yes"),
                ("keep-open", "yes"),
                ("idle", "yes"),
                ("config", "no"),
                ("ytdl", "no"),
                ("load-scripts", "no"),
                ("terminal", "no"),
                ("osd-level", "0"),
                ("input-default-bindings", "no"),
                ("hr-seek", "no"),
                ("panscan", "1"),
                // One picture at a time, no larger than a stamp: speed before beauty.
                ("vd-lavc-skiploopfilter", "all"),
                ("vd-lavc-fast", "yes"),
                ("vd-lavc-threads", "2"),
                ("vd-lavc-film-grain", "cpu"),
                ("cache", "no"),
                ("demuxer-max-bytes", "8388608"),
                ("demuxer-max-back-bytes", "0"),
                ("demuxer-readahead-secs", "0"),
                ("network-timeout", "15"),
                ("stream-lavf-o", "multiple_requests=0"),
                ("demuxer-lavf-o", "protocol_whitelist=[file,crypto,data,http,https,tcp,tls,httpproxy]"),
            ]
            .map(|(k, v)| (k, v.to_string()))
            .to_vec();
            list.push(("user-agent", agent.to_string()));
            list.push(("referrer", crate::engine::header(headers, "referer").unwrap_or("").to_string()));
            list.push(("http-header-fields", crate::engine::other_headers(headers)));
            if let Some(c) = certificates {
                list.push(("tls-verify", "yes".into()));
                list.push(("tls-ca-file", c.display().to_string()));
            }
            for (k, v) in other {
                list.retain(|l| l.0 != *k);
                list.push((k, v.clone()));
            }
            for (k, v) in &list {
                (api.set_option_string)(handle, text(k).as_ptr(), text(v).as_ptr());
            }
            if (api.initialize)(handle) < 0 {
                return None;
            }
            let mut params = [RenderParam { kind: param::API_TYPE, data: c"sw".as_ptr() as *mut c_void }, RenderParam { kind: param::END, data: std::ptr::null_mut() }];
            if (api.render_context_create)(&mut eye.render, handle, params.as_mut_ptr()) < 0 {
                eye.render = std::ptr::null_mut();
                return None;
            }
            Some(eye)
        }
    }

    fn run(&mut self, url: &str, asked: &Receiver<f64>, told: &OnGlance) {
        while let Some(mut time) = self.next.take().or_else(|| asked.recv().ok()) {
            while let Ok(newer) = asked.try_recv() {
                time = newer;
            }
            match self.go(url, time, asked) {
                Ok(picture) => told(time, picture),
                // Everyone who asked is gone.
                Err(()) => return,
            }
        }
    }

    fn go(&mut self, url: &str, time: f64, asked: &Receiver<f64>) -> Result<Option<Vec<u8>>, ()> {
        let at = format!("{:.3}", time.max(0.0));
        if self.loaded {
            self.command(&["seek", &at, "absolute+keyframes"]);
        } else {
            // SAFETY: as in `open`.
            unsafe { (self.api.set_property_string)(self.handle, c"start".as_ptr(), text(&at).as_ptr()) };
            self.command(&["loadfile", url, "replace"]);
        }
        let begun = Instant::now();
        let mut there: Option<Instant> = None;
        while begun.elapsed() < PATIENCE {
            // SAFETY: the event lives until the next call.
            let e = unsafe { &*(self.api.wait_event)(self.handle, if there.is_some() { 0.004 } else { 0.02 }) };
            match e.id {
                event::PLAYBACK_RESTART => (there, self.loaded) = (Some(Instant::now()), true),
                event::END_FILE | event::SHUTDOWN => {
                    self.loaded = false;
                    return Ok(None);
                }
                event::NONE => match asked.try_recv() {
                    Ok(newer) => self.next = Some(newer),
                    Err(TryRecvError::Disconnected) => return Err(()),
                    Err(TryRecvError::Empty) => {}
                },
                _ => {}
            }
            // SAFETY: the drawing side is used on this thread only.
            let fresh = unsafe { (self.api.render_context_update)(self.render) } & 1 != 0;
            // The same picture as last time is not told again.
            if there.is_some_and(|t| fresh || t.elapsed() > Duration::from_millis(1500)) {
                return Ok(self.draw());
            }
        }
        Ok(None)
    }

    fn draw(&mut self) -> Option<Vec<u8>> {
        let (w, h) = self.size;
        let mut dots = vec![0u8; w * h * 4];
        let mut size = [w as i32, h as i32];
        let mut stride = w * 4;
        let mut wait = 0i32;
        let mut params = [
            RenderParam { kind: param::SW_SIZE, data: (&raw mut size).cast() },
            RenderParam { kind: param::SW_FORMAT, data: c"rgb0".as_ptr() as *mut c_void },
            RenderParam { kind: param::SW_STRIDE, data: (&raw mut stride).cast() },
            RenderParam { kind: param::SW_POINTER, data: dots.as_mut_ptr().cast() },
            RenderParam { kind: param::BLOCK, data: (&raw mut wait).cast() },
            RenderParam { kind: param::END, data: std::ptr::null_mut() },
        ];
        // SAFETY: the memory is as large as the size and stride say, and outlives the call.
        let code = unsafe { (self.api.render_context_render)(self.render, params.as_mut_ptr()) };
        if code < 0 {
            return None;
        }
        dots.chunks_exact_mut(4).for_each(|d| d[3] = 255);
        Some(dots)
    }

    fn command(&self, words: &[&str]) {
        let kept: Vec<_> = words.iter().map(|w| text(w)).collect();
        let mut list: Vec<_> = kept.iter().map(|w| w.as_ptr()).collect();
        list.push(std::ptr::null());
        // SAFETY: mpv copies the words before it returns.
        unsafe { (self.api.command_async)(self.handle, 0, list.as_ptr()) };
    }
}

impl Drop for Eye {
    fn drop(&mut self) {
        // SAFETY: the drawing side goes first, then mpv, and nothing is called after.
        unsafe {
            if !self.render.is_null() {
                (self.api.render_context_free)(self.render);
            }
            (self.api.terminate_destroy)(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run by hand, as the next one.
    #[test]
    #[ignore]
    fn a_few_seconds_in_pictures() {
        let film = std::env::var("MAWJ_FILM").expect("a film");
        let begun = Instant::now();
        let all = burst(&film, &[], None, 12.0, 48, 12, (480, 270)).unwrap();
        println!("{} in {:?}", all.len(), begun.elapsed());
        for i in [0, 1, 24, 47] {
            image::save_buffer(format!("/tmp/burst-{i}.png"), &all[i], 480, 270, image::ColorType::Rgba8).unwrap();
        }
        assert!(all.windows(2).filter(|w| w[0] != w[1]).count() > 40);
    }

    /// Run by hand: MAWJ_FILM=/path/film.mkv cargo test -p mawj-player glance -- --ignored --nocapture
    #[test]
    #[ignore]
    fn pictures_from_a_film() {
        let film = std::env::var("MAWJ_FILM").expect("a film");
        let (tell, told) = std::sync::mpsc::channel();
        let g = Glance::open(film, vec![], None, Box::new(move |t, p| tell.send((t, p)).unwrap())).unwrap();
        for t in [10.0, 40.0, 70.0, 5.0, 9999.0] {
            let begun = Instant::now();
            g.at(t);
            let (at, picture) = told.recv_timeout(Duration::from_secs(20)).expect("an answer");
            let picture = picture.expect("a picture");
            println!("{at} in {:?}", begun.elapsed());
            image::save_buffer(format!("/tmp/glance-{t}.png"), &picture, WIDTH as u32, HEIGHT as u32, image::ColorType::Rgba8).unwrap();
        }
    }
}
