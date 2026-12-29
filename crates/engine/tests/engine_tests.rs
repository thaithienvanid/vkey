//! Behaviour that is about the engine's answers rather than the resulting text: what is passed on
//! to the application, and macros. Text results are in `tests/golden` and `tests/corpus`.

mod common;

use common::{Field, type_text};
use vkey_engine::{Engine, EngineConfig, Key, MAX_WORD_KEYS, MacroRule, Outcome, Part};

fn vn_macro() -> MacroRule {
    MacroRule {
        trigger: "vn".into(),
        expansion: "Việt Nam".into(),
    }
}

#[test]
fn a_full_buffer_is_committed_without_losing_the_next_key() {
    let mut engine = Engine::new(EngineConfig::default());
    let mut field = Field::default();
    field.press_all(&mut engine, "b".repeat(MAX_WORD_KEYS).chars());
    assert_eq!(engine.preview().chars().count(), MAX_WORD_KEYS);
    field.press_all(&mut engine, "b".chars());
    assert!(!engine.is_composing());
    assert_eq!(field.text, "b".repeat(MAX_WORD_KEYS + 1));
    // The rest of such a word is no Vietnamese word of its own.
    field.press_all(&mut engine, "aas tieengs".chars());
    assert!(field.text.ends_with("baas tiếng"));
}

#[test]
fn kept_words_are_never_turned_into_vietnamese() {
    let mut engine = Engine::new(EngineConfig {
        keep_words: vec!["test".into(), "these".into()],
        ..EngineConfig::default()
    });
    assert_eq!(type_text(&mut engine, "test"), "test");
    assert_eq!(type_text(&mut engine, "These"), "These");
    // Only the whole word is kept.
    assert_eq!(type_text(&mut engine, "tesm"), "tém");
}

#[test]
fn the_previous_word_can_be_continued_after_its_separator_is_deleted() {
    let mut engine = Engine::new(EngineConfig::default());
    for (keys, more, expected) in [
        ("vieet", "j", "việt"),
        ("tieengs", "f", "tiềng"),
        ("viet", "ej", "việt"),
        ("hoang", "f", "hoàng"),
    ] {
        for ch in keys.chars() {
            engine.process(Key::Char(ch));
        }
        engine.process(Key::Boundary(' '));
        assert!(engine.resume_previous(), "{keys}");
        for ch in more.chars() {
            engine.process(Key::Char(ch));
        }
        assert_eq!(engine.preview(), expected, "{keys}␣⌫{more}");
        engine.reset();
        assert!(!engine.resume_previous(), "reset forgets {keys}");
    }
}

#[test]
fn macro_placeholders_are_left_for_the_adapter_to_fill_in() {
    let mut engine = Engine::new(EngineConfig {
        macros_enabled: true,
        macros: vec![MacroRule {
            trigger: "sig".into(),
            expansion: "Ngày {date:%Y-%m-%d} - {clipboard}".into(),
        }],
        ..EngineConfig::default()
    });
    Field::default().press_all(&mut engine, "sig".chars());
    let Outcome::Commit {
        expansion: Some(expansion),
        ..
    } = engine.process(Key::Boundary(' '))
    else {
        panic!("expected a macro expansion");
    };
    assert_eq!(
        expansion.parts,
        vec![
            Part::Text("Ngày ".into()),
            Part::Date("%Y-%m-%d".into()),
            Part::Text(" - ".into()),
            Part::Clipboard,
        ]
    );
}

#[test]
fn escape_passes_through_when_untransformed_or_on_second_press() {
    let mut engine = Engine::new(EngineConfig::default());

    // Plain untransformed word: first Esc commits as-is and passes Esc through.
    for ch in "hello".chars() {
        engine.process(Key::Char(ch));
    }
    match engine.process(Key::Escape) {
        Outcome::Commit {
            edit,
            expansion: None,
            pass_key: true,
        } => assert!(edit.is_empty()),
        other => panic!("expected Commit(pass_key=true) on untransformed word, got {other:?}"),
    }
    assert!(!engine.is_composing());

    // Transformed Vietnamese word: first Esc restores raw keys, second Esc commits & passes through.
    for ch in "tieengs".chars() {
        engine.process(Key::Char(ch));
    }
    assert_eq!(engine.preview(), "tiếng");
    assert!(matches!(engine.process(Key::Escape), Outcome::Update(_)));
    assert_eq!(engine.preview(), "tieengs");

    match engine.process(Key::Escape) {
        Outcome::Commit {
            edit,
            expansion: None,
            pass_key: true,
        } => assert!(edit.is_empty()),
        other => panic!("expected Commit(pass_key=true) on second Esc, got {other:?}"),
    }
    assert!(!engine.is_composing());
}

