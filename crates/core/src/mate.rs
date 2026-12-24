//! «رفيق موج»: what is asked of the model, and what is made of its answers.

use crate::addon::{parse_page, search_rows, Manifest, DEFAULT_ADDONS};
use crate::details::Details;
use crate::model::Title;
use crate::net::Net;
use crate::translate::Trouble;
use serde_json::{json, Value};
use std::time::Duration;

/// The first is quick and enough; the others are for when it is busy or gone.
const MODELS: &[&str] = &["gemini-3.5-flash-lite", "gemini-flash-latest", "gemini-flash-lite-latest"];
/// The model names works on a line of its own after this word.
const WORKS: &str = "WORKS:";
const MOST_WORKS: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub mine: bool,
    pub text: String,
}

/// A work the model spoke of, before it is known whether there is such a thing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Named {
    pub title: String,
    pub year: Option<i32>,
    pub kind: String,
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub text: String,
    pub works: Vec<Named>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Riddle {
    pub ask: String,
    pub options: Vec<String>,
    pub right: usize,
    pub why: String,
}

const MANNER: &str = "أنت «رفيق موج»، مساعد عربي ودود داخل تطبيق لمشاهدة الأفلام والمسلسلات. \
    اكتب بالعربية الفصحى السهلة وباختصار ووضوح، وبصيغة لا تخاطب مذكراً ولا مؤنثاً. \
    لا تختلق معلومة، وإن لم تكن متأكداً فقل ذلك صراحة. \
    لا تكشف أي حدث من القصة إلا إذا طُلب الكشف بوضوح. \
    اكتب نصاً عادياً بلا رموز تنسيق ولا عناوين ولا روابط، ويمكن بدء بنود القائمة بشرطة. \
    عند اقتراح أعمال أو تسميتها جواباً عن سؤال، اختم الرد بسطر واحد يبدأ بكلمة WORKS: تليها مصفوفة JSON بهذا الشكل: \
    WORKS: [{\"title\":\"العنوان الإنجليزي الرسمي\",\"year\":2010,\"type\":\"movie أو series\",\"why\":\"سبب قصير جداً بالعربية\"}] \
    ولا تكتب هذا السطر إن لم تقترح أعمالاً، ولا تذكره في كلامك.";

/// What the model is told of the one it speaks to: nothing but names of works.
pub fn general(taste: &[String], today: &str) -> String {
    let mut out = format!("{MANNER}\nتاريخ اليوم: {today}.");
    if !taste.is_empty() {
        out += &format!("\nأعمال شوهدت أو حُفظت مؤخراً، ولا يُقترح شيء منها: {}.", taste.join("، "));
    }
    out
}

pub fn about(d: &Details, today: &str) -> String {
    let t = &d.title;
    let mut out = format!("{MANNER}\nتاريخ اليوم: {today}.\nالحديث عن هذا العمل: {}", t.name);
    if let Some(y) = &t.year {
        out += &format!(" ({y})");
    }
    out += if t.kind == "series" { "، وهو مسلسل." } else { "، وهو فيلم." };
    let mut line = |name: &str, what: String| {
        if !what.is_empty() {
            out.push_str(&format!("\n{name}: {what}"));
        }
    };
    line("المعرّف في IMDb", if t.id.starts_with("tt") { t.id.clone() } else { String::new() });
    line("التصنيفات", t.genres.join("، "));
    line("صُنّاعه", d.directors.join("، "));
    line("الممثلون", d.cast.iter().filter(|p| !p.maker).take(14).map(|p| p.role.as_ref().map_or(p.name.clone(), |r| format!("{} بدور {r}", p.name))).collect::<Vec<_>>().join("، "));
    line("الوصف", t.description.as_deref().unwrap_or("").chars().take(1200).collect());
    out
}

/// The talk about someone instead of a work.
pub fn about_person(h: &crate::person::Human, today: &str) -> String {
    let mut out = format!("{MANNER}\nتاريخ اليوم: {today}.\nالحديث عن هذا الشخص: {}", h.name);
    let mut line = |name: &str, what: String| {
        if !what.is_empty() {
            out.push_str(&format!("\n{name}: {what}"));
        }
    };
    line("المهنة", h.jobs.join("، "));
    line("تاريخ الميلاد", h.born.clone().unwrap_or_default());
    line("تاريخ الوفاة", h.died.clone().unwrap_or_default());
    line("مكان الميلاد", [h.place.clone(), h.land.clone()].into_iter().flatten().collect::<Vec<_>>().join("، "));
    line("من الأعمال", h.works.iter().take(20).map(|w| format!("{} ({})", w.title.name, w.title.year.as_deref().unwrap_or("?"))).collect::<Vec<_>>().join("، "));
    line("السيرة", h.about.as_deref().unwrap_or("").chars().take(1500).collect());
    out
}

