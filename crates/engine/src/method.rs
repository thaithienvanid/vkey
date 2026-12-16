//! Input methods as data: each method is a table of key → operation rules.

use crate::Tone;

/// What a key does to the current word when it applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Set (or, when repeated, cancel) the word's tone. `Tone::None` removes it.
    Tone(Tone),
    /// Add a circumflex (â ê ô). `Some(x)` targets only vowel `x` (Telex `aa`);
    /// `None` targets any of a, e, o (VNI `6`).
    Circumflex(Option<char>),
    /// Add a horn (ơ ư) and/or a breve (ă). Telex `w` does both.
    Mark { horn: bool, breve: bool },
    /// Turn an initial `d` into `đ`.
    Stroke,
    /// Insert a letter directly (Telex `[` → ư).
    Insert { ch: char, upper: bool },
}

/// The built-in input methods.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MethodKind {
    #[default]
    Telex,
    SimpleTelex,
    Vni,
}

/// A data-driven input method.
#[derive(Clone, Copy, Debug)]
pub struct Method {
    pub kind: MethodKind,
    pub rules: &'static [(char, Op)],
    /// Telex: `w` with nothing to mark types `ư`.
    pub w_alone: bool,
}

const TELEX: &[(char, Op)] = &[
    ('s', Op::Tone(Tone::Acute)),
    ('f', Op::Tone(Tone::Grave)),
    ('r', Op::Tone(Tone::Hook)),
    ('x', Op::Tone(Tone::Tilde)),
    ('j', Op::Tone(Tone::Dot)),
    ('z', Op::Tone(Tone::None)),
    ('a', Op::Circumflex(Some('a'))),
    ('e', Op::Circumflex(Some('e'))),
    ('o', Op::Circumflex(Some('o'))),
    (
        'w',
        Op::Mark {
            horn: true,
            breve: true,
        },
    ),
    ('d', Op::Stroke),
    (
        '[',
        Op::Insert {
            ch: 'ư',
            upper: false,
        },
    ),
    (
        ']',
        Op::Insert {
            ch: 'ơ',
            upper: false,
        },
    ),
    (
        '{',
        Op::Insert {
            ch: 'ư',
            upper: true,
        },
    ),
    (
        '}',
        Op::Insert {
            ch: 'ơ',
            upper: true,
        },
    ),
];

const SIMPLE_TELEX: &[(char, Op)] = &[
    ('s', Op::Tone(Tone::Acute)),
    ('f', Op::Tone(Tone::Grave)),
    ('r', Op::Tone(Tone::Hook)),
    ('x', Op::Tone(Tone::Tilde)),
    ('j', Op::Tone(Tone::Dot)),
    ('z', Op::Tone(Tone::None)),
    ('a', Op::Circumflex(Some('a'))),
    ('e', Op::Circumflex(Some('e'))),
    ('o', Op::Circumflex(Some('o'))),
    (
        'w',
        Op::Mark {
            horn: true,
            breve: true,
        },
    ),
    ('d', Op::Stroke),
];

const VNI: &[(char, Op)] = &[
    ('1', Op::Tone(Tone::Acute)),
    ('2', Op::Tone(Tone::Grave)),
    ('3', Op::Tone(Tone::Hook)),
    ('4', Op::Tone(Tone::Tilde)),
    ('5', Op::Tone(Tone::Dot)),
    ('0', Op::Tone(Tone::None)),
    ('6', Op::Circumflex(None)),
    (
        '7',
        Op::Mark {
            horn: true,
            breve: false,
        },
    ),
    (
        '8',
        Op::Mark {
            horn: false,
            breve: true,
        },
    ),
    ('9', Op::Stroke),
];

impl Method {
    pub const fn builtin(kind: MethodKind) -> Method {
        match kind {
            MethodKind::Telex => Method {
                kind,
                rules: TELEX,
                w_alone: true,
            },
            MethodKind::SimpleTelex => Method {
                kind,
                rules: SIMPLE_TELEX,
                w_alone: false,
            },
            MethodKind::Vni => Method {
                kind,
                rules: VNI,
                w_alone: false,
            },
        }
    }

    /// The operation bound to `key` (already lowercased), if any.
    pub fn op(&self, key: char) -> Option<Op> {
        self.rules
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, op)| *op)
    }

    /// Whether `key` takes part in words for this method (letters and rule keys).
    pub fn is_word_key(&self, key: char) -> bool {
        key.is_alphabetic() || self.op(lower(key)).is_some()
    }
}

pub(crate) fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}
