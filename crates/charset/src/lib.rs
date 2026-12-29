#![no_std]

extern crate alloc;

use alloc::string::String;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Charset {
    Unicode,
    Tcvn3,
    VniWindows,
    Viscii,
}

impl Charset {
    pub fn display_name(self) -> &'static str {
        match self {
            Charset::Unicode => "Unicode (NFC)",
            Charset::Tcvn3 => "TCVN3 (ABC)",
            Charset::VniWindows => "VNI-Windows",
            Charset::Viscii => "VISCII",
        }
    }
}

/// Convert text from `from` charset to `to` charset.
/// Unicode input (including macOS Finder / PDF NFD combining sequences) is always normalized to NFC.
pub fn convert(input: &str, from: Charset, to: Charset) -> String {
    if from == to {
        return if from == Charset::Unicode {
            normalize_vietnamese_nfc(input)
        } else {
            String::from(input)
        };
    }
    let unicode = to_unicode(input, from);
    from_unicode(&unicode, to)
}

/// Whether `converted`, the result of [`convert`], still says all that `input` says. Old encodings
/// lack some characters, for example TCVN3 every capital with a tone.
pub fn is_lossless(input: &str, from: Charset, converted: &str, to: Charset) -> bool {
    to_unicode(input, from) == to_unicode(converted, to)
}

pub fn to_unicode(input: &str, from: Charset) -> String {
    match from {
        Charset::Unicode => normalize_vietnamese_nfc(input),
        Charset::Tcvn3 => tcvn3_to_unicode(input),
        Charset::VniWindows => vni_to_unicode(input),
        Charset::Viscii => viscii_to_unicode(input),
    }
}

pub fn from_unicode(input: &str, to: Charset) -> String {
    let nfc = normalize_vietnamese_nfc(input);
    match to {
        Charset::Unicode => nfc,
        Charset::Tcvn3 => unicode_to_tcvn3(&nfc),
        Charset::VniWindows => unicode_to_vni(&nfc),
        Charset::Viscii => unicode_to_viscii(&nfc),
    }
}

// ---------------------------------------------------------------------------
// Zero-dependency Vietnamese NFD -> NFC normalizer (macOS Finder / PDF paste)
// ---------------------------------------------------------------------------

// Vowel mark IDs: 0 = None, 1 = Breve (U+0306), 2 = Circumflex (U+0302), 3 = Horn (U+031B)
// Tone IDs: 0 = None, 1 = Grave (U+0300), 2 = Acute (U+0301), 3 = Hook (U+0309), 4 = Tilde (U+0303), 5 = Dot (U+0323)
const VN_NFC_VOWELS: &[(char, u8, [char; 6])] = &[
    ('a', 0, ['a', 'à', 'á', 'ả', 'ã', 'ạ']),
    ('a', 1, ['ă', 'ằ', 'ắ', 'ẳ', 'ẵ', 'ặ']),
    ('a', 2, ['â', 'ầ', 'ấ', 'ẩ', 'ẫ', 'ậ']),
    ('A', 0, ['A', 'À', 'Á', 'Ả', 'Ã', 'Ạ']),
    ('A', 1, ['Ă', 'Ằ', 'Ắ', 'Ẳ', 'Ẵ', 'Ặ']),
    ('A', 2, ['Â', 'Ầ', 'Ấ', 'Ẩ', 'Ẫ', 'Ậ']),
    ('e', 0, ['e', 'è', 'é', 'ẻ', 'ẽ', 'ẹ']),
    ('e', 2, ['ê', 'ề', 'ế', 'ể', 'ễ', 'ệ']),
    ('E', 0, ['E', 'È', 'É', 'Ẻ', 'Ẽ', 'Ẹ']),
    ('E', 2, ['Ê', 'Ề', 'Ế', 'Ể', 'Ễ', 'Ệ']),
    ('i', 0, ['i', 'ì', 'í', 'ỉ', 'ĩ', 'ị']),
    ('I', 0, ['I', 'Ì', 'Í', 'Ỉ', 'Ĩ', 'Ị']),
    ('o', 0, ['o', 'ò', 'ó', 'ỏ', 'õ', 'ọ']),
    ('o', 2, ['ô', 'ồ', 'ố', 'ổ', 'ỗ', 'ộ']),
    ('o', 3, ['ơ', 'ờ', 'ớ', 'ở', 'ỡ', 'ợ']),
    ('O', 0, ['O', 'Ò', 'Ó', 'Ỏ', 'Õ', 'Ọ']),
    ('O', 2, ['Ô', 'Ồ', 'Ố', 'Ổ', 'Ỗ', 'Ộ']),
    ('O', 3, ['Ơ', 'Ờ', 'Ớ', 'Ở', 'Ỡ', 'Ợ']),
    ('u', 0, ['u', 'ù', 'ú', 'ủ', 'ũ', 'ụ']),
    ('u', 3, ['ư', 'ừ', 'ứ', 'ử', 'ữ', 'ự']),
    ('U', 0, ['U', 'Ù', 'Ú', 'Ủ', 'Ũ', 'Ụ']),
    ('U', 3, ['Ư', 'Ừ', 'Ứ', 'Ử', 'Ữ', 'Ự']),
    ('y', 0, ['y', 'ỳ', 'ý', 'ỷ', 'ỹ', 'ỵ']),
    ('Y', 0, ['Y', 'Ỳ', 'Ý', 'Ỷ', 'Ỹ', 'Ỵ']),
];

