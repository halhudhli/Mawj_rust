//! «الخطوط»: one for the headings, one for the text, and one for English words.

use crate::{later, App, Face, Sea};
use serde::{Deserialize, Serialize};
use slint::fontique_012::{fontique, shared_collection};
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// Which of the three is being chosen.
const HEADINGS: usize = 0;
const TEXT: usize = 1;
const ENGLISH: usize = 2;
/// Headings and text together.
const BOTH: usize = 3;
const SAME: &str = "same";
const MOST_BYTES: u64 = 20 << 20;

macro_rules! face {
    ($n:literal) => {
        include_bytes!(concat!("../faces/", $n, ".ttf"))
    };
}

struct Built {
    id: &'static str,
    name: &'static str,
    arabic: bool,
    files: &'static [&'static [u8]],
}

static BUILT: &[Built] = &[
    Built { id: "amiri", name: "أميري", arabic: true, files: &[face!("Amiri-Regular"), include_bytes!("../ui/fonts/Amiri-Bold.ttf")] },
    Built { id: "plex", name: "بلكس", arabic: true, files: &[include_bytes!("../ui/fonts/PlexArabic-Regular.ttf"), include_bytes!("../ui/fonts/PlexArabic-SemiBold.ttf")] },
    Built { id: "tajawal", name: "تجوّل", arabic: true, files: &[face!("Tajawal-Regular"), face!("Tajawal-Bold")] },
    Built { id: "almarai", name: "المراعي", arabic: true, files: &[face!("Almarai-Regular"), face!("Almarai-Bold")] },
    Built { id: "cairo", name: "القاهرة", arabic: true, files: &[face!("Cairo-Regular"), face!("Cairo-Bold")] },
    Built { id: "katibeh", name: "كاتبة", arabic: true, files: &[face!("Katibeh-Regular")] },
    Built { id: "barlow", name: "Barlow", arabic: false, files: &[face!("Barlow-Regular"), face!("Barlow-Bold")] },
    Built { id: "poppins", name: "Poppins", arabic: false, files: &[face!("Poppins-Regular"), face!("Poppins-Bold")] },
    Built { id: "lato", name: "Lato", arabic: false, files: &[face!("Lato-Regular"), face!("Lato-Bold")] },
    Built { id: "ubuntu", name: "Ubuntu", arabic: false, files: &[face!("Ubuntu-Regular"), face!("Ubuntu-Bold")] },
];

static SEALED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/sealed"));

/// A font the owner brought from a file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Own {
    id: String,
    name: String,
    arabic: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Chosen {
    of: [String; 3],
    own: Vec<Own>,
}

impl Default for Chosen {
    fn default() -> Self {
        Chosen { of: ["amiri".into(), "plex".into(), SAME.into()], own: Vec::new() }
    }
}

struct Known {
    id: String,
    name: String,
    arabic: bool,
    family: fontique::FamilyId,
    /// Kept to give the English font a new name with every change; see `apply`.
    files: Vec<fontique::Blob<u8>>,
}

impl Default for Faces {
    fn default() -> Self {
        Faces { chosen: Chosen::default(), known: Vec::new(), system: Vec::new(), part: BOTH, change: 0, wait: Timer::default() }
    }
}

pub struct Faces {
    chosen: Chosen,
    known: Vec<Known>,
    /// The tablet's own fonts, for signs that none of ours has.
    system: Vec<fontique::FamilyId>,
    part: usize,
    change: u32,
    wait: Timer,
}

fn family(id: &str) -> String {
    format!("Mawj {id}")
}

fn register(name: &str, files: &[fontique::Blob<u8>]) -> Option<fontique::FamilyId> {
    let mut all = shared_collection();
    let named = fontique::FontInfoOverride { family_name: Some(name), ..Default::default() };
    files.iter().filter_map(|f| all.register_fonts(f.clone(), Some(named)).first().map(|r| r.0)).last()
}

/// Undoes what the build did to the parts that must not lie readable in the app.
pub fn unlocked(data: &[u8]) -> Vec<u8> {
    let mut k = 0x9e37_79b9_7f4a_7c15u64;
    data.iter()
        .map(|b| {
            k ^= k << 13;
            k ^= k >> 7;
            k ^= k << 17;
            b ^ k as u8
        })
        .collect()
}

/// One letter of every script the app may meet; a tablet font that has it can write the script.
const SCRIPTS: &str = "中あア한ЖΩאकকਕકକகకಕമකกລမកაԱአ";