pub const LIFE: &str = "عرّف بهذا الشخص ومسيرته الفنية: البدايات والمحطات المهمة والأسلوب، في خمسة إلى ثمانية أسطر.";
pub const BEST: &str = "ما أشهر أعمال هذا الشخص وأهمها؟ سمِّ ستة، مع سطر قصير عن الدور في كل منها بدون كشف للأحداث.";
pub const BEGIN: &str = "من أين يُبدأ في مشاهدة أعمال هذا الشخص؟ سمِّ ثلاثة أعمال مرتبة، مع سبب كل منها بدون كشف للأحداث.";
pub const TRIVIA: &str = "اذكر خمس معلومات طريفة وموثّقة عن هذا الشخص، في سطر لكل منها. وتُترك الشائعات والحياة الخاصة.";

// The questions that are ready to be asked.
pub const SUMMARY: &str = "اكتب نبذة قصيرة وممتعة عن القصة بدون أي كشف للأحداث، في أربعة إلى ستة أسطر.";
pub const WHY: &str = "لماذا قد يُستمتع بهذا العمل؟ اذكر نقاط قوته وأجواءه ولمن يناسب، وما قد لا يعجب فيه، بدون كشف للأحداث.";
pub const SIMILAR: &str = "اقترح ستة أعمال تشبهه، مع سطر واحد يمهّد لها.";
pub const PEOPLE: &str = "عرّف بأبرز الممثلين وصُنّاع العمل: سطران عن كل واحد وأشهر أعماله، بدون كشف للأحداث.";
pub const ENDING: &str = "يُطلب كشف الأحداث: اشرح نهاية هذا العمل بوضوح، ماذا حدث في الختام وما معناه، وما الأسئلة التي بقيت مفتوحة وأبرز التفسيرات لها.";
pub const MAKING: &str = "احكِ أبرز ما جرى خلف كواليس هذا العمل: كيف بدأت فكرته، وصعوبات تصويره، وتفاصيل لا يعرفها كثيرون، مما هو موثّق فقط، بدون كشف للأحداث.";
pub const PLACES: &str = "أين صُوّر هذا العمل؟ اذكر أهم المواقع الحقيقية والمدن وما صُوّر في كل منها، وما كان منها استوديو، بدون كشف للأحداث.";
pub const MUSIC: &str = "حدّث عن موسيقى هذا العمل: من ألّفها، وأبرز المقطوعات والأغاني المستعملة فيه، وما يميزها.";
pub const BOOK: &str = "هل هذا العمل مأخوذ عن كتاب أو قصة أو أحداث حقيقية؟ إن كان كذلك فما أبرز الفروق بين الأصل والعمل، بدون كشف للنهاية. وإن لم يكن فقل ذلك باختصار.";
pub const FAMILY: &str = "هل يناسب هذا العمل المشاهدة العائلية؟ اذكر العمر المناسب وما فيه من عنف أو رعب أو مشاهد أو ألفاظ غير مناسبة، بوضوح وإيجاز وبدون كشف للأحداث.";

pub fn recap(season: i32, episode: i32) -> String {
    format!("وصلت المشاهدة إلى الموسم {season} الحلقة {episode}. لخّص أحداث المسلسل من بدايته حتى نهاية هذه الحلقة فقط في نقاط مرتبة، لتُستعاد القصة قبل المتابعة. يُمنع ذكر أي حدث بعدها.")
}

/// Only the episode before, for the one who comes back after some days.
pub fn previously(season: i32, episode: i32) -> String {
    format!("اكتب ملخص «سابقاً في…»: لخّص أحداث الموسم {season} الحلقة {episode} وحدها في أربع إلى ست نقاط قصيرة تذكّر بأهم ما حدث فيها. يُمنع ذكر أي حدث من الحلقة التي بعدها أو ما يليها.")
}

pub fn quote(kind: &str, words: &str) -> String {
    let place = if kind == "series" { "الموسم والحلقة والدقيقة التقريبية" } else { "الدقيقة التقريبية" };
    format!("أين قيلت هذه العبارة أو ما يشبهها في هذا العمل: «{words}»؟ أجب باختصار: {place}، ومن قالها ولمن، وسياقها في سطر واحد بلا كشف لما بعدها. وإن لم تكن متأكداً، أو لم تكن العبارة من هذا العمل، فقل ذلك صراحة ولا تخمّن.")
}

