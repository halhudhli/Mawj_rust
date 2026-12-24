//! Subtitles from add-ons: found, fetched and turned into plain UTF-8 before the player sees them.

use crate::addon::Manifest;
use crate::cache::{name_for, write_whole};
use crate::model::text;
use crate::net::Net;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Always asked, as in the original app: Arabic subtitles from OpenSubtitles.
pub const BUILT_IN: &str = "https://opensubtitlesv3-pro.dexter21767.com/eyJsYW5ncyI6WyJhcmFiaWMiXSwic291cmNlIjoiYWxsIiwiYWlUcmFuc2xhdGVkIjp0cnVlLCJhdXRvQWRqdXN0bWVudCI6ZmFsc2V9";

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub url: String,
    pub language: String,
    pub from: String,
}

/// "ara", "Arabic" and "ar-SA" are one language.
pub fn language(raw: &str) -> String {
    let low = raw.trim().to_lowercase();
    let head = low.split(['-', '_', ' ']).next().unwrap_or("");
    let code = match head {
        "ara" | "arabic" | "عربي" | "العربية" => "ar",
        "eng" | "english" => "en",
        "fre" | "fra" | "french" => "fr",
        "ger" | "deu" | "german" => "de",
        "spa" | "spanish" => "es",
        "ita" | "italian" => "it",
        "por" | "pob" | "portuguese" => "pt",
        "rus" | "russian" => "ru",
        "tur" | "turkish" => "tr",
        "jpn" | "japanese" => "ja",
        "kor" | "korean" => "ko",
        "chi" | "zho" | "chinese" => "zh",
        "hin" | "hindi" => "hi",
        "per" | "fas" | "persian" => "fa",
        "urd" | "urdu" => "ur",
        "dut" | "nld" => "nl",
        "heb" => "he",
        "ind" => "id",
        "swe" => "sv",
        "nor" | "nob" => "no",
        "dan" => "da",
        "fin" => "fi",
        "pol" => "pl",
        "gre" | "ell" => "el",
        "rum" | "ron" => "ro",
        "ukr" => "uk",
        "vie" => "vi",
        "tha" => "th",
        "cze" | "ces" => "cs",
        "hun" => "hu",
        "" | "und" | "unknown" => "und",
        other => other,
    };
    code.to_string()
}

pub fn language_name(code: &str) -> String {
    match code {
        "ar" => "العربية",
        "en" => "الإنجليزية",
        "fr" => "الفرنسية",
        "de" => "الألمانية",
        "es" => "الإسبانية",
        "it" => "الإيطالية",
        "pt" => "البرتغالية",
        "ru" => "الروسية",
        "tr" => "التركية",
        "ja" => "اليابانية",
        "ko" => "الكورية",
        "zh" => "الصينية",
        "hi" => "الهندية",
        "fa" => "الفارسية",
        "ur" => "الأردية",
        "nl" => "الهولندية",
        "he" => "العبرية",
        "id" => "الإندونيسية",
        "sv" => "السويدية",
        "no" => "النرويجية",
        "da" => "الدنماركية",
        "fi" => "الفنلندية",
        "pl" => "البولندية",
        "el" => "اليونانية",
        "ro" => "الرومانية",
        "uk" => "الأوكرانية",
        "vi" => "الفيتنامية",
        "th" => "التايلاندية",
        "cs" => "التشيكية",
        "hu" => "المجرية",
        "und" => "غير محددة",
        other => return other.to_uppercase(),
    }
    .to_string()
}

fn parse(from: &str, body: &str) -> Vec<Found> {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    v.get("subtitles")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let said = ["lang", "language", "languageCode", "locale", "label"].iter().find_map(|k| text(s, k)).unwrap_or_default();
            Some(Found { url: text(s, "url").filter(|u| u.starts_with("http"))?, language: language(&said), from: from.to_string() })
        })
        .collect()
}

/// Every add-on at once, ten seconds each; one that fails simply adds nothing.
pub async fn find(net: &Net, addons: &[Manifest], kind: &str, id: &str) -> Vec<Found> {
    let mut asked: Vec<(String, String)> =
        addons.iter().filter(|m| m.offers("subtitles", kind, id)).map(|m| (m.name.clone(), m.address("subtitles", kind, id))).collect();
    if id.starts_with("tt") && !asked.iter().any(|a| a.1.starts_with(BUILT_IN)) {
        asked.push(("OpenSubtitles".into(), format!("{BUILT_IN}/subtitles/{}/{}.json", crate::addon::encode(kind), crate::addon::encode(id))));
    }
    let tasks: Vec<_> = asked
        .into_iter()
        .map(|(name, url)| {
            let net = net.clone();
            tokio::spawn(async move {
                match tokio::time::timeout(Duration::from_secs(10), net.text(&url)).await {
                    Ok(Ok(b)) => parse(&name, &b),
                    _ => Vec::new(),
                }
            })
        })
        .collect();
    let mut out: Vec<Found> = Vec::new();
    for t in tasks {
        for f in t.await.unwrap_or_default() {
            if !out.iter().any(|o| o.url == f.url) {
                out.push(f);
            }
        }
    }
    out
}