/// The tablet's own fonts, one for each script. The drawing library finds them by a list in the
/// system that some makers write in their own way, and then draws boxes; so they are looked for here.
fn tablet_fonts() -> Vec<fontique::FamilyId> {
    let places: Vec<std::path::PathBuf> = match std::env::var_os("MAWJ_FONTS") {
        Some(p) => std::env::split_paths(&p).collect(),
        None if cfg!(target_os = "android") => ["/system/fonts", "/product/fonts", "/system_ext/fonts", "/vendor/fonts"].iter().map(Into::into).collect(),
        None => Vec::new(),
    };
    let mut files: Vec<std::path::PathBuf> = places.iter().filter_map(|p| std::fs::read_dir(p).ok()).flatten().flatten().map(|e| e.path()).collect();
    // Plain faces first: a thin or a serif one is taken only when there is no other.
    files.sort_by_key(|p| {
        let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let odd = ["serif", "mono", "italic", "bold", "thin", "light", "black", "condensed", "clock", "emoji", "medium"].iter().filter(|w| n.contains(**w)).count();
        (odd, !n.contains("noto"), n)
    });
    let mut left: Vec<char> = SCRIPTS.chars().collect();
    let mut out = Vec::new();
    for path in files {
        if left.is_empty() {
            break;
        }
        // SAFETY: the system's fonts do not change while the app runs.
        let Some(data) = std::fs::File::open(&path).ok().and_then(|f| unsafe { memmap2::Mmap::map(&f) }.ok()) else { continue };
        let before = left.len();
        if let Ok(f) = ttf_parser::Face::parse(&data, 0) {
            left.retain(|c| f.glyph_index(*c).is_none());
        }
        if left.len() < before {
            let mut all = shared_collection();
            if let Some(r) = all.register_fonts(fontique::Blob::new(Arc::new(data)), None).first() {
                out.push(r.0);
            }
        }
    }
    out
}

/// How far down a font's letters must go, in parts of their size, to stand in the middle of their line.
fn shift(data: &[u8]) -> f32 {
    let Ok(f) = ttf_parser::Face::parse(data, 0) else { return 0.0 };
    let Some(alef) = f.glyph_index('ا').and_then(|g| f.glyph_bounding_box(g)) else { return 0.0 };
    let (up, down) = (f.ascender() as f32, -f.descender() as f32);
    let middle_of_line = (up + down) / 2.0;
    let middle_of_letters = up - alef.y_max as f32 / 2.0;
    (middle_of_line - middle_of_letters) / f.units_per_em() as f32
}

fn unsealed() -> Vec<fontique::Blob<u8>> {
    let data = unlocked(SEALED);
    let (mut rest, mut out) = (&data[..], Vec::new());
    while let Some((size, more)) = rest.split_first_chunk::<4>() {
        let Some((file, after)) = more.split_at_checked(u32::from_le_bytes(*size) as usize) else { break };
        out.push(fontique::Blob::new(Arc::new(file.to_vec())));
        rest = after;
    }
    out
}

/// The font's own name, and whether it can write Arabic. Nothing when it is not a font we can draw.
fn read(data: &[u8]) -> Option<(String, bool)> {
    let f = ttf_parser::Face::parse(data, 0).ok()?;
    let arabic = "ابتجحدرسصطعفقكلمنهوي".chars().all(|c| f.glyph_index(c).is_some());
    if !arabic && !"aehnorstAEHNORST".chars().all(|c| f.glyph_index(c).is_some()) {
        return None;
    }
    let named = |id: u16| f.names().into_iter().filter(|n| n.name_id == id).find_map(|n| n.to_string()).filter(|n| !n.trim().is_empty());
    Some((named(16).or_else(|| named(1)).unwrap_or_default(), arabic))
}

fn is_arabic(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\u{0600}'..='\u{06ff}' | '\u{0750}'..='\u{077f}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'))
}

