//! Inverse encoder: turns a rendered Vietnamese NFC word back into canonical
//! raw keystrokes for a given `MethodSpec`.
//!
//! Used by:
//! 1. Backspace semantics (delete last rendered character, re-derive raw keys).
//! 2. Corpus round-trip tests (generate keystrokes for every Vietnamese word).

use alloc::vec::Vec;
use vkey_methods::MethodSpec;

use crate::unicode::{Tone, VowelMark, decompose};

/// Encode a Vietnamese NFC word into keystrokes for `method`.
pub fn inverse_encode(word: &str, method: &MethodSpec) -> Vec<char> {
    let mut keys = Vec::with_capacity(word.len() + 3);
    let mut word_tone = Tone::None;
    let mut has_u_horn = false;
    let mut has_o_horn = false;
    let mut has_a_breve = false;

    let chars: Vec<char> = word.chars().collect();
    // Somebody who types `ĐỒNG` holds Shift for the marks as well.
    let is_upper = chars.len() > 1 && chars.iter().all(|c| c.is_uppercase());
    let cased = |key: char| {
        if is_upper {
            key.to_ascii_uppercase()
        } else {
            key
        }
    };
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];
        let Some(dec) = decompose(ch) else {
            keys.push(ch);
            i += 1;
            continue;
        };

        let base_cased = if dec.upper {
            dec.base.to_ascii_uppercase()
        } else {
            dec.base
        };

        if dec.tone != Tone::None {
            word_tone = dec.tone;
        }

        // Stroke on `đ` / `Đ`
        if dec.stroked_d {
            keys.push(base_cased);
            if let Some(k) = method.key_for_stroke() {
                keys.push(cased(k));
            }
            i += 1;
            continue;
        }

        // Special compound `ươ`: emit `u`, `o`, then a single horn key (`w` or `7`)
        if dec.base == 'u'
            && dec.mark == VowelMark::Horn
            && i + 1 < chars.len()
            && let Some(next) = decompose(chars[i + 1])
            && next.base == 'o'
            && next.mark == VowelMark::Horn
        {
            if next.tone != Tone::None {
                word_tone = next.tone;
            }
            let next_cased = if next.upper { 'O' } else { 'o' };
            keys.push(base_cased);
            keys.push(next_cased);
            if let Some(k) = method.key_for_horn() {
                keys.push(cased(k));
            }
            has_u_horn = true;
            has_o_horn = true;
            i += 2;
            continue;
        }

        keys.push(base_cased);

        match dec.mark {
            VowelMark::None => {
                // Double unmarked `oo` (e.g. `xoong`, `boong`) requires a 3rd `o` in same-key
                // circumflex methods (Telex `ooo` -> `oo`) so it doesn't collapse into `ô`.
                if method.is_circumflex_same_key(dec.base)
                    && i > 0
                    && decompose(chars[i - 1])
                        .is_some_and(|prev| prev.base == dec.base && prev.mark == VowelMark::None)
                {
                    keys.push(base_cased);
                }
            }
            VowelMark::Circumflex => {
                if let Some(k) = method.key_for_circumflex(dec.base) {
                    keys.push(cased(k));
                }
            }
            VowelMark::Breve => {
                if !has_a_breve {
                    if let Some(k) = method.key_for_breve() {
                        keys.push(cased(k));
                    }
                    has_a_breve = true;
                }
            }
            VowelMark::Horn => {
                if (dec.base == 'u' && !has_u_horn) || (dec.base == 'o' && !has_o_horn) {
                    if let Some(k) = method.key_for_horn() {
                        keys.push(cased(k));
                    }
                    if dec.base == 'u' {
                        has_u_horn = true;
                    } else {
                        has_o_horn = true;
                    }
                }
            }
        }

        i += 1;
    }

    if let Some(tone_op) = word_tone.to_op()
        && let Some(k) = method.key_for_tone(tone_op)
    {
        keys.push(cased(k));
    }

    keys
}