/// Someone in the story, as far as it may be told.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Character {
    pub name: String,
    pub actor: String,
    pub about: String,
}

/// Who is who, and nothing that is not known yet at `reached`.
pub fn characters(d: &Details, reached: Option<(i32, i32)>) -> String {
    let limit = match reached {
        _ if d.title.kind != "series" => "اكتفِ بما يُعرف عن الشخصية في أول ربع ساعة من الفيلم.".to_string(),
        None => "لم تبدأ المشاهدة بعد: اكتفِ بما يُعرف في الحلقة الأولى.".to_string(),
        Some((s, e)) => format!("تمت المشاهدة حتى الموسم {s} الحلقة {e}: لا تذكر شيئاً يحدث بعدها، ولا شخصية لم تظهر حتى ذلك الحين."),
    };
    let cast: Vec<String> = d.cast.iter().filter(|p| !p.maker).take(16).map(|p| p.role.as_ref().map_or(p.name.clone(), |r| format!("{} بدور {r}", p.name))).collect();
    let cast = if cast.is_empty() { String::new() } else { format!("الممثلون: {}.\n", cast.join("، ")) };
    format!("اكتب دليل شخصيات بلا كشف للأحداث. {limit}\n{cast}اختر أهم الشخصيات، اثنتي عشرة على الأكثر، والأهم أولاً. لكل شخصية سطر واحد بالعربية الفصحى: من هي وما علاقتها بالبقية، بلا مصائر ولا تطورات ولا مفاجآت. اكتب اسم الممثل كما في القائمة تماماً. أعد JSON فقط: [{{\"name\":\"اسم الشخصية بلغته\",\"actor\":\"\",\"about\":\"\"}}]")
}

pub fn read_characters(text: &str) -> Vec<Character> {
    let Some(inner) = text.find('[').and_then(|a| text.rfind(']').filter(|b| *b > a).map(|b| &text[a..=b])) else { return Vec::new() };
    let v: Value = serde_json::from_str(inner).unwrap_or(Value::Null);
    let word = |c: &Value, k: &str| plain(c.get(k).and_then(Value::as_str).unwrap_or(""));
    v.as_array().into_iter().flatten().map(|c| Character { name: word(c, "name"), actor: word(c, "actor"), about: word(c, "about") }).filter(|c| !c.name.is_empty() && !c.about.is_empty()).take(12).collect()
}

/// Whether two spellings are of one person.
pub fn same_name(a: &str, b: &str) -> bool {
    !a.is_empty() && loose(a) == loose(b)
}

pub fn moment(place: Option<(i32, i32)>, at: &str, line: &str) -> String {
    let place = place.map_or(String::new(), |(s, e)| format!("الموسم {s} الحلقة {e}، "));
    let line = if line.is_empty() { String::new() } else { format!(" والعبارة المكتوبة الآن: «{line}».") };
    format!("العرض متوقف الآن عند: {place}الدقيقة {at}.{line} لا تذكر أي شيء يحدث بعد هذه اللحظة.")
}

pub const HAPPENING: &str = "ماذا يحدث الآن في القصة؟ وضّح الموقف الحالي ومن أطرافه ولماذا وصلت الأمور إلى هنا.";
pub const SO_FAR: &str = "لخّص ما فات من البداية حتى هذه اللحظة فقط، في نقاط قصيرة مرتبة.";
pub const WHO: &str = "هذه لقطة من اللحظة الحالية. من الشخصيات الظاهرة فيها؟ استعن بقائمة الممثلين والأدوار أعلاه وبسياق المشهد، واذكر لكل شخصية اسمها ومن يؤدي دورها وصلتها بالقصة حتى الآن. وما لا يمكن الجزم به فقل إنه غير مؤكد.";
pub const WHERE: &str = "هذه لقطة من اللحظة الحالية. أين تدور أحداث هذا المشهد داخل القصة، وأين صُوّر في الواقع إن كان ذلك معروفاً؟ وما لا يمكن الجزم به فقل إنه غير مؤكد.";

pub fn describe(words: &str) -> String {
    format!("يُبحث عن فيلم أو مسلسل أو أنمي بهذا الوصف: «{words}». اكتب سطراً أو سطرين عن أقرب عمل، ثم سمِّ حتى ثمانية أعمال حقيقية هي الأقرب، والأكثر تطابقاً أولاً.")
}