fn is_vn_combining(ch: char) -> bool {
    matches!(
        ch,
        '\u{0300}'
            | '\u{0301}'
            | '\u{0309}'
            | '\u{0303}'
            | '\u{0323}'
            | '\u{0306}'
            | '\u{0302}'
            | '\u{031B}'
            | '\u{0335}'
            | '\u{0336}'
    )
}

fn decompose_vn_vowel(ch: char) -> Option<(char, u8, usize)> {
    for &(base, mark, tones) in VN_NFC_VOWELS {
        if let Some(tone_idx) = tones.iter().position(|&c| c == ch) {
            return Some((base, mark, tone_idx));
        }
    }
    None
}

fn compose_vn_vowel(base: char, mark: u8, tone_idx: usize) -> Option<char> {
    VN_NFC_VOWELS
        .iter()
        .find(|&&(b, m, _)| b == base && m == mark)
        .map(|&(_, _, tones)| tones[tone_idx])
}

/// Normalize decomposed Vietnamese NFD combining sequences (in canonical or arbitrary mark order)
/// into precomposed Unicode NFC without pulling large general Unicode tables into WASM.
pub fn normalize_vietnamese_nfc(input: &str) -> String {
    if !input.chars().any(is_vn_combining) {
        return String::from(input);
    }

    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if matches!(ch, 'd' | 'D')
            && let Some(&('\u{0335}' | '\u{0336}')) = chars.peek()
        {
            chars.next();
            out.push(if ch == 'd' { 'đ' } else { 'Đ' });
            continue;
        }

        if let Some((base, mut mark, mut tone)) = decompose_vn_vowel(ch) {
            while let Some(&comb) = chars.peek() {
                let next_mark = match comb {
                    '\u{0306}' if mark == 0 => Some(1u8),
                    '\u{0302}' if mark == 0 => Some(2u8),
                    '\u{031B}' if mark == 0 => Some(3u8),
                    _ => None,
                };
                if let Some(nm) = next_mark
                    && compose_vn_vowel(base, nm, tone).is_some()
                {
                    mark = nm;
                    chars.next();
                    continue;
                }

                let next_tone = match comb {
                    '\u{0300}' if tone == 0 => Some(1usize),
                    '\u{0301}' if tone == 0 => Some(2usize),
                    '\u{0309}' if tone == 0 => Some(3usize),
                    '\u{0303}' if tone == 0 => Some(4usize),
                    '\u{0323}' if tone == 0 => Some(5usize),
                    _ => None,
                };
                if let Some(nt) = next_tone
                    && compose_vn_vowel(base, mark, nt).is_some()
                {
                    tone = nt;
                    chars.next();
                    continue;
                }
                break;
            }
            out.push(compose_vn_vowel(base, mark, tone).unwrap_or(ch));
        } else {
            out.push(ch);
        }
    }

    out
}

