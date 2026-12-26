//! «TMDB»: everyone who took part in a work, its facts and its episodes, and someone's whole career.

use crate::addon::encode;
use crate::cache::DiskCache;
use crate::details::{Details, Episode, Person};
use crate::model::{text, Title};
use crate::net::Net;
use crate::translate::{arabic, foreign};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

/// Where to ask, and with what. Without a key nothing is asked.
#[derive(Clone)]
pub struct Films {
    pub base: String,
    pub shots: String,
    pub key: String,
    /// «ar», or «en» when the owner wants everything as it was made.
    pub language: String,
}

/// Neither the career of someone nor the people of a finished work change from day to day.
const KEEP: Duration = Duration::from_secs(5 * 24 * 3600);
/// A series on air gets new episodes.
/// Posters seldom change.
const KEEP_POSTERS: Duration = Duration::from_secs(14 * 24 * 3600);
const KEEP_SEASON: Duration = Duration::from_secs(24 * 3600);
/// More faces than this nobody walks past.
const MANY: usize = 120;

/// What is known of a work beyond what the add-ons say.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Work {
    pub film: u64,
    pub series: bool,
    pub imdb: Option<String>,
    pub name: String,
    pub arabic: Option<String>,
    pub about: Option<String>,
    pub poster: Option<String>,
    pub background: Option<String>,
    pub year: Option<String>,
    pub minutes: Option<i64>,
    pub genres: Vec<String>,
    pub rating: Option<f32>,
    pub age: Option<String>,
    /// Those who made it stand first.
    pub people: Vec<Person>,
    pub directors: Vec<String>,
    /// Pairs of a label and what it says, in the order they are read.
    pub facts: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub number: i32,
    pub name: Option<String>,
    pub about: Option<String>,
    pub picture: Option<String>,
    pub minutes: Option<i64>,
    pub rating: Option<f32>,
}

