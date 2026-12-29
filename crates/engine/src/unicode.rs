//! Precomposed NFC Unicode table for Vietnamese characters.

use vkey_methods::ToneOp;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VowelMark {
    None,
    Circumflex, // â, ê, ô
    Breve,      // ă
    Horn,       // ơ, ư
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tone {
    None,
    Acute, // sắc
    Grave, // huyền
    Hook,  // hỏi
    Tilde, // ngã
    Dot,   // nặng
}

impl Tone {
    pub fn from_op(op: ToneOp) -> Option<Self> {
        match op {
            ToneOp::Acute => Some(Tone::Acute),
            ToneOp::Grave => Some(Tone::Grave),
            ToneOp::Hook => Some(Tone::Hook),
            ToneOp::Tilde => Some(Tone::Tilde),
            ToneOp::Dot => Some(Tone::Dot),
            ToneOp::Clear => None,
        }
    }

    pub fn to_op(self) -> Option<ToneOp> {
        match self {
            Tone::None => None,
            Tone::Acute => Some(ToneOp::Acute),
            Tone::Grave => Some(ToneOp::Grave),
            Tone::Hook => Some(ToneOp::Hook),
            Tone::Tilde => Some(ToneOp::Tilde),
            Tone::Dot => Some(ToneOp::Dot),
        }
    }

    fn idx(self) -> usize {
        match self {
            Tone::None => 0,
            Tone::Acute => 1,
            Tone::Grave => 2,
            Tone::Hook => 3,
            Tone::Tilde => 4,
            Tone::Dot => 5,
        }
    }
}

/// 12 Vietnamese vowel rows × 6 tones (None, Acute, Grave, Hook, Tilde, Dot).
const LOWER_VOWELS: [(char, VowelMark, [char; 6]); 12] = [
    ('a', VowelMark::None, ['a', 'á', 'à', 'ả', 'ã', 'ạ']),
    ('a', VowelMark::Breve, ['ă', 'ắ', 'ằ', 'ẳ', 'ẵ', 'ặ']),
    ('a', VowelMark::Circumflex, ['â', 'ấ', 'ầ', 'ẩ', 'ẫ', 'ậ']),
    ('e', VowelMark::None, ['e', 'é', 'è', 'ẻ', 'ẽ', 'ẹ']),
    ('e', VowelMark::Circumflex, ['ê', 'ế', 'ề', 'ể', 'ễ', 'ệ']),
    ('i', VowelMark::None, ['i', 'í', 'ì', 'ỉ', 'ĩ', 'ị']),
    ('o', VowelMark::None, ['o', 'ó', 'ò', 'ỏ', 'õ', 'ọ']),
    ('o', VowelMark::Circumflex, ['ô', 'ố', 'ồ', 'ổ', 'ỗ', 'ộ']),
    ('o', VowelMark::Horn, ['ơ', 'ớ', 'ờ', 'ở', 'ỡ', 'ợ']),
    ('u', VowelMark::None, ['u', 'ú', 'ù', 'ủ', 'ũ', 'ụ']),
    ('u', VowelMark::Horn, ['ư', 'ứ', 'ừ', 'ử', 'ữ', 'ự']),
    ('y', VowelMark::None, ['y', 'ý', 'ỳ', 'ỷ', 'ỹ', 'ỵ']),
];

const UPPER_VOWELS: [(char, VowelMark, [char; 6]); 12] = [
    ('a', VowelMark::None, ['A', 'Á', 'À', 'Ả', 'Ã', 'Ạ']),
    ('a', VowelMark::Breve, ['Ă', 'Ắ', 'Ằ', 'Ẳ', 'Ẵ', 'Ặ']),
    ('a', VowelMark::Circumflex, ['Â', 'Ấ', 'Ầ', 'Ẩ', 'Ẫ', 'Ậ']),
    ('e', VowelMark::None, ['E', 'É', 'È', 'Ẻ', 'Ẽ', 'Ẹ']),
    ('e', VowelMark::Circumflex, ['Ê', 'Ế', 'Ề', 'Ể', 'Ễ', 'Ệ']),
    ('i', VowelMark::None, ['I', 'Í', 'Ì', 'Ỉ', 'Ĩ', 'Ị']),
    ('o', VowelMark::None, ['O', 'Ó', 'Ò', 'Ỏ', 'Õ', 'Ọ']),
    ('o', VowelMark::Circumflex, ['Ô', 'Ố', 'Ồ', 'Ổ', 'Ỗ', 'Ộ']),
    ('o', VowelMark::Horn, ['Ơ', 'Ớ', 'Ờ', 'Ở', 'Ỡ', 'Ợ']),
    ('u', VowelMark::None, ['U', 'Ú', 'Ù', 'Ủ', 'Ũ', 'Ụ']),
    ('u', VowelMark::Horn, ['Ư', 'Ứ', 'Ừ', 'Ử', 'Ữ', 'Ự']),
    ('y', VowelMark::None, ['Y', 'Ý', 'Ỳ', 'Ỷ', 'Ỹ', 'Ỵ']),
];

pub fn is_vowel_base(ch: char) -> bool {
    matches!(ch.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
}

/// Compose a Vietnamese vowel into its precomposed NFC character.
pub fn compose_vowel(base: char, mark: VowelMark, tone: Tone, upper: bool) -> char {
    let lower = base.to_ascii_lowercase();
    let table = if upper { &UPPER_VOWELS } else { &LOWER_VOWELS };
    if let Some((_, _, row)) = table.iter().find(|(b, m, _)| *b == lower && *m == mark) {
        return row[tone.idx()];
    }
    // Fallback if invalid mark for this base vowel
    if let Some((_, _, row)) = table
        .iter()
        .find(|(b, m, _)| *b == lower && *m == VowelMark::None)
    {
        return row[tone.idx()];
    }
    if upper {
        lower.to_ascii_uppercase()
    } else {
        lower
    }
}

pub fn compose_d(stroked: bool, upper: bool) -> char {
    match (stroked, upper) {
        (true, true) => 'Đ',
        (true, false) => 'đ',
        (false, true) => 'D',
        (false, false) => 'd',
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecomposedChar {
    pub base: char,
    pub upper: bool,
    pub mark: VowelMark,
    pub tone: Tone,
    pub stroked_d: bool,
}

/// Decompose any Vietnamese NFC character into its base ASCII letter, case, mark, and tone.
pub fn decompose(ch: char) -> Option<DecomposedChar> {
    // Nearly every character is ASCII, so it does not go through the tables.
    if ch.is_ascii() {
        return ch.is_ascii_alphabetic().then(|| DecomposedChar {
            base: ch.to_ascii_lowercase(),
            upper: ch.is_ascii_uppercase(),
            mark: VowelMark::None,
            tone: Tone::None,
            stroked_d: false,
        });
    }
    if ch == 'đ' {
        return Some(DecomposedChar {
            base: 'd',
            upper: false,
            mark: VowelMark::None,
            tone: Tone::None,
            stroked_d: true,
        });
    }
    if ch == 'Đ' {
        return Some(DecomposedChar {
            base: 'd',
            upper: true,
            mark: VowelMark::None,
            tone: Tone::None,
            stroked_d: true,
        });
    }

    const TONES: [Tone; 6] = [
        Tone::None,
        Tone::Acute,
        Tone::Grave,
        Tone::Hook,
        Tone::Tilde,
        Tone::Dot,
    ];

    for (base, mark, row) in &LOWER_VOWELS {
        for (i, &c) in row.iter().enumerate() {
            if c == ch {
                return Some(DecomposedChar {
                    base: *base,
                    upper: false,
                    mark: *mark,
                    tone: TONES[i],
                    stroked_d: false,
                });
            }
        }
    }

    for (base, mark, row) in &UPPER_VOWELS {
        for (i, &c) in row.iter().enumerate() {
            if c == ch {
                return Some(DecomposedChar {
                    base: *base,
                    upper: true,
                    mark: *mark,
                    tone: TONES[i],
                    stroked_d: false,
                });
            }
        }
    }

    None
}