// ---------------------------------------------------------------------------
// Canonical Vietnamese character order (134 accented letters + đ/Đ)
// ---------------------------------------------------------------------------

// TCVN3 (ABC) single-byte codepoints (represented as Unicode Latin-1 chars U+0080..U+00FF
// for UTF-8 strings pasted from TCVN3 documents / clipboard).
const TCVN3_PAIRS: &[(char, char)] = &[
    ('à', '\u{00B5}'),
    ('á', '\u{00B8}'),
    ('ả', '\u{00B6}'),
    ('ã', '\u{00B7}'),
    ('ạ', '\u{00B9}'),
    ('ă', '\u{00A8}'),
    ('ằ', '\u{00BB}'),
    ('ắ', '\u{00BE}'),
    ('ẳ', '\u{00BC}'),
    ('ẵ', '\u{00BD}'),
    ('ặ', '\u{00C6}'),
    ('â', '\u{00A9}'),
    ('ầ', '\u{00C7}'),
    ('ấ', '\u{00CA}'),
    ('ẩ', '\u{00C8}'),
    ('ẫ', '\u{00C9}'),
    ('ậ', '\u{00CB}'),
    ('è', '\u{00CC}'),
    ('é', '\u{00D0}'),
    ('ẻ', '\u{00CE}'),
    ('ẽ', '\u{00CF}'),
    ('ẹ', '\u{00D1}'),
    ('ê', '\u{00AA}'),
    ('ề', '\u{00D2}'),
    ('ế', '\u{00D5}'),
    ('ể', '\u{00D3}'),
    ('ễ', '\u{00D4}'),
    ('ệ', '\u{00D6}'),
    ('ì', '\u{00D7}'),
    ('í', '\u{00DD}'),
    ('ỉ', '\u{00D8}'),
    ('ĩ', '\u{00DC}'),
    ('ị', '\u{00DE}'),
    ('ò', '\u{00DF}'),
    ('ó', '\u{00E3}'),
    ('ỏ', '\u{00E1}'),
    ('õ', '\u{00E2}'),
    ('ọ', '\u{00E4}'),
    ('ô', '\u{00AB}'),
    ('ồ', '\u{00E5}'),
    ('ố', '\u{00E8}'),
    ('ổ', '\u{00E6}'),
    ('ỗ', '\u{00E7}'),
    ('ộ', '\u{00E9}'),
    ('ơ', '\u{00AC}'),
    ('ờ', '\u{00EA}'),
    ('ớ', '\u{00ED}'),
    ('ở', '\u{00EB}'),
    ('ỡ', '\u{00EC}'),
    ('ợ', '\u{00EE}'),
    ('ù', '\u{00EF}'),
    ('ú', '\u{00F3}'),
    ('ủ', '\u{00F1}'),
    ('ũ', '\u{00F2}'),
    ('ụ', '\u{00F4}'),
    ('ư', '\u{00AD}'),
    ('ừ', '\u{00F5}'),
    ('ứ', '\u{00F8}'),
    ('ử', '\u{00F6}'),
    ('ữ', '\u{00F7}'),
    ('ự', '\u{00F9}'),
    ('ỳ', '\u{00FA}'),
    ('ý', '\u{00FD}'),
    ('ỷ', '\u{00FB}'),
    ('ỹ', '\u{00FC}'),
    ('ỵ', '\u{00FE}'),
    ('đ', '\u{00AE}'),
    // Uppercase base vowels with diacritics (TCVN3 only encodes Ă, Â, Ê, Ô, Ơ, Ư, Đ)
    ('Ă', '\u{00A1}'),
    ('Â', '\u{00A2}'),
    ('Ê', '\u{00A3}'),
    ('Ô', '\u{00A4}'),
    ('Ơ', '\u{00A5}'),
    ('Ư', '\u{00A6}'),
    ('Đ', '\u{00A7}'),
];

