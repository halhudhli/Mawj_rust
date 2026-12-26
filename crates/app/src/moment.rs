//! Tools of the player that look at the film a second time: laying a subtitle over what is said, a few
//! seconds as a moving picture, and a scene as the tablet's own background.

use crate::cinema::Shown;
use crate::{on_screen, tablet, App};
use mawj_core::subtitles::{self, Found};
use mawj_core::{align, picture};
use mawj_player::{glance, listen, Command};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Of the film's own data, for one listening.
const HEARD: f64 = 120e6;
/// How far a subtitle may stand from the film.
const REACH: f64 = 90.0;
/// Below this what was found may be a coincidence.
const SURE: f64 = 5.0;
const GIF_SECONDS: f64 = 4.0;
const GIF_RATE: u32 = 12;

#[derive(Default)]
pub struct Moments {
    busy: Option<&'static str>,
    /// The film that is listened to; another number ends the listening.
    number: Arc<AtomicU64>,
}

fn stamp() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl App {
    pub fn moment_busy(&self) -> Option<&'static str> {
        self.moments.busy
    }

    /// The address the film is read from, for a second look at it.
    fn film_source(&self) -> Option<(String, Vec<(String, String)>)> {
        let s = self.cinema.playing.as_ref()?;
        Some((s.url.clone()?, s.headers.clone()))
    }

    /// Where to listen: near this moment, but where the subtitle has the most to say.
    fn lines_near(times: &align::Times, at: f64, long: f64, end: f64) -> f64 {
        let last = (end - long).max(0.0);
        let near = [at - long / 2.0, at, at - long, at + long, 300.0, end * 0.4].map(|f| f.clamp(0.0, last));
        let said = |from: f64| times.iter().filter(|t| t.0 >= from && t.1 <= from + long).map(|t| t.1 - t.0).sum::<f64>();
        near.into_iter().max_by(|a, b| said(*a).total_cmp(&said(*b))).unwrap_or(0.0)
    }

    /// «ضبط الترجمة تلقائياً»
    pub fn subtitle_align(&mut self) {
        if self.moments.busy.is_some() {
            return self.toast("يُستمع إلى العرض الآن");
        }
        let Shown::Added(i) = self.cinema.shown else { return self.toast("تُختار ترجمة من الإضافات أو من ملف أولاً، فترجمة الملف نفسه مضبوطة عليه") };
        let (Some(f), Some((url, headers))) = (self.cinema.found.get(i).cloned(), self.film_source()) else { return };
        let n = &self.cinema.news;
        let (at, end, number) = (n.position, n.duration, self.cinema.number);
        if end < 120.0 {
            return self.toast("يلزم أن يُفتح العرض أولاً");
        }
        // A stretch long enough to tell, and no heavier than the network can give.
        let weight = self.cinema.playing.as_ref().and_then(|s| s.size).map_or(1e6, |b| b as f64 / end);
        let long = (HEARD / weight.max(1.0)).clamp(75.0, 240.0).min(end - 1.0);
        let track = n.tracks.iter().find(|t| t.kind == mawj_player::TrackKind::Audio && t.selected && !t.external).map(|t| t.id);
        let certificates = Some(self.dir.join("certificates.pem"));
        let encoding = subtitles::ENCODINGS.get(self.cinema.tools.encoding).map_or("", |e| e.0);
        let (net, dir, into) = (self.net.clone(), self.cache.join("subtitles"), self.cache.join("heard.pcm"));
        self.moments.busy = Some("يستمع…");
        self.moments.number.store(number, Ordering::Relaxed);
        let still = self.moments.number.clone();
        self.show_tools();
        self.toast("يُستمع إلى جزء من العرض لضبط الترجمة، ويستمر العرض");
        self.rt.spawn(async move {
            let got = async {
                let path = subtitles::fetch(&net, &dir, &f, encoding).await.map_err(|_| "تعذّر جلب ملف الترجمة")?;
                let text = std::fs::read_to_string(&path).map_err(|_| "تعذّر جلب ملف الترجمة")?;
                let times = align::times(&text);
                if times.len() < 20 {
                    return Err("صيغة هذه الترجمة لا تُضبط تلقائياً");
                }
                let from = App::lines_near(&times, at, long, end);
                let begun = std::time::Instant::now();
                let found = tokio::task::spawn_blocking(move || {
                    let sound = listen::hear(&url, &headers, certificates, track, from, long, &into, &|| still.load(Ordering::Relaxed) != number).map_err(|e| log::info!("listening: {e}")).ok()?;
                    align::lay(&times, &align::voices(&sound, listen::RATE), from, REACH)
                })
                .await
                .ok()
                .flatten();
                log::info!("subtitle: {found:?} from {from:.0}, {long:.0} seconds, in {:?}", begun.elapsed());
                let found = found.filter(|f| f.sure >= SURE).ok_or("لم يُعرف الفرق بثقة. تُجرَّب «المزامنة بالسمع»، أو ترجمة أخرى")?;
                if found.scale == 1.0 {
                    return Ok((found, None));
                }
                // Made for another speed: one delay cannot mend it, so it is written anew.
                let to = path.with_extension("fit.srt");
                std::fs::write(&to, align::moved(&text, found.scale, found.delay)).map_err(|_| "تعذّر حفظ الترجمة")?;
                Ok((found, Some(Found { url: format!("file://{}", to.display()), language: f.language.clone(), from: format!("{} · مضبوطة", f.from) })))
            }
            .await;
            on_screen(move |app| {
                app.moments.busy = None;
                app.show_tools();
                if app.cinema.number != number || app.cinema.shown != Shown::Added(i) {
                    return;
                }
                if let Err(e) = &got {
                    log::info!("subtitle: {e}");
                }
                match got {
                    Ok((found, None)) => {
                        let by = found.delay - app.cinema.delay;
                        app.cinema.delay = found.delay;
                        app.send_look();
                        app.toast(&if by.abs() < 0.15 { "الترجمة مضبوطة كما هي".to_string() } else { format!("ضُبطت الترجمة: {} {:.1} ثانية", if by > 0.0 { "أُخّرت" } else { "قُدّمت" }, by.abs()) });
                    }
                    Ok((_, Some(new))) => {
                        app.cinema.delay = 0.0;
                        app.send_look();
                        app.take_subtitle(new);
                        app.toast("كانت الترجمة لسرعة عرض أخرى، وضُبطت سرعتها ووقتها");
                    }
                    Err(e) => app.toast(e),
                }
            });
        });
    }

    /// The last few seconds as a moving picture, in the gallery.
    pub fn take_gif(&mut self) {
        if self.moments.busy.is_some() {
            return self.toast("توجد عملية جارية");
        }
        let (Some((url, headers)), Some(folder)) = (self.film_source(), tablet::gallery()) else { return self.toast("تعذّر الوصول إلى مجلد الصور") };
        let n = &self.cinema.news;
        if !n.loaded || n.height <= 0 || n.width <= 0 || self.live_on() {
            return self.toast("يلزم أن يُفتح العرض أولاً");
        }
        let from = (n.position - GIF_SECONDS).max(0.0);
        let (w, h) = (480usize, ((480.0 * n.height as f64 / n.width as f64 / 2.0).round() as usize * 2).clamp(120, 480));
        let certificates = Some(self.dir.join("certificates.pem"));
        self.moments.busy = Some("تُجهَّز…");
        self.show_tools();
        self.toast("تُجهَّز صورة متحركة لآخر أربع ثوانٍ");
        self.rt.spawn_blocking(move || {
            let path = folder.join(format!("Mawj-{}.gif", stamp()));
            let done = glance::burst(&url, &headers, certificates, from, (GIF_SECONDS * f64::from(GIF_RATE)) as usize, GIF_RATE, (w, h)).and_then(|all| {
                let _ = std::fs::create_dir_all(&folder);
                picture::moving(all, w as u32, h as u32, 1000 / GIF_RATE).and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string()))
            });
            if let Err(e) = &done {
                log::info!("gif: {e}");
            }
            on_screen(move |app| {
                app.moments.busy = None;
                app.show_tools();
                app.toast(if done.is_ok() { "حُفظت الصورة المتحركة في معرض الصور" } else { "تعذّر تجهيز الصورة المتحركة من هذا المصدر" });
            });
        });
    }

    /// The scene as the background: 1 the home screen, 2 the lock screen, 3 both.
    pub fn take_wallpaper(&mut self, which: i32) {
        let path = self.cache.join("scene.jpg");
        let _ = std::fs::remove_file(&path);
        self.film_send(Command::Still(path.clone()));
        self.rt.spawn_blocking(move || {
            // The picture is there when its size no longer grows.
            let mut size = 0;
            for _ in 0..40 {
                std::thread::sleep(Duration::from_millis(150));
                let now = std::fs::metadata(&path).map_or(0, |m| m.len());
                if now > 0 && now == size {
                    break;
                }
                size = now;
            }
            let good = size > 0 && tablet::wallpaper(&path, which);
            on_screen(move |app| app.toast(if good { "وُضع المشهد خلفية للجهاز" } else { "تعذّر تغيير خلفية هذا الجهاز" }));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listens_where_there_is_talk() {
        // Silence at first, then a talk, then silence again.
        let talk: align::Times = (0..60).map(|i| (1000.0 + 4.0 * i as f64, 1002.0 + 4.0 * i as f64)).collect();
        let from = App::lines_near(&talk, 1100.0, 200.0, 6000.0);
        assert!((900.0..=1100.0).contains(&from), "{from}");
        assert_eq!(App::lines_near(&Vec::new(), 10.0, 200.0, 100.0), 0.0);
    }

    /// Run by hand with a film and a subtitle: MAWJ_FILM=… MAWJ_SRT=… cargo test -p mawj-app lays -- --ignored --nocapture
    #[test]
    #[ignore]
    fn lays_a_subtitle_over_a_film() {
        let (film, srt) = (std::env::var("MAWJ_FILM").unwrap(), std::fs::read_to_string(std::env::var("MAWJ_SRT").unwrap()).unwrap());
        let times = align::times(&srt);
        let from = App::lines_near(&times, 100.0, 200.0, 600.0);
        let sound = listen::hear(&film, &[], None, None, from, 200.0, std::path::Path::new("/tmp/heard.pcm"), &|| false).unwrap();
        println!("from {from}: {:?}", align::lay(&times, &align::voices(&sound, listen::RATE), from, REACH));
    }
}