pub const PICTURE: &str = "هذه صورة أو لقطة من فيلم أو مسلسل أو أنمي، أو ملصق له. ما العمل؟ سمِّ حتى أربعة أعمال مرتبة من الأرجح، ووضّح باختصار ما دلّ على الأول.";

/// The moods of «ماذا يُشاهَد الليلة؟»: its name, the kinds that fit it, and how it is told to the companion.
pub const MOODS: &[(&str, &[&str], &str)] = &[
    ("خفيف ومضحك", &["comedy", "animation", "family"], "شيء خفيف ومضحك"),
    ("أكشن وحماس", &["action", "adventure", "thriller"], "أكشن وحماس"),
    ("رعب وتشويق", &["horror", "thriller", "mystery"], "رعب وتشويق"),
    ("رومانسي", &["romance", "drama"], "رومانسي"),
    ("دراما عميقة", &["drama", "history", "war", "crime"], "دراما عميقة ومؤثرة"),
    ("عائلي", &["family", "animation", "adventure"], "مناسب للعائلة"),
];

/// How many works are asked for: a few more than are shown, for those that are not found and for «غيره».
const ASKED: usize = 8;

/// Asks freely, from all that the model knows. `wishes` is the first wish and what was changed about it since.
pub fn tonight(wishes: &[String], kind: &str, seen: &[String], told: &[String], today: &str) -> String {
    let kind = match kind {
        "movie" => "أفلام فقط",
        "series" => "مسلسلات فقط",
        _ => "أفلام أو مسلسلات",
    };
    let first = wishes.first().map_or("", String::as_str);
    let changes = if wishes.len() < 2 { String::new() } else { format!("ثم طُلب تعديل الاقتراحات بالترتيب: {}. تُراعى التعديلات مع الطلب الأول، وإن كان الأخير طلباً مستقلاً فيؤخذ وحده.\n", wishes[1..].iter().map(|w| format!("«{w}»")).collect::<Vec<_>>().join("، ")) };
    let not = |label: &str, list: &[String]| if list.is_empty() { String::new() } else { format!("{label}: {}.\n", list.join("، ")) };
    format!(
        "المطلوب لهذه الليلة: «{first}»، والنوع: {kind}. تاريخ اليوم {today}.\n{changes}{}{}اقترح {ASKED} أعمال حقيقية صدرت فعلاً، والأنسب أولاً، ولا يلزم أن تكون مشهورة. أعد JSON فقط: [{{\"title\":\"العنوان الإنجليزي الرسمي\",\"year\":2010,\"type\":\"movie أو series\",\"why\":\"سبب قصير بالعربية الفصحى بلا كشف للأحداث\"}}]",
        not("شوهد مؤخراً ولا يُقترح", seen),
        not("اقتُرح من قبل ولا يُعاد", told),
    )
}

/// The works of an answer that is nothing but a list.
pub fn read_picks(text: &str) -> Vec<Named> {
    works(text)
}

/// Without the companion's key: what fits the mood best, the better rated first, and others on another day.
/// The first five are for showing, and the rest for whoever wants another.
pub fn by_mood(mood: usize, from: &[Title], turn: usize) -> Vec<Title> {
    let Some((_, wanted, _)) = MOODS.get(mood) else { return Vec::new() };
    let mut fit: Vec<(usize, i32, &Title)> = from
        .iter()
        .filter_map(|t| {
            let n = wanted.iter().filter(|w| t.genres.iter().any(|g| g.to_lowercase().contains(**w))).count();
            let rate = t.rating.as_deref().and_then(|r| r.parse::<f64>().ok()).unwrap_or(0.0);
            (n > 0).then_some((n, (rate * 10.0) as i32, t))
        })
        .collect();
    fit.sort_by_key(|f| std::cmp::Reverse((f.0, f.1)));
    fit.truncate(25);
    if fit.is_empty() {
        return Vec::new();
    }
    let from = (turn * 5) % fit.len();
    (0..fit.len()).map(|i| fit[(from + i) % fit.len()].2.clone()).collect()
}