fn unicode_to_tcvn3(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if let Some(&(_, tcvn)) = TCVN3_PAIRS.iter().find(|&&(u, _)| u == ch) {
            out.push(tcvn);
        } else {
            // TCVN3 lacks distinct codepoints for uppercase toned vowels; fall back to lowercase TCVN3
            let lower = ch.to_lowercase().next().unwrap_or(ch);
            if lower != ch
                && let Some(&(_, tcvn)) = TCVN3_PAIRS.iter().find(|&&(u, _)| u == lower)
            {
                out.push(tcvn);
                continue;
            }
            out.push(ch);
        }
    }
    out
}

fn tcvn3_to_unicode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if let Some(&(u, _)) = TCVN3_PAIRS.iter().find(|&&(_, tcvn)| tcvn == ch) {
            out.push(u);
        } else {
            out.push(ch);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// VNI-Windows (1 or 2 Latin-1 chars per Vietnamese character)
// ---------------------------------------------------------------------------

const VNI_PAIRS: &[(char, &str)] = &[
    // a
    ('à', "a\u{00F8}"),
    ('á', "a\u{00F9}"),
    ('ả', "a\u{00FB}"),
    ('ã', "a\u{00F5}"),
    ('ạ', "a\u{00EF}"),
    ('ă', "a\u{00EA}"),
    ('ằ', "a\u{00E8}"),
    ('ắ', "a\u{00E9}"),
    ('ẳ', "a\u{00FA}"),
    ('ẵ', "a\u{00FC}"),
    ('ặ', "a\u{00EB}"),
    ('â', "a\u{00E2}"),
    ('ầ', "a\u{00E0}"),
    ('ấ', "a\u{00E1}"),
    ('ẩ', "a\u{00E5}"),
    ('ẫ', "a\u{00E3}"),
    ('ậ', "a\u{00E4}"),
    ('À', "A\u{00D8}"),
    ('Á', "A\u{00D9}"),
    ('Ả', "A\u{00DB}"),
    ('Ã', "A\u{00D5}"),
    ('Ạ', "A\u{00CF}"),
    ('Ă', "A\u{00CA}"),
    ('Ằ', "A\u{00C8}"),
    ('Ắ', "A\u{00C9}"),
    ('Ẳ', "A\u{00DA}"),
    ('Ẵ', "A\u{00DC}"),
    ('Ặ', "A\u{00CB}"),
    ('Â', "A\u{00C2}"),
    ('Ầ', "A\u{00C0}"),
    ('Ấ', "A\u{00C1}"),
    ('Ẩ', "A\u{00C5}"),
    ('Ẫ', "A\u{00C3}"),
    ('Ậ', "A\u{00C4}"),
    // e
    ('è', "e\u{00F8}"),
    ('é', "e\u{00F9}"),
    ('ẻ', "e\u{00FB}"),
    ('ẽ', "e\u{00F5}"),
    ('ẹ', "e\u{00EF}"),
    ('ê', "e\u{00E2}"),
    ('ề', "e\u{00E0}"),
    ('ế', "e\u{00E1}"),
    ('ể', "e\u{00E5}"),
    ('ễ', "e\u{00E3}"),
    ('ệ', "e\u{00E4}"),
    ('È', "E\u{00D8}"),
    ('É', "E\u{00D9}"),
    ('Ẻ', "E\u{00DB}"),
    ('Ẽ', "E\u{00D5}"),
    ('Ẹ', "E\u{00CF}"),
    ('Ê', "E\u{00C2}"),
    ('Ề', "E\u{00C0}"),
    ('Ế', "E\u{00C1}"),
    ('Ể', "E\u{00C5}"),
    ('Ễ', "E\u{00C3}"),
    ('Ệ', "E\u{00C4}"),
    // i
    ('ì', "\u{00EC}"),
    ('í', "\u{00ED}"),
    ('ỉ', "\u{00E6}"),
    ('ĩ', "\u{00F3}"),
    ('ị', "\u{00F2}"),
    ('Ì', "\u{00CC}"),
    ('Í', "\u{00CD}"),
    ('Ỉ', "\u{00C6}"),
    ('Ĩ', "\u{00D3}"),
    ('Ị', "\u{00D2}"),
    // o
    ('ò', "o\u{00F8}"),
    ('ó', "o\u{00F9}"),
    ('ỏ', "o\u{00FB}"),
    ('õ', "o\u{00F5}"),
    ('ọ', "o\u{00EF}"),
    ('ô', "o\u{00E2}"),
    ('ồ', "o\u{00E0}"),
    ('ố', "o\u{00E1}"),
    ('ổ', "o\u{00E5}"),
    ('ỗ', "o\u{00E3}"),
    ('ộ', "o\u{00E4}"),
    ('ơ', "\u{00F4}"),
    ('ờ', "\u{00F4}\u{00F8}"),
    ('ớ', "\u{00F4}\u{00F9}"),
    ('ở', "\u{00F4}\u{00FB}"),
    ('ỡ', "\u{00F4}\u{00F5}"),
    ('ợ', "\u{00F4}\u{00EF}"),
    ('Ò', "O\u{00D8}"),
    ('Ó', "O\u{00D9}"),
    ('Ỏ', "O\u{00DB}"),
    ('Õ', "O\u{00D5}"),
    ('Ọ', "O\u{00CF}"),
    ('Ô', "O\u{00C2}"),
    ('Ồ', "O\u{00C0}"),
    ('Ố', "O\u{00C1}"),
    ('Ổ', "O\u{00C5}"),
    ('Ỗ', "O\u{00C3}"),
    ('Ộ', "O\u{00C4}"),
    ('Ơ', "\u{00D4}"),
    ('Ờ', "\u{00D4}\u{00D8}"),
    ('Ớ', "\u{00D4}\u{00D9}"),
    ('Ở', "\u{00D4}\u{00DB}"),
    ('Ỡ', "\u{00D4}\u{00D5}"),
    ('Ợ', "\u{00D4}\u{00CF}"),
    // u
    ('ù', "u\u{00F8}"),
    ('ú', "u\u{00F9}"),
    ('ủ', "u\u{00FB}"),
    ('ũ', "u\u{00F5}"),
    ('ụ', "u\u{00EF}"),
    ('ư', "\u{00F6}"),
    ('ừ', "\u{00F6}\u{00F8}"),
    ('ứ', "\u{00F6}\u{00F9}"),
    ('ử', "\u{00F6}\u{00FB}"),
    ('ữ', "\u{00F6}\u{00F5}"),
    ('ự', "\u{00F6}\u{00EF}"),
    ('Ù', "U\u{00D8}"),
    ('Ú', "U\u{00D9}"),
    ('Ủ', "U\u{00DB}"),
    ('Ũ', "U\u{00D5}"),
    ('Ụ', "U\u{00CF}"),
    ('Ư', "\u{00D6}"),
    ('Ừ', "\u{00D6}\u{00D8}"),
    ('Ứ', "\u{00D6}\u{00D9}"),
    ('Ử', "\u{00D6}\u{00DB}"),
    ('Ữ', "\u{00D6}\u{00D5}"),
    ('Ự', "\u{00D6}\u{00CF}"),
    // y
    ('ỳ', "y\u{00F8}"),
    ('ý', "y\u{00F9}"),
    ('ỷ', "y\u{00FB}"),
    ('ỹ', "y\u{00F5}"),
    ('ỵ', "\u{00EE}"),
    ('Ỳ', "Y\u{00D8}"),
    ('Ý', "Y\u{00D9}"),
    ('Ỷ', "Y\u{00DB}"),
    ('Ỹ', "Y\u{00D5}"),
    ('Ỵ', "\u{00CE}"),
    // d
    ('đ', "\u{00F1}"),
    ('Đ', "\u{00D1}"),
];

fn unicode_to_vni(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + input.len() / 4);
    for ch in input.chars() {
        if let Some(&(_, vni)) = VNI_PAIRS.iter().find(|&&(u, _)| u == ch) {
            out.push_str(vni);
        } else {
            out.push(ch);
        }
    }
    out
}