pub fn wire(ui: &crate::MainWindow, app: &mut App) {
    let f = &mut app.faces;
    f.chosen = std::fs::read(app.dir.join("faces.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    f.system = shared_collection().generic_families(fontique::GenericFamily::SystemUi).collect();
    f.system.extend(shared_collection().generic_families(fontique::GenericFamily::SansSerif));
    // Our own signs come first, then the tablet's fonts for the rest of the world's scripts.
    let began = std::time::Instant::now();
    let signs = register(&family("signs"), &[fontique::Blob::new(Arc::new(face!("Signs")))]);
    let found = tablet_fonts();
    log::info!("tablet fonts: {} in {:?}", found.len(), began.elapsed());
    f.system.splice(0..0, signs.into_iter().chain(found));
    let sealed = unsealed();
    if let [text, regular, bold] = &sealed[..] {
        f.meet("thm", "ثمانية", true, vec![text.clone()]);
        f.meet("thmd", "ثمانية للعناوين", true, vec![regular.clone(), bold.clone()]);
    }
    for b in BUILT {
        f.meet(b.id, b.name, b.arabic, b.files.iter().map(|d| fontique::Blob::new(Arc::new(*d))).collect());
    }
    for o in f.chosen.own.clone() {
        if let Ok(data) = std::fs::read(app.dir.join("faces").join(&o.id)) {
            f.meet(&o.id, &o.name, o.arabic, vec![data.into()]);
        }
    }
    // A name written in English takes the English font even where headings are drawn.
    ui.global::<Sea>().on_face(|text, heading, english| if english.is_empty() || is_arabic(&text) { heading } else { english });
    ui.on_faces_part(|i| later(move |app| app.faces_part(i as usize)));
    ui.on_faces_pick(|id| later(move |app| app.faces_pick(&id)));
    ui.on_faces_add(|| later(|app| app.faces_add()));
    ui.on_faces_drop(|id| later(move |app| app.faces_drop(&id)));
    app.faces_apply();
}

impl Faces {
    fn meet(&mut self, id: &str, name: &str, arabic: bool, files: Vec<fontique::Blob<u8>>) -> bool {
        let Some(family) = register(&family(id), &files) else { return false };
        self.known.push(Known { id: id.into(), name: name.into(), arabic, family, files });
        true
    }

    fn find(&self, part: usize) -> Option<&Known> {
        let usual = Chosen::default();
        self.known.iter().find(|k| k.id == self.chosen.of[part]).or_else(|| self.known.iter().find(|k| k.id == usual.of[part]))
    }
}

impl App {
    fn faces_apply(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        self.faces.change += 1;
        let f = &self.faces;
        let (Some(heading), Some(text)) = (f.find(HEADINGS), f.find(TEXT)) else { return };
        // Whatever a font lacks is looked for here, in this order: Arabic beside an English font first.
        let mut all = shared_collection();
        all.set_generic_families(fontique::GenericFamily::SystemUi, [text.family].into_iter().chain(f.system.iter().copied()));
        let english = f.find(ENGLISH).filter(|k| k.id != SAME).map(|k| {
            // Lines already laid out are redone only when their font's name changes, so every change gets a new one.
            let name = format!("Mawj English {}", f.change);
            register(&name, &k.files);
            name
        });
        let sea = ui.global::<Sea>();
        sea.set_serif(family(&heading.id).into());
        sea.set_shift(heading.files.last().map_or(0.0, |b| shift(b.data())));
        sea.set_sans(english.clone().unwrap_or_else(|| family(&text.id)).into());
        sea.set_english(english.clone().unwrap_or_default().into());
        ui.set_faces_line(format!("العناوين: {}، النصوص: {}، الإنجليزية: {}", heading.name, text.name, f.find(ENGLISH).map_or("خط النصوص", |k| k.name.as_str())).into());
        self.faces_show();
    }

    fn faces_show(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let f = &self.faces;
        let id = |part| f.find(part).map_or(SAME, |k| k.id.as_str());
        let now = match f.part {
            // Marked only when one font really is everywhere.
            BOTH if id(HEADINGS) != id(TEXT) => "",
            BOTH => id(TEXT),
            p => id(p),
        };
        let mut list = Vec::new();
        if f.part == ENGLISH {
            list.push(Face { id: SAME.into(), name: "مثل الخط العربي".into(), family: family(&f.find(TEXT).map_or("plex".into(), |k| k.id.clone())).into(), arabic: false, own: false, chosen: now == SAME });
        }
        list.extend(f.known.iter().filter(|k| k.arabic == (f.part != ENGLISH)).map(|k| Face {
            id: k.id.as_str().into(),
            name: k.name.as_str().into(),
            family: family(&k.id).into(),
            arabic: k.arabic,
            own: f.chosen.own.iter().any(|o| o.id == k.id),
            chosen: k.id == now,
        }));
        ui.set_faces_now(f.part as i32);
        ui.set_faces(ModelRc::new(VecModel::from(list)));
    }

    fn faces_save(&self) {
        let (path, chosen) = (self.dir.join("faces.json"), self.faces.chosen.clone());
        self.rt.spawn_blocking(move || mawj_core::cache::write_whole(&path, &serde_json::to_vec(&chosen).unwrap_or_default()));
    }

    fn faces_part(&mut self, part: usize) {
        self.faces.part = part.min(BOTH);
        self.faces_show();
    }

    fn faces_pick(&mut self, id: &str) {
        let of = &mut self.faces.chosen.of;
        if self.faces.part == BOTH {
            of[HEADINGS] = id.to_string();
            of[TEXT] = id.to_string();
        } else {
            of[self.faces.part] = id.to_string();
        }
        self.faces_apply();
        self.faces_save();
    }

    fn faces_drop(&mut self, id: &str) {
        let f = &mut self.faces;
        f.chosen.own.retain(|o| o.id != id);
        f.known.retain(|k| k.id != id);
        let usual = Chosen::default();
        for (now, first) in f.chosen.of.iter_mut().zip(usual.of) {
            if now == id {
                *now = first;
            }
        }
        let _ = std::fs::remove_file(self.dir.join("faces").join(id));
        self.faces_apply();
        self.faces_save();
        self.toast("أُزيل الخط");
    }

    fn faces_add(&mut self) {
        let place = self.dir.join("picked");
        let _ = std::fs::remove_dir_all(&place);
        if !crate::tablet::pick_file(&place) {
            self.toast("تعذّر فتح الملفات على هذا الجهاز");
            return;
        }
        // The file window belongs to the system; what was picked is copied into our folder and looked for here.
        self.faces.wait.start(TimerMode::Repeated, Duration::from_millis(400), || {
            crate::with_app(|app| {
                let place = app.dir.join("picked");
                if place.join("done").exists() {
                    app.faces.wait.stop();
                    app.faces_picked(&place);
                    let _ = std::fs::remove_dir_all(&place);
                }
            })
        });
    }

    fn faces_picked(&mut self, place: &Path) {
        let file = place.join("file");
        let Ok(about) = std::fs::metadata(&file) else { return };
        let data = if about.len() <= MOST_BYTES { std::fs::read(&file).unwrap_or_default() } else { Vec::new() };
        let Some((name, arabic)) = read(&data) else {
            self.toast("هذا الملف ليس خطاً يمكن استخدامه، ويلزم أن يكون TTF أو OTF");
            return;
        };
        if let Some(had) = self.faces.known.iter().find(|k| k.files.iter().any(|b| b.data() == data.as_slice())).map(|k| k.id.clone()) {
            self.faces_take(&had);
            self.toast("هذا الخط موجود، وقد اختير");
            return;
        }
        let n = self.faces.chosen.own.iter().filter_map(|o| o.id.strip_prefix("own-")?.parse::<u32>().ok()).max().unwrap_or(0) + 1;
        let id = format!("own-{n}");
        let name = if name.is_empty() { format!("خط {n}") } else { name };
        let kept = std::fs::create_dir_all(self.dir.join("faces")).is_ok() && std::fs::write(self.dir.join("faces").join(&id), &data).is_ok();
        if !kept || !self.faces.meet(&id, &name, arabic, vec![data.into()]) {
            self.toast("تعذّر حفظ الخط");
            return;
        }
        self.faces.chosen.own.push(Own { id: id.clone(), name: name.clone(), arabic });
        self.faces_take(&id);
        self.toast(&format!("أُضيف خط «{name}»"));
    }

    /// Chooses a font where it belongs: an English one is of no use for Arabic headings.
    fn faces_take(&mut self, id: &str) {
        let Some(arabic) = self.faces.known.iter().find(|k| k.id == id).map(|k| k.arabic) else { return };
        if arabic == (self.faces.part == ENGLISH) {
            self.faces.part = if arabic { BOTH } else { ENGLISH };
        }
        self.faces_pick(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_font_is_what_it_is_said_to_be() {
        for b in BUILT {
            for f in b.files {
                assert_eq!(read(f).map(|r| r.1), Some(b.arabic), "{}", b.id);
            }
        }
        assert!(read(b"not a font").is_none());
        assert!(is_arabic("Mawj موج") && !is_arabic("Ashfall 2"));
        assert!(SEALED.is_empty() || unsealed().len() == 3);
        for f in unsealed() {
            assert_eq!(read(f.data()).map(|r| r.1), Some(true));
        }
    }
}