pub fn verdict(a: &Details, b: &Details) -> String {
    let say = |d: &Details| {
        let t = &d.title;
        format!("«{}» ({}، {}، {})", t.name, if t.kind == "series" { "مسلسل" } else { "فيلم" }, t.year.as_deref().unwrap_or("?"), t.genres.join("/"))
    };
    format!("قارن بين {} و{} في القصة والأجواء والإيقاع ولمن يناسب كل منهما، بلا كشف للأحداث، ثم أيهما يُبدأ به ولماذا. اكتب خمسة أسطر على الأكثر، ولا تكتب سطر WORKS.", say(a), say(b))
}

pub fn riddles(of: &str) -> String {
    format!("ضع اختباراً ممتعاً من خمسة أسئلة عن {of}، متدرجة من السهل إلى الصعب، وكل سؤال له أربعة خيارات قصيرة وإجابة واحدة صحيحة مؤكدة. لا تكشف نهاية القصة. أعد JSON فقط: [{{\"q\":\"\",\"options\":[\"\",\"\",\"\",\"\"],\"right\":0,\"why\":\"معلومة قصيرة\"}}]")
}

/// Takes away the signs that models write for bold and lists.
fn plain(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let mut l = line.trim().replace("**", "").replace("__", "").replace('`', "");
        l = l.trim_start_matches('#').trim_start().to_string();
        if let Some(rest) = l.strip_prefix("* ").or_else(|| l.strip_prefix("- ")).or_else(|| l.strip_prefix("• ")) {
            l = format!("•  {}", rest.trim());
        }
        // One empty line between two parts is enough.
        if !l.is_empty() || out.last().is_some_and(|p| !p.is_empty()) {
            out.push(l);
        }
    }
    out.join("\n").trim().to_string()
}

fn works(list: &str) -> Vec<Named> {
    let Some(inner) = list.find('[').and_then(|a| list.rfind(']').filter(|b| *b > a).map(|b| &list[a..=b])) else { return Vec::new() };
    let v: Value = serde_json::from_str(inner).unwrap_or(Value::Null);
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| {
            let word = |k: &str| w.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
            let year = w.get("year").and_then(|y| y.as_i64().or_else(|| y.as_str()?.get(..4)?.parse().ok())).map(|y| y as i32).filter(|y| (1880..2100).contains(y));
            let kind = if matches!(word("type").as_str(), "series" | "tv" | "anime" | "show") { "series" } else { "movie" };
            Some(Named { title: word("title"), year, kind: kind.into(), why: word("why") }).filter(|n| !n.title.is_empty())
        })
        .take(MOST_WORKS)
        .collect()
}

pub fn read(text: &str) -> Answer {
    match text.rfind(WORKS) {
        Some(at) => Answer { text: plain(text[..at].trim_end().trim_end_matches("```").trim_end_matches("**")), works: works(&text[at + WORKS.len()..]) },
        None => Answer { text: plain(text), works: Vec::new() },
    }
}

pub fn read_riddles(text: &str) -> Vec<Riddle> {
    let Some(inner) = text.find('[').and_then(|a| text.rfind(']').filter(|b| *b > a).map(|b| &text[a..=b])) else { return Vec::new() };
    let v: Value = serde_json::from_str(inner).unwrap_or(Value::Null);
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let options: Vec<String> = r.get("options")?.as_array()?.iter().filter_map(|o| o.as_str().map(plain)).collect();
            let right = r.get("right")?.as_u64()? as usize;
            (options.len() >= 2 && right < options.len()).then(|| Riddle { ask: plain(r.get("q").and_then(Value::as_str).unwrap_or("")), options, right, why: plain(r.get("why").and_then(Value::as_str).unwrap_or("")) })
        })
        .filter(|r| !r.ask.is_empty())
        .collect()
}

pub struct Question<'a> {
    pub manner: &'a str,
    pub before: &'a [Said],
    pub ask: &'a str,
    /// A JPEG in base64.
    pub picture: Option<&'a str>,
    /// May look things up; for questions that were typed.
    pub search: bool,
    pub json: bool,
}

fn body(q: &Question, search: bool) -> Value {
    let mut talk: Vec<Value> = q.before.iter().map(|s| json!({ "role": if s.mine { "user" } else { "model" }, "parts": [{ "text": s.text }] })).collect();
    let mut parts = Vec::new();
    if let Some(p) = q.picture {
        parts.push(json!({ "inline_data": { "mime_type": "image/jpeg", "data": p } }));
    }
    parts.push(json!({ "text": q.ask }));
    talk.push(json!({ "role": "user", "parts": parts }));
    let mut out = json!({ "systemInstruction": { "parts": [{ "text": q.manner }] }, "contents": talk, "generationConfig": { "temperature": if q.json { 0.4 } else { 0.7 } } });
    if q.json {
        out["generationConfig"]["responseMimeType"] = json!("application/json");
    }
    if search {
        out["tools"] = json!([{ "google_search": {} }]);
    }
    out
}