fn vni_to_unicode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        // Match longest VNI sequence first (2-char sequences before 1-char sequences).
        let mut matched = None;
        for &(u, vni) in VNI_PAIRS {
            if rest.starts_with(vni) {
                match matched {
                    None => matched = Some((u, vni.len())),
                    Some((_, best_len)) if vni.len() > best_len => matched = Some((u, vni.len())),
                    _ => {}
                }
            }
        }
        if let Some((u, len)) = matched {
            out.push(u);
            rest = &rest[len..];
        } else {
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    out
}

// ---------------------------------------------------------------------------
// VISCII (RFC 1456, single-byte table represented as Latin-1 chars)
// ---------------------------------------------------------------------------

// Exact RFC 1456 VISCII table: 6 C0 codepoints + all 128 high bytes 0x80..=0xFF = 134 unique chars.
const VISCII_PAIRS: &[(char, char)] = &[
    // Uppercase (67)
    ('À', '\u{00C0}'),
    ('Á', '\u{00C1}'),
    ('Â', '\u{00C2}'),
    ('Ã', '\u{00C3}'),
    ('Ả', '\u{00C4}'),
    ('Ă', '\u{00C5}'),
    ('Ạ', '\u{0080}'),
    ('Ắ', '\u{0081}'),
    ('Ằ', '\u{0082}'),
    ('Ẳ', '\u{0002}'),
    ('Ẵ', '\u{0005}'),
    ('Ặ', '\u{0083}'),
    ('Ấ', '\u{0084}'),
    ('Ầ', '\u{0085}'),
    ('Ẩ', '\u{0086}'),
    ('Ẫ', '\u{0006}'),
    ('Ậ', '\u{0087}'),
    ('È', '\u{00C8}'),
    ('É', '\u{00C9}'),
    ('Ê', '\u{00CA}'),
    ('Ẻ', '\u{00CB}'),
    ('Ẽ', '\u{0088}'),
    ('Ẹ', '\u{0089}'),
    ('Ế', '\u{008A}'),
    ('Ề', '\u{008B}'),
    ('Ể', '\u{008C}'),
    ('Ễ', '\u{008D}'),
    ('Ệ', '\u{008E}'),
    ('Ì', '\u{00CC}'),
    ('Í', '\u{00CD}'),
    ('Ỉ', '\u{009B}'),
    ('Ĩ', '\u{00CE}'),
    ('Ị', '\u{0098}'),
    ('Ò', '\u{00D2}'),
    ('Ó', '\u{00D3}'),
    ('Ô', '\u{00D4}'),
    ('Õ', '\u{00A0}'),
    ('Ỏ', '\u{0099}'),
    ('Ọ', '\u{009A}'),
    ('Ố', '\u{008F}'),
    ('Ồ', '\u{0090}'),
    ('Ổ', '\u{0091}'),
    ('Ỗ', '\u{0092}'),
    ('Ộ', '\u{0093}'),
    ('Ơ', '\u{00B4}'),
    ('Ớ', '\u{0095}'),
    ('Ờ', '\u{0096}'),
    ('Ở', '\u{0097}'),
    ('Ỡ', '\u{00B3}'),
    ('Ợ', '\u{0094}'),
    ('Ù', '\u{00D9}'),
    ('Ú', '\u{00DA}'),
    ('Ủ', '\u{009C}'),
    ('Ũ', '\u{009D}'),
    ('Ụ', '\u{009E}'),
    ('Ư', '\u{00BF}'),
    ('Ứ', '\u{00BA}'),
    ('Ừ', '\u{00BB}'),
    ('Ử', '\u{00BC}'),
    ('Ữ', '\u{00FF}'),
    ('Ự', '\u{00B9}'),
    ('Ỳ', '\u{009F}'),
    ('Ý', '\u{00DD}'),
    ('Ỷ', '\u{0014}'),
    ('Ỹ', '\u{0019}'),
    ('Ỵ', '\u{001E}'),
    ('Đ', '\u{00D0}'),
    // Lowercase (67)
    ('à', '\u{00E0}'),
    ('á', '\u{00E1}'),
    ('â', '\u{00E2}'),
    ('ã', '\u{00E3}'),
    ('ả', '\u{00E4}'),
    ('ă', '\u{00E5}'),
    ('ạ', '\u{00D5}'),
    ('ắ', '\u{00A1}'),
    ('ằ', '\u{00A2}'),
    ('ẳ', '\u{00C6}'),
    ('ẵ', '\u{00C7}'),
    ('ặ', '\u{00A3}'),
    ('ấ', '\u{00A4}'),
    ('ầ', '\u{00A5}'),
    ('ẩ', '\u{00A6}'),
    ('ẫ', '\u{00E7}'),
    ('ậ', '\u{00A7}'),
    ('è', '\u{00E8}'),
    ('é', '\u{00E9}'),
    ('ê', '\u{00EA}'),
    ('ẻ', '\u{00EB}'),
    ('ẽ', '\u{00A8}'),
    ('ẹ', '\u{00A9}'),
    ('ế', '\u{00AA}'),
    ('ề', '\u{00AB}'),
    ('ể', '\u{00AC}'),
    ('ễ', '\u{00AD}'),
    ('ệ', '\u{00AE}'),
    ('ì', '\u{00EC}'),
    ('í', '\u{00ED}'),
    ('ỉ', '\u{00EF}'),
    ('ĩ', '\u{00EE}'),
    ('ị', '\u{00B8}'),
    ('ò', '\u{00F2}'),
    ('ó', '\u{00F3}'),
    ('ô', '\u{00F4}'),
    ('õ', '\u{00F5}'),
    ('ỏ', '\u{00F6}'),
    ('ọ', '\u{00F7}'),
    ('ố', '\u{00AF}'),
    ('ồ', '\u{00B0}'),
    ('ổ', '\u{00B1}'),
    ('ỗ', '\u{00B2}'),
    ('ộ', '\u{00B5}'),
    ('ơ', '\u{00BD}'),
    ('ớ', '\u{00BE}'),
    ('ờ', '\u{00B6}'),
    ('ở', '\u{00B7}'),
    ('ỡ', '\u{00DE}'),
    ('ợ', '\u{00FE}'),
    ('ù', '\u{00F9}'),
    ('ú', '\u{00FA}'),
    ('ủ', '\u{00FC}'),
    ('ũ', '\u{00FB}'),
    ('ụ', '\u{00F8}'),
    ('ư', '\u{00DF}'),
    ('ứ', '\u{00D1}'),
    ('ừ', '\u{00D7}'),
    ('ử', '\u{00D8}'),
    ('ữ', '\u{00E6}'),
    ('ự', '\u{00F1}'),
    ('ỳ', '\u{00CF}'),
    ('ý', '\u{00FD}'),
    ('ỷ', '\u{00D6}'),
    ('ỹ', '\u{00DB}'),
    ('ỵ', '\u{00DC}'),
    ('đ', '\u{00F0}'),
];