impl Films {
    pub fn new(key: &str, language: &str) -> Option<Films> {
        let key = key.trim();
        let sound = !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric());
        sound.then(|| Films { base: "https://api.themoviedb.org".into(), shots: "https://image.tmdb.org".into(), key: key.into(), language: language.into() })
    }

    /// A picture of the size it is shown in: w185, w342, h632, w1280 or original.
    pub fn picture(&self, path: Option<String>, size: &str) -> Option<String> {
        // Drawings are of no use here, only photographs.
        path.filter(|p| p.starts_with('/') && !p.ends_with(".svg")).map(|p| format!("{}/t/p/{size}{p}", self.shots))
    }

    pub(crate) async fn ask(&self, net: &Net, path: &str, more: &str) -> Result<Value, String> {
        let url = format!("{}/3/{path}?api_key={}{more}", self.base, self.key);
        serde_json::from_str(&net.text(&url).await?).map_err(|e| e.to_string())
    }

    /// The number a work has here, and whether it is a series.
    pub async fn number(&self, net: &Net, id: &str, series: bool) -> Result<(u64, bool), String> {
        if let Some(n) = own_number(id) {
            return Ok((n, series));
        }
        if !id.starts_with("tt") {
            return Err("no known number".into());
        }
        let v = self.ask(net, &format!("find/{}", encode(id)), "&external_source=imdb_id").await?;
        let first = |k: &str| v.get(k)?.as_array()?.first()?.get("id")?.as_u64();
        let (film, show) = (first("movie_results"), first("tv_results"));
        if series { show.map(|n| (n, true)).or(film.map(|n| (n, false))) } else { film.map(|n| (n, false)).or(show.map(|n| (n, true))) }.ok_or_else(|| "not found".into())
    }

    /// Faces of the cinema: those of that name, or the best known now.
    pub async fn portraits(&self, net: &Net, words: &str) -> Result<Vec<(String, String)>, String> {
        let words = words.trim();
        let v = if words.is_empty() { self.ask(net, "person/popular", "&language=en").await? } else { self.ask(net, "search/person", &format!("&language=en&include_adult=false&query={}", encode(words))).await? };
        let one = |p: &Value| (p.get("adult").and_then(Value::as_bool) != Some(true)).then(|| Some((text(p, "name")?, self.picture(text(p, "profile_path"), "h632")?))).flatten();
        Ok(many(&v, "results").filter_map(one).collect())
    }

    /// The posters of a work: the Arabic first, then the English, then those without words. Four at most.
    pub async fn variants(&self, net: &Net, disk: &DiskCache, id: &str, series: bool) -> Result<Vec<String>, String> {
        kept(disk, &format!("posters:1:{series}:{id}"), KEEP_POSTERS, async {
            let (film, series) = self.number(net, id, series).await?;
            let v = self.ask(net, &format!("{}/{film}/images", side(series)), "&include_image_language=ar,en,null").await?;
            Ok(self.read_variants(&v))
        })
        .await
    }

    fn read_variants(&self, v: &Value) -> Vec<String> {
        let mut all: Vec<(u8, i64, String)> = many(v, "posters")
            .filter_map(|p| {
                let rank = match p.get("iso_639_1").and_then(Value::as_str) {
                    Some("ar") => 0,
                    Some("en") => 1,
                    None => 2,
                    _ => return None,
                };
                let liked = p.get("vote_average").and_then(Value::as_f64).unwrap_or(0.0);
                Some((rank, -(liked * 1000.0) as i64, text(p, "file_path").filter(|f| f.starts_with('/') && !f.ends_with(".svg"))?))
            })
            .collect();
        all.sort_by_key(|p| (p.0, p.1));
        all.dedup_by(|a, b| a.2 == b.2);
        all.into_iter().take(4).filter_map(|p| self.picture(Some(p.2), "w500")).collect()
    }

    /// The id everything else knows a work by.
    pub async fn imdb(&self, net: &Net, film: u64, series: bool) -> Option<String> {
        let v = self.ask(net, &format!("{}/{film}/external_ids", side(series)), "").await.ok()?;
        text(&v, "imdb_id").filter(|i| i.starts_with("tt"))
    }

    pub async fn work(&self, net: &Net, disk: &DiskCache, id: &str, series: bool) -> Result<Work, String> {
        kept(disk, &format!("film:1:{}:{series}:{id}", self.language), KEEP, async {
            let (film, series) = self.number(net, id, series).await?;
            let more = format!("&language={}&append_to_response=external_ids,{}", self.language, if series { "aggregate_credits,content_ratings" } else { "credits,release_dates" });
            let v = self.ask(net, &format!("{}/{film}", side(series)), &more).await?;
            let credits = v.get(if series { "aggregate_credits" } else { "credits" }).cloned().unwrap_or(Value::Null);
            // A name that is only known in its own script is asked for once more, in English.
            let strange = people(&credits).chain(many(&v, "created_by")).any(|p| text(p, "name").is_some_and(|n| foreign(&n)));
            let english = if strange { self.ask(net, &format!("{}/{film}/{}", side(series), if series { "aggregate_credits" } else { "credits" }), "&language=en").await.unwrap_or(Value::Null) } else { Value::Null };
            Ok(self.read_work(film, series, &v, &credits, &english))
        })
        .await
    }

    fn read_work(&self, film: u64, series: bool, v: &Value, credits: &Value, english: &Value) -> Work {
        let latin: HashMap<u64, String> = people(english).filter_map(|p| Some((p.get("id")?.as_u64()?, text(p, "name")?))).collect();
        let named = |p: &Value| {
            let n = text(p, "name")?;
            if !foreign(&n) {
                return Some(n);
            }
            let id = p.get("id").and_then(Value::as_u64)?;
            latin.get(&id).filter(|l| !foreign(l)).cloned().or(Some(n))
        };
        let someone = |p: &Value, role: Option<String>, maker: bool| Some(Person { name: named(p)?, role, photo: self.picture(text(p, "profile_path"), "w185"), film: p.get("id")?.as_u64(), maker });
        let hers = |p: &Value| p.get("gender").and_then(Value::as_u64) == Some(1);
        let crew = |jobs: &[&str], word: [&str; 2]| -> Vec<Person> {
            let mut found: Vec<(i64, &Value)> = many(credits, "crew")
                .filter_map(|p| {
                    let does = |j: &Value| text(j, "job").is_some_and(|j| jobs.contains(&j.as_str()));
                    let times = many(p, "jobs").filter(|j| does(j)).filter_map(|j| j.get("episode_count")?.as_i64()).sum::<i64>();
                    (does(p) || times > 0).then_some((times, p))
                })
                .collect();
            found.sort_by_key(|f| std::cmp::Reverse(f.0));
            found.into_iter().filter_map(|(_, p)| someone(p, Some(word[usize::from(hers(p))].into()), true)).collect()
        };
        let directors = crew(&["Director"], ["مخرج", "مخرجة"]);
        let writers = crew(&["Writer", "Screenplay", "Teleplay"], ["كاتب", "كاتبة"]);
        let mut makers: Vec<Person> = if series { many(v, "created_by").filter_map(|p| someone(p, Some(["صانع العمل", "صانعة العمل"][usize::from(hers(p))].into()), true)).collect() } else { directors.iter().take(4).cloned().collect() };
        if makers.is_empty() {
            makers = directors.iter().take(2).cloned().collect();
        }
        if makers.is_empty() {
            makers = writers.iter().take(3).cloned().collect();
        }
        let cast = many(credits, "cast").filter_map(|p| someone(p, text(p, "character").or_else(|| many(p, "roles").find_map(|r| text(r, "character"))).map(|c| c.replace("(voice)", "(صوت)")), false));
        let mut all: Vec<Person> = Vec::new();
        for p in makers.into_iter().chain(cast) {
            match all.iter_mut().find(|o| o.film == p.film) {
                // Who made it and plays in it too stands once, with both.
                Some(o) if o.maker && !p.maker => o.role = [o.role.take(), p.role].into_iter().flatten().reduce(|a, b| format!("{a}، {b}")),
                Some(_) => {}
                None => all.push(p),
            }
        }
        all.truncate(MANY);
        let name = text(v, if series { "name" } else { "title" }).map(tidy).unwrap_or_default();
        let told = arabic(&name).then(|| name.clone());
        let first = text(v, if series { "first_air_date" } else { "release_date" }).filter(|d| d.len() == 10);
        Work {
            film,
            series,
            imdb: v.get("external_ids").and_then(|e| text(e, "imdb_id")).or_else(|| text(v, "imdb_id")).filter(|i| i.starts_with("tt")),
            name: text(v, if series { "original_name" } else { "original_title" }).unwrap_or(name),
            arabic: told,
            about: text(v, "overview"),
            poster: self.picture(text(v, "poster_path"), "w500"),
            background: self.picture(text(v, "backdrop_path"), "w1280"),
            year: first.as_deref().map(|d| d[..4].to_string()),
            minutes: v.get("runtime").and_then(Value::as_i64).filter(|m| *m > 0),
            genres: many(v, "genres").filter_map(|g| text(g, "name")).collect(),
            rating: score(v, 10),
            age: age(v, series),
            directors: directors.iter().map(|p| p.name.clone()).collect(),
            facts: facts(v, series, first.as_deref(), &writers),
            people: all,
        }
    }

    pub async fn season(&self, net: &Net, disk: &DiskCache, film: u64, season: i32) -> Result<Vec<Part>, String> {
        kept(disk, &format!("season:1:{}:{film}:{season}", self.language), KEEP_SEASON, async {
            let v = self.ask(net, &format!("tv/{film}/season/{season}"), &format!("&language={}", self.language)).await?;
            Ok(many(&v, "episodes")
                .filter_map(|e| {
                    Some(Part {
                        number: i32::try_from(e.get("episode_number")?.as_i64()?).ok()?,
                        name: text(e, "name").map(tidy).filter(|n| !plain_number(n)),
                        about: text(e, "overview"),
                        picture: self.picture(text(e, "still_path"), "w780"),
                        minutes: e.get("runtime").and_then(Value::as_i64).filter(|m| *m > 0),
                        rating: score(e, 3),
                    })
                })
                .collect())
        })
        .await
    }
}