/// The model's own words, whole.
pub async fn ask(net: &Net, server: &str, secret: &str, q: &Question<'_>) -> Result<String, Trouble> {
    let mut trouble = Trouble::Other("no answer".into());
    for model in MODELS {
        let mut search = q.search;
        for _ in 0..2 {
            let headers = [("x-goog-api-key", secret.to_string())];
            let address = format!("{server}/v1beta/models/{model}:generateContent");
            let b = body(q, search);
            let got = tokio::time::timeout(Duration::from_secs(70), net.exchange(&address, &headers, Some(&b))).await;
            let (status, bytes) = match got {
                Ok(Ok(a)) => a,
                Ok(Err((e, _))) => {
                    trouble = Trouble::Other(e);
                    break;
                }
                Err(_) => {
                    trouble = Trouble::Busy;
                    break;
                }
            };
            if status == 200 {
                let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
                let parts = v.pointer("/candidates/0/content/parts").and_then(Value::as_array);
                let said: String = parts.into_iter().flatten().filter(|p| p.get("thought").is_none()).filter_map(|p| p.get("text")?.as_str()).collect();
                if !said.trim().is_empty() {
                    return Ok(said);
                }
                trouble = Trouble::Other("an empty answer".into());
                break;
            }
            let said = String::from_utf8_lossy(&bytes).to_string();
            if search && matches!(status, 400 | 403 | 429) && !said.contains("API key") && !said.contains("location is not supported") {
                // Looking things up has a share of its own, and not every key has it.
                search = false;
                continue;
            }
            trouble = crate::translate::trouble(status, &said);
            if matches!(trouble, Trouble::Place | Trouble::Refused) {
                return Err(trouble);
            }
            break;
        }
    }
    Err(trouble)
}

fn loose(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

fn year_of(t: &Title) -> Option<i32> {
    t.year.as_deref()?.get(..4)?.parse().ok()
}

/// How well a found title is the one that was named; none when it is another.
fn fits(n: &Named, t: &Title) -> Option<i32> {
    let (a, b) = (loose(&n.title), loose(&t.name));
    let off = match (n.year, year_of(t)) {
        (Some(x), Some(y)) => (x - y).abs(),
        _ => 1,
    };
    let same = a == b;
    let near = !same && a.chars().count() > 3 && b.chars().count() > 3 && (a.contains(&b) || b.contains(&a));
    ((same && off <= 3) || (near && off <= 1)).then_some(off * 2 + near as i32)
}

/// Looks for a named work where titles are searched, so that it can be opened. What is not found is left out:
/// a model may name a work that does not exist.
pub async fn find(net: &Net, addons: &[Manifest], n: &Named) -> Option<Title> {
    let mut urls: Vec<(String, String)> = search_rows(addons, &n.title).into_iter().map(|r| (r.kind, r.url)).collect();
    let base = DEFAULT_ADDONS[0].trim_end_matches("/manifest.json");
    for k in ["movie", "series"] {
        let url = format!("{base}/catalog/{k}/top/search={}.json", crate::addon::encode(&n.title));
        if !urls.iter().any(|u| u.1 == url) {
            urls.push((k.into(), url));
        }
    }
    // The kind that was said first; models mix them up at times.
    urls.sort_by_key(|u| u.0 != n.kind);
    let mut asked = 0;
    for (_, url) in urls {
        if asked == 5 {
            break;
        }
        asked += 1;
        let Ok(Ok(text)) = tokio::time::timeout(Duration::from_secs(8), net.text(&url)).await else { continue };
        let list = parse_page(&text, 20).unwrap_or_default();
        if let Some(t) = list.into_iter().filter_map(|t| Some((fits(n, &t)?, t))).min_by_key(|x| x.0) {
            return Some(t.1);
        }
    }
    None
}

/// Works whose names have these words, to choose one from.
pub async fn hits(net: &Net, addons: &[Manifest], words: &str) -> Vec<Title> {
    let mut urls: Vec<String> = search_rows(addons, words).into_iter().map(|r| r.url).take(4).collect();
    let base = DEFAULT_ADDONS[0].trim_end_matches("/manifest.json");
    for k in ["movie", "series"] {
        let url = format!("{base}/catalog/{k}/top/search={}.json", crate::addon::encode(words));
        if !urls.contains(&url) {
            urls.push(url);
        }
    }
    let tasks: Vec<_> = urls
        .into_iter()
        .map(|u| {
            let net = net.clone();
            tokio::spawn(async move { tokio::time::timeout(Duration::from_secs(8), net.text(&u)).await.ok()?.ok().and_then(|t| parse_page(&t, 12).ok()) })
        })
        .collect();
    let mut out: Vec<Title> = Vec::new();
    for t in tasks {
        for t in t.await.ok().flatten().unwrap_or_default() {
            if !out.iter().any(|o| o.id == t.id) {
                out.push(t);
            }
        }
    }
    // Those called exactly so stand first.
    let asked = loose(words);
    out.sort_by_key(|t| loose(&t.name) != asked);
    out.truncate(18);
    out
}

// ---------------------------------------------------------------- a subtitle in Arabic

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub time: String,
    pub words: String,
}

