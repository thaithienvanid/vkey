//! Reads a method from TOML. `build.rs` compiles this file and `spec.rs` too, for the built-in
//! methods.

use super::spec::{MarkRules, MethodSpec, ToneOp};
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use serde::Deserialize;
use smol_str::SmolStr;

#[derive(Deserialize)]
struct RawMethod {
    id: String,
    name: String,
    #[serde(default)]
    standalone_w_to_u_horn: bool,
    #[serde(default)]
    bracket_shortcuts: bool,
    tones: BTreeMap<String, ToneOp>,
    marks: RawMarks,
}

#[derive(Deserialize)]
struct RawMarks {
    #[serde(default)]
    circumflex_same_key: Vec<String>,
    #[serde(default)]
    circumflex_keys: Vec<String>,
    #[serde(default)]
    horn_keys: Vec<String>,
    #[serde(default)]
    breve_keys: Vec<String>,
    #[serde(default)]
    stroke_same_key: bool,
    #[serde(default)]
    stroke_keys: Vec<String>,
}

fn parse_single_char(s: &str) -> Result<char, String> {
    let mut chars = s.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphanumeric() => Ok(c.to_ascii_lowercase()),
        // Everything else ends a word before it could change it.
        (Some(c), None) => Err(format!("the key {c:?} is not a letter or a digit")),
        _ => Err(format!("expected single character key, got {s:?}")),
    }
}

fn parse_char_list(list: Vec<String>) -> Result<Vec<char>, String> {
    list.into_iter().map(|s| parse_single_char(&s)).collect()
}

impl MethodSpec {
    pub fn from_toml(src: &str) -> Result<Self, String> {
        let raw: RawMethod = toml::from_str(src).map_err(|e| format!("{e}"))?;
        let mut tones = Vec::with_capacity(raw.tones.len());
        for (k, op) in raw.tones {
            tones.push((parse_single_char(&k)?, op));
        }
        let method = MethodSpec {
            id: SmolStr::new(raw.id),
            name: SmolStr::new(raw.name),
            standalone_w_to_u_horn: raw.standalone_w_to_u_horn,
            bracket_shortcuts: raw.bracket_shortcuts,
            tones,
            marks: MarkRules {
                circumflex_same_key: parse_char_list(raw.marks.circumflex_same_key)?,
                circumflex_keys: parse_char_list(raw.marks.circumflex_keys)?,
                horn_keys: parse_char_list(raw.marks.horn_keys)?,
                breve_keys: parse_char_list(raw.marks.breve_keys)?,
                stroke_same_key: raw.marks.stroke_same_key,
                stroke_keys: parse_char_list(raw.marks.stroke_keys)?,
            },
        };
        method.validate()?;
        Ok(method)
    }

    /// Refuse keys that could never do what the file says.
    fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err(String::from("the name is empty"));
        }
        let marks = &self.marks;
        for (at, (key, _)) in self.tones.iter().enumerate() {
            if self.tones[..at].iter().any(|(other, _)| other == key) {
                return Err(format!("the key {key:?} has two tones"));
            }
            let is_mark = [
                &marks.circumflex_same_key,
                &marks.circumflex_keys,
                &marks.horn_keys,
                &marks.breve_keys,
                &marks.stroke_keys,
            ]
            .iter()
            .any(|keys| keys.contains(key));
            if is_mark || (marks.stroke_same_key && *key == 'd') {
                return Err(format!("the key {key:?} has a tone and a mark"));
            }
        }
        Ok(())
    }
}