#[test]
fn escape_passes_through_a_word_with_nothing_but_an_added_capital() {
    let mut engine = Engine::new(EngineConfig {
        auto_capitalise: true,
        ..EngineConfig::default()
    });
    let mut field = Field::default();
    field.press_all(&mut engine, "a. hello".chars());
    assert_eq!(field.text, "a. Hello");
    assert!(matches!(
        engine.process(Key::Escape),
        Outcome::Commit { edit, pass_key: true, .. } if edit.is_empty()
    ));
}

#[test]
fn a_word_restored_with_escape_expands_no_macro() {
    let mut engine = Engine::new(EngineConfig {
        macros_enabled: true,
        macros: vec![MacroRule {
            trigger: "tets".into(),
            expansion: "X".into(),
        }],
        ..EngineConfig::default()
    });
    assert_eq!(type_text(&mut engine, "tets "), "X ");
    engine.reset();
    let mut field = Field::default();
    field.press_all(&mut engine, "tets".chars());
    field.press(&mut engine, Key::Escape);
    field.press_all(&mut engine, " ".chars());
    assert_eq!(field.text, "tets ");
}

#[test]
fn joined_tokens_urls_emails_paths_and_snake_case_stay_raw() {
    let mut engine = Engine::new(EngineConfig {
        auto_capitalise: true,
        macros_enabled: true,
        macros: vec![vn_macro()],
        ..EngineConfig::default()
    });

    assert_eq!(
        type_text(
            &mut engine,
            "app.ws foo.as https://github.com/thaithienvanid/vkey "
        ),
        "app.ws foo.as https://github.com/thaithienvanid/vkey "
    );
    assert_eq!(
        type_text(
            &mut engine,
            "user@or.vn my_var_w /usr/bin/ws google.com.vn "
        ),
        "user@or.vn my_var_w /usr/bin/ws google.com.vn "
    );
    // Standalone macro before sentence period still expands, and next sentence auto-capitalises!
    assert_eq!(
        type_text(&mut engine, "Tooi yeeu vn. Xin chaof oo-too"),
        "Tôi yêu Việt Nam. Xin chào ô-tô"
    );
}

#[test]
fn symbol_prefixed_macros_expand_cleanly() {
    let mut engine = Engine::new(EngineConfig {
        macros_enabled: true,
        macros: vec![
            MacroRule {
                trigger: ";sig".into(),
                expansion: "Best regards".into(),
            },
            MacroRule {
                trigger: "/addr".into(),
                expansion: "Hà Nội".into(),
            },
            MacroRule {
                trigger: "@@".into(),
                expansion: "me@vkey.dev".into(),
            },
            MacroRule {
                trigger: "c++".into(),
                expansion: "C++23".into(),
            },
        ],
        ..EngineConfig::default()
    });

    assert_eq!(
        type_text(&mut engine, ";sig /addr @@ c++ "),
        "Best regards Hà Nội me@vkey.dev C++23 "
    );
    // Inside a URL, `/addr` must NOT expand as a macro.
    assert_eq!(
        type_text(&mut engine, "https://vkey.dev/addr "),
        "https://vkey.dev/addr "
    );
}

#[test]
fn backspace_in_a_kept_word_removes_one_letter() {
    let mut engine = Engine::new(EngineConfig {
        keep_words: vec!["keen".into()],
        ..EngineConfig::default()
    });
    for (keys, text) in [("keen", "kee"), ("keent", "keen")] {
        let mut field = Field::default();
        engine.reset();
        field.press_all(&mut engine, keys.chars());
        field.press(&mut engine, Key::Backspace);
        assert_eq!(field.text, text, "{keys}");
    }
}

