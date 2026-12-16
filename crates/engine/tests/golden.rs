//! Golden tables: `keys → committed word` for each method and tone style.

use vkey_engine::{Engine, EngineConfig, Key, MethodKind, Outcome, ToneStyle};

/// Types `keys` and returns everything committed (by the keys or at the end).
fn type_word(engine: &mut Engine, keys: &str) -> String {
    let mut out = String::new();
    for c in keys.chars() {
        let key = match c {
            '⌫' => Key::Backspace,
            '⎋' => Key::Escape,
            c => Key::Char(c),
        };
        if let Outcome::Commit { text, .. } = engine.process(key) {
            out.push_str(&text);
        }
    }
    out.push_str(&engine.commit().unwrap_or_default());
    out
}

fn run(table: &str, method: MethodKind, tone_style: ToneStyle) {
    let mut engine = Engine::new(EngineConfig {
        method,
        tone_style,
        restore_invalid: true,
    });
    let mut failures = Vec::new();
    let mut count = 0;
    for line in table.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let (Some(keys), Some(expected)) = (parts.next(), parts.next()) else {
            panic!("bad golden line: {line}");
        };
        let expected = if expected == "<empty>" { "" } else { expected };
        let got = type_word(&mut engine, keys);
        count += 1;
        if got != expected {
            failures.push(format!("  {keys:<14} expected {expected:<10} got {got}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {count} golden rows failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn telex() {
    run(
        include_str!("../../../tests/golden/telex.txt"),
        MethodKind::Telex,
        ToneStyle::Old,
    );
}

#[test]
fn telex_modern() {
    run(
        include_str!("../../../tests/golden/telex-modern.txt"),
        MethodKind::Telex,
        ToneStyle::Modern,
    );
}

#[test]
fn vni() {
    run(
        include_str!("../../../tests/golden/vni.txt"),
        MethodKind::Vni,
        ToneStyle::Old,
    );
}
