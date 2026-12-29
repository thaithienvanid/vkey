//! Stateful fuzzing: long random sessions over the keys people press, with every option combined.
//! A model text field applies each outcome; the engine must always describe what is on screen.

use proptest::prelude::*;
use unicode_normalization::{UnicodeNormalization, is_nfc};
use vkey_engine::{Edit, Engine, EngineConfig, Key, MAX_WORD_KEYS, Outcome, ToneStyle};

fn key() -> impl Strategy<Value = Key> {
    prop_oneof![
        // Weighted towards letters that compose Vietnamese, so real transforms are exercised.
        30 => proptest::sample::select("aeiouywsfrxjzdnghctmp".chars().collect::<Vec<_>>())
            .prop_map(Key::Char),
        6 => proptest::sample::select("AEOUDNGWSFklvbq0123456789[]{}".chars().collect::<Vec<_>>())
            .prop_map(Key::Char),
        6 => Just(Key::Backspace),
        1 => Just(Key::Escape),
        1 => Just(Key::Nav),
        4 => proptest::sample::select(" .,:/@_-!\n".chars().collect::<Vec<_>>())
            .prop_map(Key::Boundary),
    ]
}

/// `PROPTEST_CASES=100000 cargo test --release -p vkey-engine --test stateful` for a long run.
fn cases() -> u32 {
    std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2_000)
}

fn apply(screen: &mut String, edit: &Edit) -> Result<(), TestCaseError> {
    prop_assert!(
        screen.ends_with(edit.old.as_str()),
        "{:?} is not at the end of {:?}",
        edit.old,
        screen
    );
    screen.truncate(screen.len() - edit.old.len());
    screen.push_str(&edit.new);
    Ok(())
}

/// Type `keys` into a model text field, checking after each one that the engine describes it.
fn type_and_check(
    engine: &mut Engine,
    keys: impl IntoIterator<Item = Key>,
) -> Result<(), TestCaseError> {
    let mut screen = String::new();
    // The word before the key pressed last, if that key was a letter.
    let mut before_letter: Option<String> = None;

    for key in keys {
        let word_before = engine.preview().to_string();
        let taken_back = before_letter.take();
        if matches!(key, Key::Char(_)) {
            before_letter = Some(word_before.clone());
        }
        let deliver = |screen: &mut String| match key {
            Key::Char(c) | Key::Boundary(c) => screen.push(c),
            Key::Backspace => {
                screen.pop();
            }
            Key::Escape | Key::Nav => {}
        };
        match engine.process(key) {
            Outcome::PassThrough => deliver(&mut screen),
            Outcome::Update(edit) => {
                apply(&mut screen, &edit)?;
                if key == Key::Backspace {
                    let word = engine.preview();
                    prop_assert!(
                        word.chars().count() + 1 == word_before.chars().count()
                            || (!word.is_ascii() && taken_back.as_deref() == Some(word)),
                        "Backspace must remove one visible letter or take back the last key, not \
                         turn {word_before:?} into {word:?}"
                    );
                }
            }
            Outcome::Commit {
                edit,
                expansion,
                pass_key,
            } => {
                prop_assert!(expansion.is_none());
                apply(&mut screen, &edit)?;
                if pass_key {
                    deliver(&mut screen);
                }
            }
        }
        prop_assert!(
            screen.ends_with(engine.preview()),
            "word {:?} vs screen {:?} after {:?}",
            engine.preview(),
            screen,
            key
        );
        prop_assert!(is_nfc(&screen));
        prop_assert!(engine.preview().chars().count() <= MAX_WORD_KEYS);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), ..ProptestConfig::default() })]

    #[test]
    fn engine_and_text_field_never_disagree(
        keys in prop::collection::vec(key(), 1..120),
        method in 0..3usize,
        old_style in any::<bool>(),
        flags in prop::array::uniform5(any::<bool>()),
    ) {
        let [free_tone_placement, bracket_shortcuts, restore, auto_capitalise, quick_telex] = flags;
        let mut engine = Engine::new(EngineConfig {
            method: [vkey_methods::telex(), vkey_methods::simple_telex(), vkey_methods::vni()]
                [method]
                .clone(),
            tone_style: if old_style { ToneStyle::Old } else { ToneStyle::Modern },
            free_tone_placement,
            bracket_shortcuts,
            restore_non_vietnamese: restore,
            auto_capitalise,
            quick_telex,
            ..EngineConfig::default()
        });
        type_and_check(&mut engine, keys)?;
    }
}