#[test]
fn a_symbol_that_begins_a_macro_does_not_stop_vietnamese() {
    let rule = |trigger: &str| MacroRule {
        trigger: trigger.into(),
        expansion: "X".into(),
    };
    let mut engine = Engine::new(EngineConfig {
        macros_enabled: true,
        macros: vec![rule("(c)"), rule("@@"), rule("/addr")],
        keep_words: vec!["faster".into()],
        ..EngineConfig::default()
    });
    for (keys, text) in [
        ("(tieengs ", "(tiếng "),
        ("(cas ", "(cá "),
        ("@Nguyeenx ", "@Nguyễn "),
        ("(c) ", "X "),
        ("@@ ", "X "),
        ("/addr ", "X "),
        ("/tieengs ", "/tieengs "),
        ("@miss ", "@miss "),
        ("(faster ", "(faster "),
        ("(anh/chij ", "(anh/chị "),
    ] {
        let mut field = Field::default();
        engine.reset();
        field.press_all(&mut engine, keys.chars());
        assert_eq!(field.text, text, "{keys}");
    }
    let mut field = Field::default();
    engine.reset();
    field.press_all(&mut engine, "(tieengs".chars());
    field.press(&mut engine, Key::Backspace);
    assert_eq!(field.text, "(tiến");
}

#[test]
fn deleting_the_space_after_a_sentence_ends_capitalising() {
    let mut engine = Engine::new(EngineConfig {
        auto_capitalise: true,
        ..EngineConfig::default()
    });
    let mut field = Field::default();
    field.press_all(&mut engine, "a.  b. ".chars());
    field.press(&mut engine, Key::Backspace);
    field.press_all(&mut engine, "c".chars());
    assert_eq!(field.text, "a.  B.c");
}

#[test]
fn commit_without_macro_restores_incomplete_english_and_skips_macros() {
    let mut engine = Engine::new(EngineConfig {
        macros_enabled: true,
        macros: vec![vn_macro()],
        ..EngineConfig::default()
    });

    // Empty buffer yields None.
    assert_eq!(engine.commit_without_macro(), None);

    // Incomplete stop-coda word `keep` (rendered `kêp`) restores to `keep` with tail edit `êp` -> `eep`.
    for ch in "keep".chars() {
        engine.process(Key::Char(ch));
    }
    assert_eq!(engine.preview(), "kêp");
    let flush = engine.commit_without_macro().expect("expected flush");
    assert_eq!(flush.text, "keep");
    assert_eq!(flush.edit.old.as_str(), "êp");
    assert_eq!(flush.edit.new.as_str(), "eep");
    assert!(!engine.is_composing());

    // Complete Vietnamese word `tiếng` keeps rendered text and empty edit.
    for ch in "tieengs".chars() {
        engine.process(Key::Char(ch));
    }
    let flush_vi = engine.commit_without_macro().expect("expected flush");
    assert_eq!(flush_vi.text, "tiếng");
    assert!(flush_vi.edit.is_empty());

    // Macro trigger `vn` does NOT expand when flushed without macro.
    for ch in "vn".chars() {
        engine.process(Key::Char(ch));
    }
    let flush_macro = engine.commit_without_macro().expect("expected flush");
    assert_eq!(flush_macro.text, "vn");
    assert!(flush_macro.edit.is_empty());
}

#[test]
fn moving_the_caret_never_expands_a_macro() {
    let mut engine = Engine::new(EngineConfig {
        method: vkey_methods::telex(),
        macros_enabled: true,
        macros: vec![vn_macro()],
        ..EngineConfig::default()
    });
    for ch in "vn".chars() {
        engine.process(Key::Char(ch));
    }
    match engine.process(Key::Nav) {
        Outcome::PassThrough => {}
        Outcome::Commit { expansion, .. } => assert!(expansion.is_none()),
        Outcome::Update(edit) => panic!("unexpected edit {edit:?}"),
    }
}
