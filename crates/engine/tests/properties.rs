//! Corpus round trip and property tests.

use proptest::prelude::*;
use unicode_normalization::UnicodeNormalization;
use vkey_engine::{Engine, EngineConfig, Key, MAX_KEYS, MethodKind, Outcome, ToneStyle, encode};

const CORPUS: &str = include_str!("../../../tests/corpus/vi.txt");

fn words() -> impl Iterator<Item = String> {
    CORPUS
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_string())
}

fn engine(method: MethodKind, tone_style: ToneStyle) -> Engine {
    Engine::new(EngineConfig {
        method,
        tone_style,
        restore_invalid: true,
    })
}

fn type_keys(e: &mut Engine, keys: &[char]) -> String {
    for &k in keys {
        e.process(Key::Char(k));
    }
    e.commit().unwrap_or_default()
}

/// Every word of the corpus, encoded as keystrokes and typed back, comes out unchanged.
#[test]
fn corpus_round_trip() {
    for method in [MethodKind::Telex, MethodKind::SimpleTelex, MethodKind::Vni] {
        let mut e = engine(method, ToneStyle::Old);
        let mut failures = Vec::new();
        let mut total = 0;
        for w in words() {
            total += 1;
            let keys = encode(&w, method).unwrap_or_else(|| panic!("cannot encode {w}"));
            let got = type_keys(&mut e, &keys);
            if got != w {
                failures.push(format!(
                    "{w} ({}) -> {got}",
                    keys.iter().collect::<String>()
                ));
            }
        }
        assert!(total > 500, "corpus too small: {total}");
        assert!(
            failures.is_empty(),
            "{method:?}: {} of {total} failed:\n{}",
            failures.len(),
            failures.join("\n")
        );
    }
}

/// Backspace on any corpus word leaves the word minus its last character.
#[test]
fn backspace_removes_last_rendered_char() {
    let mut e = engine(MethodKind::Telex, ToneStyle::Old);
    for w in words() {
        let keys = encode(&w, MethodKind::Telex).unwrap();
        for &k in &keys {
            e.process(Key::Char(k));
        }
        let outcome = e.process(Key::Backspace);
        let mut expected = w.clone();
        expected.pop();
        // Either the word stays in progress, or (when no keys can produce the
        // shortened form, e.g. `ngoá` in old style) it is committed as is.
        let on_screen = match outcome {
            Outcome::Commit { text, .. } => text,
            _ => e.preview().to_string(),
        };
        assert_eq!(on_screen, expected, "backspace on {w}");
        e.reset();
    }
}

fn key_strategy() -> impl Strategy<Value = Key> {
    prop_oneof![
        8 => prop::sample::select("abcdeghiklmnopqrstuvxyswfrjzwAEODW[]0123456789 .,".chars().collect::<Vec<_>>())
            .prop_map(Key::Char),
        1 => Just(Key::Backspace),
        1 => Just(Key::Escape),
        1 => Just(Key::Nav),
    ]
}

proptest! {
    /// Random key streams never panic, output is always NFC, edits always
    /// match what is on screen, and the buffer stays within its cap.
    #[test]
    fn random_streams_are_safe(keys in prop::collection::vec(key_strategy(), 0..200),
                               vni in any::<bool>(), modern in any::<bool>()) {
        let method = if vni { MethodKind::Vni } else { MethodKind::Telex };
        let style = if modern { ToneStyle::Modern } else { ToneStyle::Old };
        let mut e = engine(method, style);
        let mut screen = String::new();
        for key in keys {
            let before = e.preview().to_string();
            match e.process(key) {
                Outcome::PassThrough => {}
                Outcome::Update(edit) | Outcome::Commit { edit, .. } => {
                    prop_assert!(before.ends_with(&edit.old), "edit.old {:?} not at end of {:?}", edit.old, before);
                    let mut now = before[..before.len() - edit.old.len()].to_string();
                    now.push_str(&edit.new);
                    if e.is_composing() {
                        prop_assert_eq!(&now, e.preview());
                    } else {
                        screen.push_str(&now);
                    }
                }
            }
            prop_assert!(e.preview().chars().count() <= MAX_KEYS * 2);
            let p = e.preview().to_string();
            prop_assert_eq!(p.nfc().collect::<String>(), p);
        }
        prop_assert_eq!(screen.nfc().collect::<String>(), screen.clone());
    }

    /// Esc always shows exactly the keys typed for the word.
    #[test]
    fn escape_restores_typed_keys(word in "[a-z]{1,10}") {
        let mut e = engine(MethodKind::Telex, ToneStyle::Old);
        for c in word.chars() {
            e.process(Key::Char(c));
        }
        let before = e.preview().to_string();
        e.process(Key::Escape);
        if before != word {
            prop_assert_eq!(e.preview(), word.as_str());
        }
    }
}
