#![no_std]

extern crate alloc;

#[cfg(feature = "std")]
mod parse;
mod spec;

use alloc::vec::Vec;

pub use spec::{MarkRules, MethodSpec, ToneOp};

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

    #[test]
    fn keys_that_contradict_each_other_are_refused() {
        let telex = include_str!("../data/telex.toml");
        for (from, to, reason) in [
            ("z = \"clear\"", "S = \"clear\"", "two tones"),
            ("z = \"clear\"", "w = \"clear\"", "a tone and a mark"),
            ("z = \"clear\"", "d = \"clear\"", "a tone and a mark"),
            ("name = \"Telex\"", "name = \" \"", "name is empty"),
        ] {
            let error = MethodSpec::from_toml(&telex.replacen(from, to, 1)).unwrap_err();
            assert!(error.contains(reason), "{to}: {error}");
        }
    }
}