/// The lines of an SRT or WebVTT file.
pub fn cues(text: &str) -> Vec<Cue> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(l) = lines.next() {
        let Some((from, to)) = l.split_once("-->") else { continue };
        // WebVTT may leave the hour out, and writes a point where SRT writes a comma.
        let clean = |t: &str| {
            let t = t.split_whitespace().next().unwrap_or("").replace('.', ",");
            if t.matches(':').count() == 1 { format!("00:{t}") } else { t }
        };
        let mut words = Vec::new();
        while let Some(n) = lines.peek() {
            if n.trim().is_empty() || n.contains("-->") {
                break;
            }
            words.push(lines.next().unwrap_or("").trim().to_string());
        }
        let words = words.join("\n");
        if !words.is_empty() {
            out.push(Cue { time: format!("{} --> {}", clean(from), clean(to)), words });
        }
    }
    out
}

pub fn srt(cues: &[Cue]) -> String {
    cues.iter().enumerate().map(|(i, c)| format!("{}\n{}\n{}\n", i + 1, c.time, c.words)).collect::<Vec<_>>().join("\n")
}

/// So many lines are put into Arabic by one question.
pub const LINES: usize = 70;

fn lines_question(part: &[Cue], work: &str) -> String {
    let list: Vec<String> = part.iter().map(|c| c.words.replace('\n', " / ")).collect();
    format!(
        "هذه أسطر ترجمة مرئية متتابعة من «{work}». انقلها إلى عربية فصيحة سلسة كما في الترجمات المحترفة: قصيرة وطبيعية، بلا زيادة ولا حذف، مع مراعاة السياق بين الأسطر. \
         أعد مصفوفة JSON فقط فيها {} نصاً بالترتيب نفسه، نص واحد لكل سطر ولا تدمج الأسطر. العلامة « / » تعني سطراً جديداً داخل النص، وتُترك الوسوم مثل <i> كما هي.\n\n{}",
        list.len(),
        serde_json::to_string(&list).unwrap_or_default()
    )
}

