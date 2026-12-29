//! Vietnamese spelling written down a second time, independently of the engine.

#![allow(dead_code)] // each test binary uses a part of it

use std::collections::BTreeSet;
use unicode_normalization::UnicodeNormalization;
use vkey_engine::ToneStyle;

pub const ONSETS: &[&str] = &[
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
    "uôi", "uôm", "uôn", "uông", "uôt", "ư", "ưa", "ưc", "ưi", "ưn", "ưng", "ưt", "ưu", "ươc",
    "ươi", "ươm", "ươn", "ương", "ươp", "ươt", "ươu",
];

/// Rimes with a medial glide, and the onsets they occur with.
const GLIDE_RIMES: &[&str] = &[
    "oa", "oac", "oam", "oao", "oap", "oăm", "uyu", "oai", "oan", "oang", "oanh", "oat", "oay",
    "oăc", "oăn", "oăng", "oăt", "oe", "oen", "oeo", "oet", "uân", "uât", "uây", "uê", "uênh",
    "uêch", "uy", "uya", "uych", "uynh", "uyt", "uyêt", "uyên", "uơ",
];
const GLIDE_ONSETS: &[&str] = &["h", "kh", "th"];

/// Rimes after `qu`, which already carries the glide.
const QU_RIMES: &[&str] = &[
    "a", "ac", "ach", "ai", "an", "ang", "anh", "ao", "at", "au", "ay", "ăc", "ăn", "ăng", "ăt",
    "ân", "ât", "âng", "ây", "e", "en", "eo", "et", "ê", "ên", "êt", "ơ", "y", "ych", "ynh", "yt",
    "yên", "yêt", "êu", "i", "ip", "it",
];

/// Acute, grave, hook, tilde, dot.
pub const TONES: [char; 5] = ['\u{301}', '\u{300}', '\u{309}', '\u{303}', '\u{323}'];

pub fn has_stop_coda(rime: &str) -> bool {
    ["c", "ch", "p", "t", "k"].iter().any(|s| rime.ends_with(s))
}

/// Every well-formed syllable without its tone, and its rime.
pub fn untoned_syllables() -> Vec<(String, &'static str)> {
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
        if onset == "g" {
            // The `i` of `gi` is also the vowel: `gì`, `gìn`.
            out.extend(["i", "in", "it"].map(|rime| (format!("g{rime}"), rime)));
        }
        if GLIDE_ONSETS.contains(&onset) {
            out.extend(GLIDE_RIMES.iter().map(|r| (format!("{onset}{r}"), *r)));
        }
    }
    out
}

/// Every syllable whose onset and rime exist, with and without a tone, in the old style. Wider than
/// [`untoned_syllables`]: loanwords combine them freely (`pin`, `buýt`).
pub fn all_syllables() -> BTreeSet<String> {
    let standard = untoned_syllables().into_iter();
    let wide = ONSETS
        .iter()
        .filter(|onset| !["gh", "gi", "ngh", "qu"].contains(*onset))
        .flat_map(|onset| {
            RIMES
                .iter()
                .chain(GLIDE_RIMES)
                .filter(move |rime| {
                    !["c", "g", "ng"].contains(onset) || !rime.starts_with(['e', 'ê', 'i'])
                })
                .map(move |rime| (format!("{onset}{rime}"), *rime))
        });
    let y = ONSETS.iter().map(|onset| (format!("{onset}y"), "y"));
    // As in `Đắk Lắk`.
    let ak = ONSETS.iter().map(|onset| (format!("{onset}ăk"), "ăk"));
    let mut out = BTreeSet::new();
    for (syllable, rime) in standard.chain(wide).chain(y).chain(ak) {
        for (i, tone) in TONES.into_iter().enumerate() {
            if !has_stop_coda(rime) || matches!(i, 0 | 4) {
                out.insert(with_tone(&syllable, rime, tone, ToneStyle::Old));
            }
        }
        if !has_stop_coda(rime) {
            out.insert(syllable);
        }
    }
    out
}

/// Put `tone` on the letter that the spelling rules say, in the given style.
pub fn with_tone(syllable: &str, rime: &str, tone: char, style: ToneStyle) -> String {
    let letters: Vec<char> = rime.chars().collect();
    let vowels = letters
        .iter()
        .take_while(|c| "aăâeêioôơuưy".contains(**c))
        .count();
    let marked = letters.iter().rposition(|c| "ăâêôơư".contains(*c));
    let at = match (marked, vowels) {
        (Some(at), _) => at,
        (None, 1) => 0,
        // A final consonant, or a third vowel, draws the tone to the second.
        (None, 2) if vowels < letters.len() => 1,
        (None, 3) => 1,
        (None, _) if style == ToneStyle::Modern && ["oa", "oe", "uy"].contains(&rime) => 1,
        (None, _) => 0,
    };
    let at = syllable.chars().count() - letters.len() + at;
    let mut out = String::new();
    for (i, c) in syllable.chars().enumerate() {
        out.push(c);
        if i == at {
            out.push(tone);
        }
    }
    out.nfc().collect()
}