fn unicode_to_viscii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if let Some(&(_, v)) = VISCII_PAIRS.iter().find(|&&(u, _)| u == ch) {
            out.push(v);
        } else {
            out.push(ch);
        }
    }
    out
}

fn viscii_to_unicode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if let Some(&(u, _)) = VISCII_PAIRS.iter().find(|&&(_, v)| v == ch) {
            out.push(u);
        } else {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn characters_missing_from_an_encoding_are_noticed() {
        for (text, to, lossless) in [
            ("cộng hòa", Charset::Tcvn3, true),
            ("CỘNG HÒA", Charset::Tcvn3, false),
            ("CỘNG HÒA", Charset::VniWindows, true),
            ("3 × 4", Charset::Tcvn3, false),
        ] {
            let converted = convert(text, Charset::Unicode, to);
            let result = is_lossless(text, Charset::Unicode, &converted, to);
            assert_eq!(result, lossless, "{text}");
        }
    }

    #[test]
    fn roundtrip_tcvn3_lowercase() {
        let sample = "tiếng việt thật đẹp và giản dị";
        let encoded = convert(sample, Charset::Unicode, Charset::Tcvn3);
        assert_ne!(encoded, sample);
        let decoded = convert(&encoded, Charset::Tcvn3, Charset::Unicode);
        assert_eq!(decoded, sample);
    }

    #[test]
    fn roundtrip_vni_windows_mixed_case() {
        let sample = "Tiếng Việt — Ăn Ốc Ướp Ớt Đỏ!";
        let encoded = convert(sample, Charset::Unicode, Charset::VniWindows);
        assert_ne!(encoded, sample);
        let decoded = convert(&encoded, Charset::VniWindows, Charset::Unicode);
        assert_eq!(decoded, sample);
    }

    #[test]
    fn identity_conversion_is_noop() {
        let sample = "Xin chào Việt Nam 123";
        assert_eq!(convert(sample, Charset::Unicode, Charset::Unicode), sample);
    }

    #[test]
    fn viscii_full_alphabet_unique_and_roundtrip() {
        use alloc::collections::BTreeSet;
        assert_eq!(VISCII_PAIRS.len(), 134);
        let mut src_set = BTreeSet::new();
        let mut dst_set = BTreeSet::new();
        let mut all_unicode = String::new();
        for &(u, v) in VISCII_PAIRS {
            assert!(src_set.insert(u), "duplicate VISCII source char {u:?}");
            assert!(
                dst_set.insert(v),
                "duplicate VISCII target byte {v:?} for {u:?}"
            );
            all_unicode.push(u);
        }
        let encoded = convert(&all_unicode, Charset::Unicode, Charset::Viscii);
        let decoded = convert(&encoded, Charset::Viscii, Charset::Unicode);
        assert_eq!(decoded, all_unicode);
    }

    #[test]
    fn tcvn3_and_vni_tables_have_unique_encodings() {
        use alloc::collections::BTreeSet;
        let mut tcvn_dst = BTreeSet::new();
        for &(u, t) in TCVN3_PAIRS {
            assert!(tcvn_dst.insert(t), "duplicate TCVN3 target {t:?} for {u:?}");
        }
        let mut vni_dst = BTreeSet::new();
        for &(u, v) in VNI_PAIRS {
            assert!(vni_dst.insert(v), "duplicate VNI target {v:?} for {u:?}");
        }
    }

    #[test]
    fn normalizes_nfd_vietnamese_before_converting_to_all_charsets() {
        // Canonical NFD: "Tiếng Việt — Ướp Ớt Đỏ":
        // 'ệ' in canonical NFD has dot below (U+0323, CCC=220) BEFORE circumflex (U+0302, CCC=230)!
        // 'ớ' in canonical NFD has horn (U+031B, CCC=216) BEFORE acute (U+0301, CCC=230)!
        let nfd = "Tie\u{0302}\u{0301}ng Vie\u{0323}\u{0302}t \u{2014} U\u{031B}o\u{031B}\u{0301}p O\u{031B}\u{0301}t D\u{0335}o\u{0309}";
        let expected_nfc = "Tiếng Việt — Ướp Ớt Đỏ";

        assert_eq!(
            convert(nfd, Charset::Unicode, Charset::Unicode),
            expected_nfc
        );
        for target in [Charset::Tcvn3, Charset::VniWindows, Charset::Viscii] {
            assert_eq!(
                convert(nfd, Charset::Unicode, target),
                convert(expected_nfc, Charset::Unicode, target),
                "NFD vs NFC mismatch for {target:?}"
            );
        }
    }

    /// Codes from RFC 1456, cross-checked against glibc's VISCII and TCVN-5712 tables.
    #[test]
    fn viscii_matches_rfc_1456() {
        let lower = "ắằẳẵặấầẩẫậđ";
        let bytes: Vec<u32> = from_unicode(lower, Charset::Viscii)
            .chars()
            .map(u32::from)
            .collect();
        assert_eq!(
            bytes,
            [
                0xA1, 0xA2, 0xC6, 0xC7, 0xA3, 0xA4, 0xA5, 0xA6, 0xE7, 0xA7, 0xF0
            ]
        );
        // No two letters may share a code, or converting back would lose text.
        let mut codes: Vec<char> = VISCII_PAIRS.iter().map(|p| p.1).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), VISCII_PAIRS.len());
    }
}