/// Some names come with marks that turn the direction of the line around them.
pub(crate) fn tidy(name: String) -> String {
    name.chars().filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).collect::<String>().trim().to_string()
}

/// What was asked before, or what `ask` brings, which is then kept. An old answer is better than none.
pub(crate) async fn kept<T: Serialize + DeserializeOwned>(disk: &DiskCache, key: &str, age: Duration, ask: impl std::future::Future<Output = Result<T, String>>) -> Result<T, String> {
    let old = |age| disk.get_newer(key, age).and_then(|b| serde_json::from_slice::<T>(&b).ok());
    if let Some(t) = old(age) {
        return Ok(t);
    }
    match ask.await {
        Ok(t) => {
            disk.put(key, &serde_json::to_vec(&t).unwrap_or_default());
            Ok(t)
        }
        Err(e) => old(Duration::MAX).ok_or(e),
    }
}

/// «tmdb:123», the way add-ons write it.
pub fn own_number(id: &str) -> Option<u64> {
    id.strip_prefix("tmdb:")?.split(':').next()?.parse().ok()
}

pub(crate) fn side(series: bool) -> &'static str {
    if series { "tv" } else { "movie" }
}

pub(crate) fn many<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> {
    v.get(k).and_then(Value::as_array).into_iter().flatten()
}