/// One part in Arabic; the lines that came back wrong in number are asked for again in halves.
pub async fn arabic(net: &Net, server: &str, secret: &str, part: &[Cue], work: &str) -> Result<Vec<Cue>, Trouble> {
    let mut left: Vec<&[Cue]> = vec![part];
    let mut out = Vec::new();
    let mut tries = 0;
    while let Some(p) = left.pop() {
        tries += 1;
        let ask_for = lines_question(p, work);
        let said = ask(net, server, secret, &Question { manner: "أنت مترجم أفلام محترف.", before: &[], ask: &ask_for, picture: None, search: false, json: true }).await?;
        let list: Vec<String> = said.find('[').and_then(|a| serde_json::from_str(&said[a..=said.rfind(']')?]).ok()).unwrap_or_default();
        if list.len() == p.len() {
            out.extend(p.iter().zip(list).map(|(c, w)| Cue { time: c.time.clone(), words: w.replace(" / ", "\n").trim().to_string() }));
        } else if p.len() > 8 && tries < 8 {
            let (a, b) = p.split_at(p.len() / 2);
            left.push(b);
            left.push(a);
        } else {
            // Better a line in its own language than one at the wrong moment.
            out.extend(p.iter().cloned());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_cleaned_and_its_works_are_taken() {
        let a = read("### جواب\n\n\n**عمل** رائع:\n* أول\n- ثانٍ\n\nWORKS: [{\"title\":\"Dark\",\"year\":\"2017\",\"type\":\"tv\",\"why\":\"غموض\"},{\"title\":\"\"},{\"title\":\"Heat\",\"year\":1995,\"type\":\"movie\"}]\n");
        assert_eq!(a.text, "جواب\n\nعمل رائع:\n•  أول\n•  ثانٍ");
        assert_eq!(a.works.iter().map(|w| (w.title.as_str(), w.year, w.kind.as_str())).collect::<Vec<_>>(), [("Dark", Some(2017), "series"), ("Heat", Some(1995), "movie")]);
        assert!(read("بلا أعمال").works.is_empty() && read("WORKS: لا شيء").works.is_empty());
        let r = read_riddles("```json\n[{\"q\":\"من؟\",\"options\":[\"أ\",\"ب\"],\"right\":1,\"why\":\"لأن\"},{\"q\":\"؟\",\"options\":[\"أ\"],\"right\":4}]\n```");
        assert_eq!((r.len(), r[0].right), (1, 1));
    }

    #[test]
    fn tonight_is_chosen_from_what_is_there() {
        let t = |id: &str, genre: &str, rating: &str| Title { id: id.into(), kind: "movie".into(), name: id.into(), genres: vec![genre.into()], rating: Some(rating.into()), ..Default::default() };
        let from = [t("a", "Comedy", "6.1"), t("b", "Horror", "9.0"), t("c", "Comedy", "8.2")];
        assert_eq!(by_mood(0, &from, 0).iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["c", "a"]);
        assert!(by_mood(3, &from, 0).is_empty() && by_mood(99, &from, 0).is_empty());
        let p = read_picks("ها هي: [{\"title\":\"Heat\",\"year\":1995,\"type\":\"movie\",\"why\":\"مشوّق\"},{\"title\":\"\"}] انتهى");
        assert_eq!(p.iter().map(|p| (p.title.as_str(), p.year, p.why.as_str())).collect::<Vec<_>>(), [("Heat", Some(1995), "مشوّق")]);
        assert!(read_picks("لا شيء").is_empty() && read_picks("][").is_empty());
        let ask = tonight(&["رعب".into(), "أقصر".into()], "movie", &[], &["Heat".into()], "2026-12-24");
        assert!(ask.contains("«رعب»") && ask.contains("«أقصر»") && ask.contains("Heat") && !ask.contains("شوهد مؤخراً"));
    }

    #[test]
    fn characters_are_told_only_so_far() {
        let mut d = Details::default();
        d.title.kind = "series".into();
        assert!(characters(&d, Some((2, 5))).contains("الموسم 2 الحلقة 5") && characters(&d, None).contains("الحلقة الأولى"));
        let c = read_characters("[{\"name\":\"Maya\",\"actor\":\"Layla\",\"about\":\"أخت آدم\"},{\"name\":\"X\",\"about\":\"\"}]");
        assert_eq!(c, [Character { name: "Maya".into(), actor: "Layla".into(), about: "أخت آدم".into() }]);
        assert!(same_name("Layla  Haddad", "layla haddad") && !same_name("", ""));
    }

    #[test]
    fn a_named_work_is_told_from_others() {
        let n = Named { title: "The Office".into(), year: Some(2005), ..Default::default() };
        let t = |name: &str, year: &str| Title { name: name.into(), year: Some(year.into()), ..Default::default() };
        assert!(fits(&n, &t("The Office", "2005–2013")).is_some() && fits(&n, &t("The Office", "2001–2003")).is_none());
        assert!(fits(&n, &t("The Office US", "2005")) > fits(&n, &t("The Office", "2005")));
        assert!(fits(&n, &t("Office Space", "2005")).is_none());
    }

    #[test]
    fn subtitles_are_taken_apart_and_put_together() {
        let c = cues("WEBVTT\n\n1\n01:02.500 --> 01:04.000 align:start\nHello\nthere\n\n00:01:05.000 --> 00:01:06.000\nBye\n");
        assert_eq!(c[0], Cue { time: "00:01:02,500 --> 00:01:04,000".into(), words: "Hello\nthere".into() });
        assert_eq!(cues(&srt(&c)), c);
        let q = Question { manner: "m", before: &[Said { mine: false, text: "x".into() }], ask: "q", picture: Some("AA"), search: true, json: false };
        let b = body(&q, true);
        assert_eq!((b["contents"][0]["role"].as_str(), b["contents"][1]["parts"][0]["inline_data"]["data"].as_str(), b["tools"].is_array()), (Some("model"), Some("AA"), true));
    }
}
