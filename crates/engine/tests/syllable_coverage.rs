//! Exhaustive accuracy check: every Vietnamese onset x rime x tone, typed in every key order
//! people really use, must produce exactly that syllable in every built-in method.

mod common;

use common::syllables::{TONES, has_stop_coda, untoned_syllables, with_tone};
use vkey_engine::{Engine, EngineConfig, Key, ToneStyle, inverse::inverse_encode};
use vkey_methods::MethodSpec;

fn type_keys(engine: &mut Engine, keys: &str) -> String {
    engine.reset();
    let mut screen = String::new();
    for ch in keys.chars() {
        match engine.process(Key::Char(ch)) {
            vkey_engine::Outcome::PassThrough => screen.push(ch),
            vkey_engine::Outcome::Update(e) => {
                assert!(screen.ends_with(e.old.as_str()));
                screen.truncate(screen.len() - e.old.len());
                screen.push_str(&e.new);
            }
            vkey_engine::Outcome::Commit { .. } => panic!("unexpected commit in {keys:?}"),
        }
    }
    let result = screen.clone();
    if let Some(c) = engine.commit() {
        screen.truncate(screen.len() - c.edit.old.len());
        screen.push_str(&c.edit.new);
    }
    assert_eq!(
        result, screen,
        "commit changed a finished syllable ({keys:?})"
    );
    screen
}

fn tone_keys(method: &MethodSpec) -> [char; 5] {
    if method.id == "vni" {
        ['1', '2', '3', '4', '5']
    } else {
        ['s', 'f', 'r', 'x', 'j']
    }
}

fn check(method: MethodSpec, orders: impl Fn(&str, &str) -> Vec<String>) {
    for style in [ToneStyle::Old, ToneStyle::Modern] {
        check_style(&method, style, &orders);
    }
}

fn check_style(
    method: &MethodSpec,
    tone_style: ToneStyle,
    orders: impl Fn(&str, &str) -> Vec<String>,
) {
    let keys_for_tone = tone_keys(method);
    let mut engine = Engine::new(EngineConfig {
        method: method.clone(),
        tone_style,
        ..EngineConfig::default()
    });
    let mut checked = 0usize;
    let mut failures = Vec::new();
    for (syllable, rime) in untoned_syllables() {
        let canonical: String = inverse_encode(&syllable, method).into_iter().collect();
        for (i, tone) in TONES.iter().enumerate() {
            // Stop codas only take sắc and nặng.
            if has_stop_coda(rime) && !matches!(i, 0 | 4) {
                continue;
            }
            let want = with_tone(&syllable, rime, *tone, tone_style);
            for body in orders(&canonical, &syllable) {
                let keys = format!("{body}{}", keys_for_tone[i]);
                let got = type_keys(&mut engine, &keys);
                checked += 1;
                if got != want {
                    failures.push(format!(
                        "{keys} -> {got} (want {want}, {tone_style:?} style)"
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {checked} failed, e.g. {:#?}",
        failures.len(),
        &failures[..failures.len().min(25)]
    );
    assert!(checked > 8_000, "only {checked} cases were generated");
}

fn canonical_only(keys: &str, _: &str) -> Vec<String> {
    vec![keys.to_string()]
}

/// The mark key typed after the coda instead of right after its vowel.
fn telex_orders(keys: &str, syllable: &str) -> Vec<String> {
    let mut out = vec![keys.to_string()];
    let plain: String = syllable
        .chars()
        .map(|c| match c {
            'ă' | 'â' => 'a',
            'ê' => 'e',
            'ô' | 'ơ' => 'o',
            'ư' => 'u',
            'đ' => 'd',
            c => c,
        })
        .collect();
    let mark = syllable.chars().find_map(|c| match c {
        'ă' | 'ơ' | 'ư' => Some('w'),
        'â' => Some('a'),
        'ê' => Some('e'),
        'ô' => Some('o'),
        _ => None,
    });
    let stroke = if syllable.starts_with('đ') { "d" } else { "" };
    if let Some(mark) = mark {
        out.push(format!("{stroke}{plain}{mark}")); // dduongw
        if !stroke.is_empty() {
            out.push(format!("{plain}{mark}{stroke}")); // duongwd
        }
    } else if !stroke.is_empty() {
        out.push(format!("{plain}{stroke}")); // did -> đi
    }
    if syllable.contains("ươ") {
        out.push(keys.replacen("uow", "uwow", 1)); // nuwowc
        out.push(keys.replacen("uow", "uwo", 1)); // nuwoc
    }
    if syllable.contains("ưa") || syllable.contains("ưu") {
        out.push(format!("{stroke}{plain}w")); // chuaw, luuw
    }
    out
}

#[test]
fn every_syllable_telex_in_every_common_key_order() {
    check(vkey_methods::telex(), telex_orders);
}

#[test]
fn every_syllable_simple_telex() {
    check(vkey_methods::simple_telex(), canonical_only);
}

#[test]
fn every_syllable_vni() {
    check(vkey_methods::vni(), canonical_only);
}