fn people(credits: &Value) -> impl Iterator<Item = &Value> {
    many(credits, "cast").chain(many(credits, "crew"))
}

/// A rating that enough people had a say in.
pub(crate) fn score(v: &Value, votes: u64) -> Option<f32> {
    let enough = v.get("vote_count").and_then(Value::as_u64)? >= votes;
    v.get("vote_average").and_then(Value::as_f64).filter(|r| enough && *r > 0.0).map(|r| (r * 10.0).round() as f32 / 10.0)
}

/// «الحلقة 4» or «Episode 4» is no name.
fn plain_number(name: &str) -> bool {
    let rest = ["الحلقة", "حلقة", "Episode", "第"].iter().find_map(|w| name.strip_prefix(w));
    rest.is_some_and(|r| r.trim().trim_end_matches('集').trim().chars().all(char::is_numeric))
}

fn age(v: &Value, series: bool) -> Option<String> {
    let lists = v.get(if series { "content_ratings" } else { "release_dates" })?;
    let of = |land: &str| {
        let l = many(lists, "results").find(|r| text(r, "iso_3166_1").as_deref() == Some(land))?;
        if series { text(l, "rating") } else { many(l, "release_dates").find_map(|d| text(d, "certification")) }
    };
    ["SA", "AE", "US", "GB"].into_iter().find_map(of)
}

fn money(v: &Value, k: &str) -> Option<String> {
    let n = v.get(k)?.as_f64().filter(|n| *n >= 10_000.0)?;
    let tidy = |x: f64| if x < 10.0 { format!("{x:.1}").trim_end_matches(".0").to_string() } else { format!("{x:.0}") };
    Some(match n {
        n if n >= 1e9 => format!("{} مليار دولار", format!("{:.2}", n / 1e9).trim_end_matches('0').trim_end_matches('.')),
        n if n >= 1e6 => format!("{} مليون دولار", tidy(n / 1e6)),
        n => format!("{} ألف دولار", tidy(n / 1e3)),
    })
}

fn tongue(code: &str) -> Option<&'static str> {
    const NAMES: &[(&str, &str)] = &[
        ("ar", "العربية"), ("en", "الإنجليزية"), ("ko", "الكورية"), ("ja", "اليابانية"), ("zh", "الصينية"), ("cn", "الكانتونية"), ("tr", "التركية"), ("fr", "الفرنسية"), ("es", "الإسبانية"), ("de", "الألمانية"),
        ("it", "الإيطالية"), ("hi", "الهندية"), ("ta", "التاميلية"), ("te", "التيلوغوية"), ("ml", "المالايالامية"), ("ur", "الأردية"), ("fa", "الفارسية"), ("ru", "الروسية"), ("pt", "البرتغالية"), ("th", "التايلاندية"),
        ("id", "الإندونيسية"), ("vi", "الفيتنامية"), ("tl", "الفلبينية"), ("nl", "الهولندية"), ("sv", "السويدية"), ("da", "الدنماركية"), ("no", "النرويجية"), ("fi", "الفنلندية"), ("is", "الآيسلندية"), ("pl", "البولندية"),
        ("cs", "التشيكية"), ("hu", "المجرية"), ("ro", "الرومانية"), ("el", "اليونانية"), ("uk", "الأوكرانية"), ("he", "العبرية"), ("ms", "الملايوية"), ("bn", "البنغالية"), ("ku", "الكردية"),
    ];
    NAMES.iter().find(|n| n.0 == code).map(|n| n.1)
}

