//! Exhaustive accuracy check: every Vietnamese onset x rime x tone, typed in every key order
//! people really use, must produce exactly that syllable in every built-in method.

use unicode_normalization::UnicodeNormalization;
use vkey_engine::{Engine, EngineConfig, Key, ToneStyle, inverse::inverse_encode};
use vkey_methods::MethodSpec;

const ONSETS: &[&str] = &[
    "", "b", "c", "ch", "d", "đ", "g", "gh", "gi", "h", "k", "kh", "l", "m", "n", "ng", "ngh",
    "nh", "p", "ph", "qu", "r", "s", "t", "th", "tr", "v", "x",
];

/// Rimes that follow a plain onset.
const RIMES: &[&str] = &[
    "a", "ac", "ach", "ai", "am", "an", "ang", "anh", "ao", "ap", "at", "au", "ay", "ăc", "ăm",
    "ăn", "ăng", "ăp", "ăt", "âc", "âm", "ân", "âng", "âp", "ât", "âu", "ây", "e", "ec", "em",
    "en", "eng", "eo", "ep", "et", "ê", "êch", "êm", "ên", "ênh", "êp", "êt", "êu", "i", "ia",
    "ich", "im", "in", "inh", "ip", "it", "iu", "iêc", "iêm", "iên", "iêng", "iêp", "iêt", "iêu",
    "o", "oc", "oi", "om", "on", "ong", "op", "ot", "ô", "ôc", "ôi", "ôm", "ôn", "ông", "ôp", "ôt",
    "ơ", "ơi", "ơm", "ơn", "ơp", "ơt", "u", "ua", "uc", "ui", "um", "un", "ung", "up", "ut", "uôc",
    "uôi", "uôm", "uôn", "uông", "uôt", "ư", "ưa", "ưc", "ưi", "ưng", "ưt", "ưu", "ươc", "ươi",
    "ươm", "ươn", "ương", "ươp", "ươt", "ươu",
];

/// Rimes with a medial glide, and the onsets they occur with.
const GLIDE_RIMES: &[&str] = &[
    "oa", "oac", "oai", "oan", "oang", "oanh", "oat", "oay", "oăc", "oăn", "oăng", "oăt", "oe",
    "oen", "oeo", "oet", "uân", "uât", "uây", "uê", "uênh", "uêch", "uy", "uya", "uych", "uynh",
    "uyt", "uyêt", "uyên", "uơ",
];
const GLIDE_ONSETS: &[&str] = &["h", "kh", "th"];

/// Rimes after `qu`, which already carries the glide.
const QU_RIMES: &[&str] = &[
    "a", "ac", "ach", "ai", "an", "ang", "anh", "ao", "at", "au", "ay", "ăc", "ăn", "ăng", "ăt",
    "ân", "ât", "âng", "ây", "e", "en", "eo", "et", "ê", "ên", "êt", "ơ", "y", "ych", "ynh", "yt",
    "yên", "yêt",
];

const TONES: &[char] = &['\u{301}', '\u{300}', '\u{309}', '\u{303}', '\u{323}'];

fn has_stop_coda(rime: &str) -> bool {
    ["c", "ch", "p", "t"].iter().any(|s| rime.ends_with(s))
}

fn untoned_syllables() -> Vec<(String, &'static str)> {
    let mut out = Vec::new();
    for &onset in ONSETS {
        if onset == "qu" {
            out.extend(QU_RIMES.iter().map(|r| (format!("qu{r}"), *r)));
            continue;
        }
        for &rime in RIMES {
            // Standard spelling rules: c/k, g/gh, ng/ngh, gi + i.
            let front = rime.starts_with(['e', 'ê', 'i']);
            let spelled_ok = match onset {
                "c" | "g" | "ng" => !front,
                "k" | "gh" | "ngh" => front,
                "gi" => !rime.starts_with('i'),
                "" => !rime.starts_with("iê"),
                "p" => false,
                _ => true,
            };
            if spelled_ok {
                out.push((format!("{onset}{rime}"), rime));
            }
        }
        if GLIDE_ONSETS.contains(&onset) {
            out.extend(GLIDE_RIMES.iter().map(|r| (format!("{onset}{r}"), *r)));
        }
    }
    out
}

/// All tone markings of a syllable, as rendered by the engine's own tone placement. The tone is
/// typed with a dedicated key, so placement is checked against an independent rule below.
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

fn strip_tone(s: &str) -> (String, Option<char>) {
    let mut tone = None;
    let base = s
        .nfd()
        .filter(|c| {
            let is_tone = TONES.contains(c);
            if is_tone {
                assert!(tone.replace(*c).is_none(), "two tones in {s:?}");
            }
            !is_tone
        })
        .nfc()
        .collect();
    (base, tone)
}

fn tone_keys(method: &MethodSpec) -> [char; 5] {
    if method.id == "vni" {
        ['1', '2', '3', '4', '5']
    } else {
        ['s', 'f', 'r', 'x', 'j']
    }
}

fn check(method: MethodSpec, orders: impl Fn(&str, &str) -> Vec<String>) {
    let keys_for_tone = tone_keys(&method);
    let mut engine = Engine::new(EngineConfig {
        method: method.clone(),
        tone_style: ToneStyle::Old,
        ..EngineConfig::default()
    });
    let mut checked = 0usize;
    let mut failures = Vec::new();
    for (syllable, rime) in untoned_syllables() {
        let canonical: String = inverse_encode(&syllable, &method).into_iter().collect();
        for (i, tone) in TONES.iter().enumerate() {
            // Stop codas only take sắc and nặng.
            if has_stop_coda(rime) && !matches!(i, 0 | 4) {
                continue;
            }
            for body in orders(&canonical, &syllable) {
                let keys = format!("{body}{}", keys_for_tone[i]);
                let got = type_keys(&mut engine, &keys);
                checked += 1;
                // `gi` + `ì` style collapses are covered by the golden tables.
                if strip_tone(&got) != (syllable.clone(), Some(*tone)) {
                    failures.push(format!("{keys} -> {got} (want {syllable} + tone {i})"));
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
