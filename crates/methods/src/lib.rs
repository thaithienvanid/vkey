#![no_std]

extern crate alloc;

use alloc::vec::Vec;
use serde::{Deserialize, Serialize};
use smol_str::SmolStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToneOp {
    Acute,
    Grave,
    Hook,
    Tilde,
    Dot,
    Clear,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkRules {
    pub circumflex_same_key: Vec<char>,
    pub circumflex_keys: Vec<char>,
    pub horn_keys: Vec<char>,
    pub breve_keys: Vec<char>,
    pub stroke_same_key: bool,
    pub stroke_keys: Vec<char>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MethodSpec {
    pub id: SmolStr,
    pub name: SmolStr,
    pub standalone_w_to_u_horn: bool,
    pub bracket_shortcuts: bool,
    pub tones: Vec<(char, ToneOp)>,
    pub marks: MarkRules,
}

include!(concat!(env!("OUT_DIR"), "/builtin_methods.rs"));

impl MethodSpec {
    pub fn builtin(id: &str) -> Option<Self> {
        match id {
            "telex" => Some(telex()),
            "simple_telex" => Some(simple_telex()),
            "vni" => Some(vni()),
            _ => None,
        }
    }

    pub fn builtins() -> Vec<Self> {
        alloc::vec![telex(), simple_telex(), vni()]
    }

    pub fn tone_for_key(&self, ch: char) -> Option<ToneOp> {
        let lower = ch.to_ascii_lowercase();
        self.tones
            .iter()
            .find_map(|(k, op)| (*k == lower).then_some(*op))
    }

    pub fn is_circumflex_key(&self, ch: char) -> bool {
        let lower = ch.to_ascii_lowercase();
        self.marks.circumflex_keys.contains(&lower)
    }

    pub fn is_circumflex_same_key(&self, ch: char) -> bool {
        let lower = ch.to_ascii_lowercase();
        self.marks.circumflex_same_key.contains(&lower)
    }

    pub fn is_horn_key(&self, ch: char) -> bool {
        let lower = ch.to_ascii_lowercase();
        self.marks.horn_keys.contains(&lower)
    }

    pub fn is_breve_key(&self, ch: char) -> bool {
        let lower = ch.to_ascii_lowercase();
        self.marks.breve_keys.contains(&lower)
    }

    pub fn is_stroke_key(&self, ch: char) -> bool {
        let lower = ch.to_ascii_lowercase();
        self.marks.stroke_keys.contains(&lower)
    }

    /// Preferred key to emit a given tone during inverse encoding.
    pub fn key_for_tone(&self, tone: ToneOp) -> Option<char> {
        self.tones
            .iter()
            .find_map(|(k, op)| (*op == tone).then_some(*k))
    }

    /// Preferred key to emit circumflex on `base` during inverse encoding.
    pub fn key_for_circumflex(&self, base: char) -> Option<char> {
        let lower = base.to_ascii_lowercase();
        if self.marks.circumflex_same_key.contains(&lower) {
            Some(lower)
        } else {
            self.marks.circumflex_keys.first().copied()
        }
    }

    pub fn key_for_horn(&self) -> Option<char> {
        self.marks.horn_keys.first().copied()
    }

    pub fn key_for_breve(&self) -> Option<char> {
        self.marks.breve_keys.first().copied()
    }

    pub fn key_for_stroke(&self) -> Option<char> {
        if self.marks.stroke_same_key {
            Some('d')
        } else {
            self.marks.stroke_keys.first().copied()
        }
    }
}

#[cfg(feature = "std")]
pub mod parse {
    extern crate std;

    use super::{MarkRules, MethodSpec, ToneOp};
    use alloc::collections::BTreeMap;
    use alloc::string::String;
    use alloc::vec::Vec;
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
            (Some(c), None) => Err(std::format!("the key {c:?} is not a letter or a digit")),
            _ => Err(std::format!("expected single character key, got {s:?}")),
        }
    }

    fn parse_char_list(list: Vec<String>) -> Result<Vec<char>, String> {
        list.into_iter().map(|s| parse_single_char(&s)).collect()
    }

    impl MethodSpec {
        pub fn from_toml(src: &str) -> Result<Self, String> {
            let raw: RawMethod = toml::from_str(src).map_err(|e| std::format!("{e}"))?;
            let mut tones = Vec::with_capacity(raw.tones.len());
            for (k, op) in raw.tones {
                tones.push((parse_single_char(&k)?, op));
            }
            Ok(MethodSpec {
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
            })
        }
    }
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;

    #[test]
    fn builtins_load() {
        let t = telex();
        assert_eq!(t.id, "telex");
        assert!(t.standalone_w_to_u_horn);
        assert_eq!(t.tone_for_key('s'), Some(ToneOp::Acute));
        assert_eq!(t.tone_for_key('S'), Some(ToneOp::Acute));

        let st = simple_telex();
        assert!(!st.standalone_w_to_u_horn);

        let v = vni();
        assert_eq!(v.tone_for_key('1'), Some(ToneOp::Acute));
        assert!(v.is_circumflex_key('6'));
        assert!(v.is_horn_key('7'));
        assert!(v.is_breve_key('8'));
        assert!(v.is_stroke_key('9'));
    }

    #[test]
    fn custom_toml_parses() {
        let src = include_str!("../data/vni.toml");
        let parsed = MethodSpec::from_toml(src).unwrap();
        assert_eq!(parsed, vni());
        let symbol = src.replacen("\"1\"", "\"'\"", 1);
        assert_ne!(symbol, src);
        assert!(MethodSpec::from_toml(&symbol).is_err());
    }
}