pub(crate) fn land(code: &str) -> Option<&'static str> {
    const NAMES: &[(&str, &str)] = &[
        ("US", "الولايات المتحدة"), ("GB", "المملكة المتحدة"), ("SA", "السعودية"), ("EG", "مصر"), ("AE", "الإمارات"), ("KW", "الكويت"), ("LB", "لبنان"), ("SY", "سوريا"), ("JO", "الأردن"), ("IQ", "العراق"), ("QA", "قطر"),
        ("MA", "المغرب"), ("TN", "تونس"), ("DZ", "الجزائر"), ("KR", "كوريا الجنوبية"), ("JP", "اليابان"), ("CN", "الصين"), ("HK", "هونغ كونغ"), ("TW", "تايوان"), ("TR", "تركيا"), ("IN", "الهند"), ("PK", "باكستان"),
        ("IR", "إيران"), ("FR", "فرنسا"), ("DE", "ألمانيا"), ("ES", "إسبانيا"), ("IT", "إيطاليا"), ("CA", "كندا"), ("AU", "أستراليا"), ("NZ", "نيوزيلندا"), ("MX", "المكسيك"), ("BR", "البرازيل"), ("AR", "الأرجنتين"),
        ("CO", "كولومبيا"), ("RU", "روسيا"), ("UA", "أوكرانيا"), ("SE", "السويد"), ("NO", "النرويج"), ("DK", "الدنمارك"), ("FI", "فنلندا"), ("IS", "آيسلندا"), ("NL", "هولندا"), ("BE", "بلجيكا"), ("CH", "سويسرا"),
        ("AT", "النمسا"), ("IE", "أيرلندا"), ("PL", "بولندا"), ("CZ", "التشيك"), ("HU", "المجر"), ("RO", "رومانيا"), ("GR", "اليونان"), ("PT", "البرتغال"), ("TH", "تايلاند"), ("ID", "إندونيسيا"), ("PH", "الفلبين"),
        ("VN", "فيتنام"), ("MY", "ماليزيا"), ("SG", "سنغافورة"), ("ZA", "جنوب أفريقيا"),
    ];
    NAMES.iter().find(|n| n.0 == code).map(|n| n.1)
}

fn facts(v: &Value, series: bool, first: Option<&str>, writers: &[Person]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut say = |k: &str, w: Option<String>| {
        if let Some(w) = w.filter(|w| !w.is_empty()) {
            out.push((k.into(), w));
        }
    };
    let state = match text(v, "status").unwrap_or_default().as_str() {
        "Released" => "معروض",
        "Ended" => "انتهى",
        "Returning Series" => "مستمر",
        "Canceled" | "Cancelled" => "أُلغي",
        "In Production" => "قيد الإنتاج",
        "Post Production" => "في مراحله الأخيرة",
        "Planned" => "مخطط له",
        "Pilot" => "حلقة تجريبية",
        _ => "",
    };
    say("الحالة", Some(state.into()));
    say(if series { "بداية العرض" } else { "تاريخ العرض" }, first.map(crate::arabic::day));
    if series {
        let next = v.get("next_episode_to_air").and_then(|n| text(n, "air_date"));
        say("الحلقة القادمة", next.as_deref().map(crate::arabic::day));
        let count = |k: &str| v.get(k).and_then(Value::as_u64).filter(|n| *n > 0);
        say("عدد الحلقات", count("number_of_episodes").map(|n| n.to_string()));
        say("القناة", many(v, "networks").filter_map(|n| text(n, "name")).take(2).reduce(|a, b| format!("{a}، {b}")));
    }
    let lands: Vec<&str> = v.get(if series { "origin_country" } else { "production_countries" }).and_then(Value::as_array).into_iter().flatten().filter_map(|c| c.as_str().or_else(|| c.get("iso_3166_1")?.as_str())).filter_map(land).take(3).collect();
    say("البلد", Some(lands.join("، ")));
    say("اللغة الأصلية", text(v, "original_language").as_deref().and_then(tongue).map(String::from));
    say("الكتابة", Some(writers.iter().take(2).map(|p| p.name.clone()).collect::<Vec<_>>().join("، ")));
    if !series {
        say("الميزانية", money(v, "budget"));
        say("الإيرادات", money(v, "revenue"));
    }
    out
}