/// Every word of `len` of these `keys`.
fn all_words(keys: &str, len: u32) -> impl Iterator<Item = String> {
    let keys = keys.as_bytes();
    (0..keys.len().pow(len)).map(move |number| {
        (0..len)
            .map(|at| keys[number / keys.len().pow(at) % keys.len()] as char)
            .collect()
    })
}

/// Random typing hits a particular word of four keys too rarely to rely on.
#[test]
fn every_short_word_can_be_typed() {
    // Each kind of key once: vowels, all marks and tones, a plain consonant, Backspace, Esc.
    const TELEX: &str = "aeouwsfrxjzdn<";
    let telex = EngineConfig::default();
    let setups = [
        (TELEX, telex.clone()),
        (
            TELEX,
            EngineConfig {
                free_tone_placement: false,
                ..telex.clone()
            },
        ),
        (
            TELEX,
            EngineConfig {
                restore_non_vietnamese: false,
                ..telex.clone()
            },
        ),
        (
            "aouwsfd[]n<~",
            EngineConfig {
                bracket_shortcuts: true,
                auto_capitalise: true,
                ..telex.clone()
            },
        ),
        (
            "aeoudn126789<~",
            EngineConfig {
                method: vkey_methods::vni(),
                ..telex
            },
        ),
    ];
    for (keys, cfg) in setups {
        let mut engine = Engine::new(cfg);
        for word in all_words(keys, 4) {
            engine.reset();
            let keys = word.chars().map(|c| match c {
                '<' => Key::Backspace,
                '~' => Key::Escape,
                c => Key::Char(c),
            });
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                type_and_check(&mut engine, keys)
            }));
            assert!(matches!(result, Ok(Ok(()))), "{word:?}: {result:?}");
        }
    }
}

/// `eww` once gave `ew`, and `main11` in VNI `main1`: the repeated key undid a mark or tone that had
/// never been on screen.
#[test]
fn no_key_is_swallowed() {
    let vni = || EngineConfig {
        method: vkey_methods::vni(),
        ..EngineConfig::default()
    };
    let brackets = || EngineConfig {
        bracket_shortcuts: true,
        ..EngineConfig::default()
    };
    // Five keys, because a letter was once lost only when another followed: `aessn`.
    for (keys, len, cfg) in [
        ("aeiouywsfrxjdnt", 4, EngineConfig::default()),
        ("aeowsrdnt", 5, EngineConfig::default()),
        ("aeioudnt126789", 4, vni()),
        ("aeion1267", 5, vni()),
        ("[]aouwsfdnt", 4, brackets()),
    ] {
        let mut engine = Engine::new(cfg);
        for word in all_words(keys, len) {
            engine.reset();
            let mut shown = String::new();
            let mut only_letters = true;
            for (at, key) in word.char_indices() {
                engine.process(Key::Char(key));
                if !engine.is_composing() {
                    break; // a digit in front of a word belongs to the app
                }
                let now = engine.preview();
                // A tripled tone key gives the double letter: `passs`, `caresss`.
                let is_tripled = at >= 2 && word[at - 2..=at].bytes().all(|b| b == key as u8);
                // One horn marks both vowels of `ươ`; the second may be typed as well: `nuwowc`.
                let confirms_horn = matches!(key, 'w' | '7') && shown.nfd().any(|c| c == '\u{31b}');
                assert!(
                    now != shown || is_tripled || confirms_horn,
                    "the last key of {word:?} did nothing"
                );
                // Nothing was ever marked, so there was nothing to undo.
                let typed = &word[..=at];
                assert!(
                    !only_letters || !now.is_ascii() || now == typed || is_tripled,
                    "{typed:?} shows {now:?}"
                );
                only_letters &= now == typed;
                shown = now.to_string();
            }
        }
    }
}
