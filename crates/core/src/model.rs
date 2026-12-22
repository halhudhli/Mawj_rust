use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One film or series as a catalog describes it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Title {
    pub id: String,
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub logo: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub year: Option<String>,
    #[serde(default)]
    pub rating: Option<String>,
    #[serde(default)]
    pub runtime: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
}

impl Title {
    pub fn key(&self) -> String {
        format!("{}:{}", self.kind, self.id)
    }

    /// Reads one entry of `metas`; an entry without an id, a type or a name is not usable.
    pub fn from_json(v: &Value) -> Option<Title> {
        let id = text(v, "id")?;
        let kind = text(v, "type")?;
        let name = text(v, "name")?;
        let genres = ["genres", "genre"]
            .iter()
            .find_map(|k| v.get(*k).and_then(Value::as_array))
            .map(|a| a.iter().filter_map(plain).collect())
            .unwrap_or_default();
        Some(Title {
            id,
            kind,
            name,
            poster: text(v, "poster"),
            background: text(v, "banner")
                .or_else(|| text(v, "background"))
                .or_else(|| text(v, "landscapePoster")),
            logo: text(v, "logo"),
            description: text(v, "description"),
            year: text(v, "releaseInfo").or_else(|| text(v, "year")),
            rating: text(v, "imdbRating"),
            runtime: text(v, "runtime"),
            genres,
        })
    }
}

/// Add-ons are loose with types: a year may arrive as a number, an absent field as null or "".
fn plain(v: &Value) -> Option<String> {
    let s = match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!s.is_empty()).then_some(s)
}

pub(crate) fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(plain)
}

/// One row of a page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub key: String,
    pub title: String,
    pub kind: String,
    pub items: Vec<Title>,
}