/// Puts what is known here into the page an add-on described. The add-on's own name of the work
/// stays: sources and the library know it by that.
pub fn enrich(d: &mut Details, w: &Work) {
    d.film = Some(w.film);
    d.imdb = d.imdb.take().or(w.imdb.clone());
    d.arabic = w.arabic.clone();
    let t = &mut d.title;
    let says = t.description.as_deref().is_some_and(arabic);
    if let Some(a) = w.about.as_ref().filter(|a| arabic(a) || t.description.is_none()).filter(|_| !says) {
        t.description = Some(a.clone());
    }
    t.background = t.background.take().or(w.background.clone());
    t.poster = t.poster.take().or(w.poster.clone());
    t.year = t.year.take().or(w.year.clone());
    t.rating = t.rating.take().or(w.rating.map(|r| format!("{r:.1}")));
    t.runtime = t.runtime.take().or(w.minutes.map(|m| format!("{m} min")));
    if t.genres.is_empty() {
        t.genres = w.genres.clone();
    }
    d.age = d.age.take().or(w.age.clone());
    if w.people.len() >= d.cast.len() {
        d.cast = w.people.clone();
    }
    if !w.directors.is_empty() {
        d.directors = w.directors.iter().take(4).cloned().collect();
    }
    d.facts = w.facts.clone();
}

/// A film no add-on knows still has its page.
pub fn page(w: &Work, id: &str) -> Details {
    let mut d = Details { title: Title { id: id.into(), kind: if w.series { "series" } else { "movie" }.into(), name: if foreign(&w.name) { w.arabic.clone().unwrap_or(w.name.clone()) } else { w.name.clone() }, ..Default::default() }, ..Default::default() };
    enrich(&mut d, w);
    d
}