/// The encodings a subtitle can be read in by hand; the first lets Mawj decide.
pub const ENCODINGS: &[(&str, &str)] = &[("", "تلقائي"), ("windows-1256", "Windows-1256 (عربي)"), ("utf-8", "UTF-8"), ("iso-8859-6", "ISO-8859-6 (عربي)"), ("utf-16le", "UTF-16"), ("windows-1252", "Windows-1252 (لاتيني)")];

/// Text in whatever encoding it came. Old Arabic files are Windows-1256.
pub fn decode(bytes: &[u8], language: &str) -> String {
    if let Some((enc, _)) = encoding_rs::Encoding::for_bom(bytes) {
        return enc.decode(bytes).0.into_owned();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return mended(s);
    }
    let arabic = encoding_rs::WINDOWS_1256.decode(bytes).0;
    if language == "ar" || mostly_arabic(&arabic) {
        return arabic.into_owned();
    }
    encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned()
}

fn mostly_arabic(s: &str) -> bool {
    let (mut letters, mut arabic) = (0, 0);
    for c in s.chars().take(8000).filter(|c| c.is_alphabetic()) {
        letters += 1;
        arabic += ('\u{600}'..='\u{6ff}').contains(&c) as usize;
    }
    letters > 20 && arabic * 10 >= letters * 3
}

/// Arabic that was once read as Latin letters and saved again: «ÇáÓáÇã».
fn mended(s: &str) -> String {
    let odd = s.chars().filter(|c| ('\u{c0}'..='\u{ff}').contains(c)).count();
    if odd > 40 && odd * 3 > s.chars().filter(|c| c.is_alphabetic()).count() {
        let (bytes, _, lost) = encoding_rs::WINDOWS_1252.encode(s);
        let back = encoding_rs::WINDOWS_1256.decode(&bytes).0;
        if !lost && mostly_arabic(&back) {
            return back.into_owned();
        }
    }
    s.to_string()
}

/// A subtitle picked from the tablet's own files, also inside a ZIP as the subtitle sites give it.
/// It is kept in `dir`, since what was picked is only lent.
pub fn from_file(picked: &[u8], dir: &Path) -> Result<Found, String> {
    let inside = if picked.starts_with(b"PK\x03\x04") { Some(unpack(picked).ok_or("لا توجد ترجمة داخل الملف")?) } else { None };
    let bytes = inside.as_deref().unwrap_or(picked);
    let words = decode(bytes, "");
    if !words.contains("-->") && !words.contains("[Script Info]") {
        return Err("هذا الملف ليس ترجمة".into());
    }
    let language = if mostly_arabic(&words) { "ar" } else { "und" };
    let sum = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3));
    let path = dir.join(format!("own-{sum:016x}"));
    write_whole(&path, bytes).map_err(|e| e.to_string())?;
    Ok(Found { url: format!("file://{}", path.display()), language: language.into(), from: "ملف من الجهاز".into() })
}

/// The largest subtitle in a ZIP.
fn unpack(z: &[u8]) -> Option<Vec<u8>> {
    let two = |at: usize| Some(u16::from_le_bytes(z.get(at..at + 2)?.try_into().ok()?) as usize);
    let four = |at: usize| Some(u32::from_le_bytes(z.get(at..at + 4)?.try_into().ok()?) as usize);
    let end = z.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let (count, mut at) = (two(end + 10)?, four(end + 16)?);
    let mut best: Option<(usize, usize, usize, usize)> = None;
    for _ in 0..count {
        if z.get(at..at + 4)? != b"PK\x01\x02" {
            return None;
        }
        let (way, small, large) = (two(at + 10)?, four(at + 20)?, four(at + 24)?);
        let name = String::from_utf8_lossy(z.get(at + 46..at + 46 + two(at + 28)?)?).to_lowercase();
        if [".srt", ".ass", ".ssa", ".vtt"].iter().any(|e| name.ends_with(e)) && large <= 16 << 20 && best.is_none_or(|b| large > b.2) {
            best = Some((way, small, large, four(at + 42)?));
        }
        at += 46 + two(at + 28)? + two(at + 30)? + two(at + 32)?;
    }
    let (way, small, large, at) = best?;
    let data = at + 30 + two(at + 26)? + two(at + 28)?;
    let packed = z.get(data..data.checked_add(small)?)?;
    match way {
        0 => Some(packed.to_vec()),
        8 => {
            let mut out = Vec::new();
            std::io::Read::read_to_end(&mut std::io::Read::take(flate2::read::DeflateDecoder::new(packed), large as u64 + 1), &mut out).ok()?;
            Some(out)
        }
        _ => None,
    }
}

