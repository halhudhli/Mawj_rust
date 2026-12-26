//! The sound of a part of the film, as plain numbers: a silent mpv of its own writes it to a file as
//! fast as it can be read.

use crate::mpv::{self, event, text};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const RATE: u32 = 16_000;

/// `seconds` of sound from `from` on, one voice of `RATE` numbers a second. `track` is the one that is
/// heard now. It takes its time and is not for the interface's thread.
pub fn hear(url: &str, headers: &[(String, String)], certificates: Option<PathBuf>, track: Option<i64>, from: f64, seconds: f64, into: &Path, stop: &dyn Fn() -> bool) -> Result<Vec<i16>, String> {
    let api = mpv::api()?;
    let _ = std::fs::remove_file(into);
    let agent = crate::engine::header(headers, "user-agent").unwrap_or(crate::engine::AGENT);
    let mut list: Vec<(&str, String)> = [
        ("vo", "null"),
        ("vid", "no"),
        ("sid", "no"),
        ("ao", "pcm"),
        ("ao-pcm-waveheader", "no"),
        ("audio-format", "s16"),
        ("audio-channels", "mono"),
        ("idle", "yes"),
        ("config", "no"),
        ("ytdl", "no"),
        ("load-scripts", "no"),
        ("terminal", "no"),
        ("cache", "yes"),
        ("demuxer-max-bytes", "33554432"),
        ("network-timeout", "20"),
        ("stream-lavf-o", "multiple_requests=0"),
        ("demuxer-lavf-o", "protocol_whitelist=[file,crypto,data,http,https,tcp,tls,httpproxy]"),
    ]
    .map(|(k, v)| (k, v.to_string()))
    .to_vec();
    list.push(("ao-pcm-file", into.display().to_string()));
    list.push(("audio-samplerate", RATE.to_string()));
    list.push(("start", format!("{:.3}", from.max(0.0))));
    list.push(("length", format!("{seconds:.3}")));
    list.push(("user-agent", agent.to_string()));
    list.push(("referrer", crate::engine::header(headers, "referer").unwrap_or("").to_string()));
    list.push(("http-header-fields", crate::engine::other_headers(headers)));
    if let Some(t) = track {
        list.push(("aid", t.to_string()));
    }
    if let Some(c) = certificates {
        list.push(("tls-verify", "yes".into()));
        list.push(("tls-ca-file", c.display().to_string()));
    }
    // SAFETY: created, used and closed on this thread only; mpv copies the words before it returns.
    let good = unsafe {
        let handle = (api.create)();
        if handle.is_null() {
            return Err("mpv".into());
        }
        for (k, v) in &list {
            (api.set_option_string)(handle, text(k).as_ptr(), text(v).as_ptr());
        }
        let mut good = false;
        if (api.initialize)(handle) >= 0 {
            let words = [text("loadfile"), text(url)];
            (api.command_async)(handle, 0, [words[0].as_ptr(), words[1].as_ptr(), std::ptr::null()].as_ptr());
            let begun = Instant::now();
            loop {
                let e = &*(api.wait_event)(handle, 0.2);
                if e.id == event::END_FILE {
                    good = true;
                    break;
                }
                if e.id == event::SHUTDOWN || begun.elapsed() > Duration::from_secs(180) || stop() {
                    break;
                }
            }
        }
        (api.terminate_destroy)(handle);
        good
    };
    let bytes = std::fs::read(into).unwrap_or_default();
    let _ = std::fs::remove_file(into);
    if !good || bytes.len() < RATE as usize * 2 * 20 {
        return Err("too little sound".into());
    }
    Ok(bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect())
}

#[cfg(test)]
mod tests {
    /// Run by hand: MAWJ_FILM=/path/film.mkv cargo test -p mawj-player hear -- --ignored --nocapture
    #[test]
    #[ignore]
    fn hears_a_part() {
        let film = std::env::var("MAWJ_FILM").expect("a film");
        let begun = std::time::Instant::now();
        let s = super::hear(&film, &[], None, None, 10.0, 60.0, std::path::Path::new("/tmp/heard.pcm"), &|| false).unwrap();
        println!("{} numbers in {:?}", s.len(), begun.elapsed());
        assert!((s.len() as i64 - 60 * 16_000).abs() < 16_000);
    }
}
