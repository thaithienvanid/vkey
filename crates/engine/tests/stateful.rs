//! Stateful fuzzing: long random sessions over the keys people press, with every option combined.
//! A model text field applies each outcome; the engine must always describe what is on screen.

use proptest::prelude::*;
use unicode_normalization::is_nfc;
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

/// Random typing hits a particular word of four keys too rarely to rely on.
#[test]
fn every_short_word_can_be_typed() {
    // Each kind of key once: vowels, all marks and tones, a plain consonant, Backspace.
    const KEYS: &[u8] = b"aeouwsfrxjzdn<";
    for (free_tone_placement, restore_non_vietnamese) in
        [(true, true), (false, true), (true, false)]
    {
        let mut engine = Engine::new(EngineConfig {
            free_tone_placement,
            restore_non_vietnamese,
            ..EngineConfig::default()
        });
        for number in 0..KEYS.len().pow(4) {
            let word: String = (0..4)
                .map(|at| KEYS[number / KEYS.len().pow(at) % KEYS.len()] as char)
                .collect();
            engine.reset();
            let keys = word.chars().map(|c| match c {
                '<' => Key::Backspace,
                c => Key::Char(c),
            });
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                type_and_check(&mut engine, keys)
            }));
            assert!(matches!(result, Ok(Ok(()))), "{word:?}: {result:?}");
        }
    }
}

/// `eww` once gave `ew`: the repeated key undid a mark that had never been on screen.
#[test]
fn no_letter_key_is_swallowed() {
    const KEYS: &[u8] = b"aeiouywsfrxjdnt";
    let mut words = vec![(String::new(), String::new())];
    while let Some((word, shown)) = words.pop() {
        for &key in KEYS {
            let mut longer = word.clone();
            longer.push(key as char);
            let mut engine = Engine::new(EngineConfig::default());
            for ch in longer.chars() {
                engine.process(Key::Char(ch));
            }
            let now = engine.preview().to_string();
            assert_ne!(now, shown, "the last key of {longer:?} did nothing");
            // Nothing was marked, so there was nothing to undo.
            assert!(
                shown != word || !now.is_ascii() || now == longer,
                "{longer:?} shows {now:?}"
            );
            if longer.len() < 4 {
                words.push((longer, now));
            }
        }
    }
}