/// Fetches one subtitle and leaves it in `dir` as UTF-8, named by its kind so the player reads it right.
pub async fn fetch(net: &Net, dir: &Path, f: &Found, encoding: &str) -> Result<PathBuf, String> {
    // One kept with a download is already here.
    let bytes = match f.url.strip_prefix("file://") {
        Some(p) => std::fs::read(p).map_err(|e| e.to_string())?,
        None => net.get(&f.url, 8 << 20).await?,
    };
    let words = match encoding_rs::Encoding::for_label(encoding.as_bytes()) {
        Some(e) => e.decode(&bytes).0.into_owned(),
        None => decode(&bytes, &f.language),
    };
    let head: String = words.chars().take(400).collect();
    let kind = if head.contains("[Script Info]") {
        "ass"
    } else if head.trim_start().starts_with("WEBVTT") {
        "vtt"
    } else if words.contains("-->") {
        "srt"
    } else {
        return Err("الملف ليس ترجمة".into());
    };
    let path = dir.join(format!("{}.{kind}", name_for(&f.url)));
    write_whole(&path, words.as_bytes()).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_the_tablet() {
        let dir = std::env::temp_dir().join(format!("mawj-own-{}", std::process::id()));
        let line = "1\n00:00:01,000 --> 00:00:02,000\nالسلام عليكم ورحمة الله وبركاته، كيف الحال اليوم؟\n";
        let old = encoding_rs::WINDOWS_1256.encode(line).0.into_owned();
        let f = from_file(&old, &dir).unwrap();
        assert_eq!(f.language, "ar");
        assert_eq!(std::fs::read(f.url.strip_prefix("file://").unwrap()).unwrap(), old);
        // One file, squeezed, written by hand.
        let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut e, line.as_bytes()).unwrap();
        let packed = e.finish().unwrap();
        let sizes = [(packed.len() as u32).to_le_bytes(), (line.len() as u32).to_le_bytes()].concat();
        let mut z = [b"PK\x03\x04\x14\0\0\0\x08\0\0\0\0\0\0\0\0\0".as_slice(), &sizes, b"\x05\0\0\0a.srt", &packed].concat();
        let at = z.len() as u32;
        z.extend([b"PK\x01\x02\x14\0\x14\0\0\0\x08\0\0\0\0\0\0\0\0\0".as_slice(), &sizes, b"\x05\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0a.srt"].concat());
        z.extend([b"PK\x05\x06\0\0\0\0\x01\0\x01\0".as_slice(), &51u32.to_le_bytes(), &at.to_le_bytes(), b"\0\0"].concat());
        assert_eq!(unpack(&z).as_deref(), Some(line.as_bytes()));
        assert_eq!(from_file(&z, &dir).unwrap().language, "ar");
        for n in 0..z.len() {
            let _ = unpack(&z[..n]);
        }
        assert!(from_file(b"PK\x03\x04 nothing", &dir).is_err());
        assert!(from_file(b"just words", &dir).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn arabic_in_every_encoding() {
        let line = "1\n00:00:01,000 --> 00:00:02,000\nالسلام عليكم ورحمة الله وبركاته، كيف الحال اليوم يا صديقي؟\n";
        let old = encoding_rs::WINDOWS_1256.encode(line).0.into_owned();
        assert_eq!(decode(line.as_bytes(), ""), line);
        assert_eq!(decode(&old, "ar"), line);
        assert_eq!(decode(&old, ""), line);
        let wrong = encoding_rs::WINDOWS_1252.decode(&old).0.into_owned();
        assert_eq!(decode(wrong.as_bytes(), ""), line);
        assert_eq!(decode("Déjà vu, garçon".as_bytes(), ""), "Déjà vu, garçon");
        assert_eq!(decode(b"caf\xe9", "fr"), "café");
        assert_eq!(language("ar-SA"), "ar");
        assert_eq!(language("Arabic"), "ar");
    }
}