/// The names, the stories and the lengths of one season's episodes. Gives back whether anything is new.
pub fn enrich_season(episodes: &mut [Episode], season: i32, parts: &[Part]) -> bool {
    let mut any = false;
    for e in episodes.iter_mut().filter(|e| e.season == season) {
        let Some(p) = parts.iter().find(|p| p.number == e.number) else { continue };
        let before = e.clone();
        if let Some(n) = p.name.as_ref().filter(|n| arabic(n) || plain_number(&e.title) || (foreign(&e.title) && !foreign(n))) {
            e.title = n.clone();
        }
        if let Some(a) = p.about.as_ref().filter(|a| arabic(a) || e.overview.is_none()) {
            e.overview = Some(a.clone());
        }
        e.picture = e.picture.take().or(p.picture.clone());
        e.minutes = e.minutes.or(p.minutes);
        e.rating = e.rating.or(p.rating);
        any |= before != *e;
    }
    any
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn films() -> Films {
        Films::new("abc123", "ar").unwrap()
    }

    #[test]
    fn a_film_with_everyone() {
        let v = json!({"title":"فورست غامب","original_title":"Forrest Gump","overview":"قصة رجل بسيط.","release_date":"1994-06-23","runtime":142,"budget":55000000,"revenue":1300000000,"status":"Released",
            "vote_average":8.46,"vote_count":28000,"original_language":"en","production_countries":[{"iso_3166_1":"US"}],"genres":[{"name":"دراما"}],"imdb_id":"tt0109830","backdrop_path":"/b.jpg",
            "release_dates":{"results":[{"iso_3166_1":"US","release_dates":[{"certification":""},{"certification":"PG-13"}]}]}});
        let c = json!({"cast":[{"id":31,"name":"توم هانكس","character":"Forrest Gump","profile_path":"/t.jpg"},{"id":5,"name":"周杰","character":""}],
            "crew":[{"id":24,"name":"روبرت زيميكس","job":"Director","gender":2},{"id":24,"name":"روبرت زيميكس","job":"Producer"},{"id":9,"name":"Eric Roth","job":"Screenplay"}]});
        let e = json!({"cast":[{"id":5,"name":"Zhou Jie"}]});
        let w = films().read_work(13, false, &v, &c, &e);
        let seen: Vec<_> = w.people.iter().map(|p| (p.name.as_str(), p.role.as_deref(), p.maker)).collect();
        assert_eq!(seen, [("روبرت زيميكس", Some("مخرج"), true), ("توم هانكس", Some("Forrest Gump"), false), ("Zhou Jie", None, false)]);
        assert_eq!(w.people[1].photo.as_deref(), Some("https://image.tmdb.org/t/p/w185/t.jpg"));
        assert_eq!((w.age.as_deref(), w.rating, w.imdb.as_deref()), (Some("PG-13"), Some(8.5), Some("tt0109830")));
        assert!(w.facts.contains(&("الميزانية".into(), "55 مليون دولار".into())) && w.facts.contains(&("الإيرادات".into(), "1.3 مليار دولار".into())));

        let mut d = Details { title: Title { id: "tt0109830".into(), kind: "movie".into(), name: "Forrest Gump".into(), description: Some("A simple man.".into()), rating: Some("8.8".into()), ..Default::default() }, cast: vec![Person { name: "Tom Hanks".into(), ..Default::default() }], ..Default::default() };
        enrich(&mut d, &w);
        assert_eq!((d.title.name.as_str(), d.arabic.as_deref(), d.title.rating.as_deref()), ("Forrest Gump", Some("فورست غامب"), Some("8.8")));
        assert_eq!(d.title.description.as_deref(), Some("قصة رجل بسيط."));
        assert_eq!((d.cast.len(), d.directors.len()), (3, 1));
    }

    #[test]
    fn a_series_and_its_season() {
        let v = json!({"name":"Dark Tide","original_name":"Dark Tide","created_by":[],"origin_country":["KR"],"status":"Returning Series"});
        let c = json!({"cast":[{"id":1,"name":"Bae Doona","roles":[{"character":"Maya"}]}],"crew":[{"id":2,"name":"A","gender":1,"jobs":[{"job":"Director","episode_count":2}]},{"id":3,"name":"B","jobs":[{"job":"Director","episode_count":8}]},{"id":4,"name":"C","jobs":[{"job":"Writer","episode_count":8}]}]});
        let w = films().read_work(7, true, &v, &c, &Value::Null);
        assert_eq!(w.people.iter().map(|p| p.role.as_deref().unwrap()).collect::<Vec<_>>(), ["مخرج", "مخرجة", "Maya"]);
        assert_eq!(w.arabic, None);
        let mut e = vec![Episode { season: 1, number: 1, title: "Pilot".into(), ..Default::default() }, Episode { season: 1, number: 2, title: "Episode 2".into(), ..Default::default() }, Episode { season: 2, number: 1, title: "Other".into(), ..Default::default() }];
        let parts = [Part { number: 1, name: Some("البداية".into()), minutes: Some(50), rating: Some(8.0), ..Default::default() }, Part { number: 2, name: Some("The Boat".into()), ..Default::default() }];
        assert!(enrich_season(&mut e, 1, &parts) && !enrich_season(&mut e, 1, &parts));
        assert_eq!(e.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["البداية", "The Boat", "Other"]);
        assert!(plain_number("الحلقة 12") && plain_number("第 3 集") && !plain_number("الحلقة الأخيرة"));
    }
}
