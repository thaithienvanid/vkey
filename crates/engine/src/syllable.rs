//! Vietnamese syllable structure: splitting, validation, tone placement and
//! precomposed character tables. All functions take lowercase letters.

use crate::Tone;

/// Where the tone mark goes in two-vowel open syllables such as `oa`, `oe`, `uy`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ToneStyle {
    /// hòa, khỏe, thúy
    #[default]
    Old,
    /// hoà, khoẻ, thuý
    Modern,
}

pub(crate) fn is_vowel(c: char) -> bool {
    matches!(
        c,
        'a' | 'ă' | 'â' | 'e' | 'ê' | 'i' | 'o' | 'ô' | 'ơ' | 'u' | 'ư' | 'y'
    )
}

fn is_consonant(c: char) -> bool {
    matches!(
        c,
        'b' | 'c'
            | 'd'
            | 'đ'
            | 'g'
            | 'h'
            | 'k'
            | 'l'
            | 'm'
            | 'n'
            | 'p'
            | 'q'
            | 'r'
            | 's'
            | 't'
            | 'v'
            | 'x'
    )
}

/// Drops diacritics that change the letter (not tone marks).
pub(crate) fn strip(c: char) -> char {
    match c {
        'ă' | 'â' => 'a',
        'ê' => 'e',
        'ô' | 'ơ' => 'o',
        'ư' => 'u',
        'đ' => 'd',
        c => c,
    }
}

pub(crate) fn has_mark(c: char) -> bool {
    matches!(c, 'ă' | 'â' | 'ê' | 'ô' | 'ơ' | 'ư')
}

const ONSETS: &[&str] = &[
    "b", "c", "ch", "d", "đ", "g", "gh", "gi", "h", "k", "kh", "l", "m", "n", "ng", "ngh", "nh",
    "p", "ph", "qu", "r", "s", "t", "th", "tr", "v", "x",
];

const CLUSTERS: &[&str] = &[
    "a", "ă", "â", "e", "ê", "i", "o", "ô", "ơ", "u", "ư", "y", //
    "ai", "ao", "au", "ay", "âu", "ây", "eo", "êu", "ia", "iê", "iu", "oa", "oă", "oe", "oi", "ôi",
    "ơi", "ua", "uâ", "uê", "ui", "uô", "uơ", "uy", "ưa", "ưi", "ươ", "ưu", "yê", //
    "iêu", "oai", "oao", "oay", "oeo", "uây", "uôi", "uya", "uyê", "uyu", "ươi", "ươu", "yêu",
];

/// Vowel clusters that only occur before a final consonant.
const NEED_CODA: &[&str] = &["ă", "â", "iê", "yê", "uô", "ươ", "uâ", "oă", "uyê"];

/// Vowel clusters that already end in a glide and take no final consonant.
const NO_CODA: &[&str] = &[
    "ai", "ao", "au", "ay", "âu", "ây", "eo", "êu", "ia", "iu", "oi", "ôi", "ơi", "ua", "ui", "ưa",
    "ưi", "ưu", "iêu", "oai", "oao", "oay", "oeo", "uây", "uôi", "uya", "uyu", "ươi", "ươu", "yêu",
];

const CODAS: &[&str] = &["c", "ch", "m", "n", "ng", "nh", "p", "t"];

/// Onset, nucleus and coda as index ranges into the letters.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Parts {
    pub onset_end: usize,
    pub nucleus_end: usize,
}

/// Splits letters leniently: onset consonants (with `qu` and `gi`), the vowel
/// run after them, and everything else as coda.
pub(crate) fn split(l: &[char]) -> Parts {
    let mut i = 0;
    while i < l.len() && !is_vowel(l[i]) {
        i += 1;
    }
    let mut onset_end = i;
    if i == 1 {
        let qu = l[0] == 'q' && i < l.len() && strip(l[i]) == 'u';
        let gi = l[0] == 'g' && i + 1 < l.len() && l[i] == 'i' && is_vowel(l[i + 1]);
        if qu || gi {
            onset_end = i + 1;
        }
    }
    let mut j = onset_end;
    while j < l.len() && is_vowel(l[j]) {
        j += 1;
    }
    Parts {
        onset_end,
        nucleus_end: j,
    }
}

fn eq(slice: &[char], s: &str) -> bool {
    slice.iter().copied().eq(s.chars())
}

fn in_list(slice: &[char], list: &[&str]) -> bool {
    list.iter().any(|s| eq(slice, s))
}

/// `letter` could still become `target` once diacritics are typed.
fn compatible(letter: char, target: char) -> bool {
    letter == target || (!has_mark(letter) && strip(target) == letter)
}

/// `slice` is compatible with the start of `s` (or all of it when `whole`).
fn compatible_with(slice: &[char], s: &str, whole: bool) -> bool {
    let n = s.chars().count();
    if slice.len() > n || (whole && slice.len() != n) {
        return false;
    }
    slice.iter().zip(s.chars()).all(|(&a, b)| compatible(a, b))
}

fn is_stop(coda: &[char]) -> bool {
    matches!(coda, ['c'] | ['c', 'h'] | ['p'] | ['t'])
}

/// The word may still grow into a valid syllable.
pub(crate) fn prefix_valid(l: &[char], tone: Tone) -> bool {
    if l.is_empty() {
        return true;
    }
    if !l.iter().all(|&c| is_vowel(c) || is_consonant(c)) {
        return false;
    }
    let p = split(l);
    let onset = &l[..p.onset_end];
    let nucleus = &l[p.onset_end..p.nucleus_end];
    let coda = &l[p.nucleus_end..];

    if !coda.iter().all(|&c| is_consonant(c)) {
        return false;
    }
    if nucleus.is_empty() {
        // Only consonants so far: must be the start of an onset.
        return coda.is_empty() && ONSETS.iter().any(|o| eq_prefix(onset, o));
    }
    if !onset.is_empty() && !in_list(onset, ONSETS) {
        return false;
    }
    let whole = !coda.is_empty();
    if !CLUSTERS.iter().any(|c| compatible_with(nucleus, c, whole)) {
        return false;
    }
    if !CODAS.iter().any(|c| eq_prefix(coda, c)) {
        return false;
    }
    if is_stop(coda) && !matches!(tone, Tone::None | Tone::Acute | Tone::Dot) {
        return false;
    }
    spelling_ok(onset, nucleus)
}

fn eq_prefix(slice: &[char], s: &str) -> bool {
    slice.len() <= s.chars().count() && slice.iter().copied().eq(s.chars().take(slice.len()))
}

/// Onset spelling rules: k/gh/ngh before front vowels, c/g/ng elsewhere.
fn spelling_ok(onset: &[char], nucleus: &[char]) -> bool {
    let first = strip(nucleus[0]);
    let front = matches!(first, 'i' | 'e' | 'y');
    match onset {
        ['k'] | ['g', 'h'] | ['n', 'g', 'h'] => front,
        ['c'] => !front,
        ['n', 'g'] => !matches!(first, 'i' | 'e'),
        ['g'] => first != 'e',
        _ => true,
    }
}

/// The word is a complete, valid syllable.
pub(crate) fn complete_valid(l: &[char], tone: Tone) -> bool {
    if !prefix_valid(l, tone) {
        return false;
    }
    // A lone đ, as in "100đ" (đồng).
    if l == ['đ'] {
        return true;
    }
    let p = split(l);
    let nucleus = &l[p.onset_end..p.nucleus_end];
    let coda = &l[p.nucleus_end..];
    if nucleus.is_empty() || !in_list(nucleus, CLUSTERS) {
        return false;
    }
    if !coda.is_empty() && !in_list(coda, CODAS) {
        return false;
    }
    if coda.is_empty() && in_list(nucleus, NEED_CODA) {
        return false;
    }
    if !coda.is_empty() && in_list(nucleus, NO_CODA) {
        return false;
    }
    if matches!(coda, ['c', 'h'] | ['n', 'h'])
        && !matches!(nucleus.last(), Some('a' | 'ê' | 'i' | 'y'))
    {
        return false;
    }
    true
}

/// Index of the letter that carries the tone mark.
pub(crate) fn tone_position(l: &[char], style: ToneStyle) -> Option<usize> {
    let p = split(l);
    let (start, end) = (p.onset_end, p.nucleus_end);
    if start == end {
        // No nucleus after the onset (e.g. a lone `gi`): use the last vowel.
        return l.iter().rposition(|&c| is_vowel(c));
    }
    let nucleus = &l[start..end];
    if let Some(i) = nucleus.iter().rposition(|&c| has_mark(c)) {
        return Some(start + i);
    }
    let has_coda = end < l.len();
    let i = match nucleus.len() {
        1 => 0,
        _ if has_coda => nucleus.len() - 1,
        3 => 1,
        2 if style == ToneStyle::Modern
            && matches!(nucleus, ['o', 'a'] | ['o', 'e'] | ['u', 'y']) =>
        {
            1
        }
        _ => 0,
    };
    Some(start + i)
}

const BASES: [char; 12] = ['a', 'ă', 'â', 'e', 'ê', 'i', 'o', 'ô', 'ơ', 'u', 'ư', 'y'];

/// Rows follow `BASES`; columns are acute, grave, hook, tilde, dot.
const TONED: [[char; 5]; 12] = [
    ['á', 'à', 'ả', 'ã', 'ạ'],
    ['ắ', 'ằ', 'ẳ', 'ẵ', 'ặ'],
    ['ấ', 'ầ', 'ẩ', 'ẫ', 'ậ'],
    ['é', 'è', 'ẻ', 'ẽ', 'ẹ'],
    ['ế', 'ề', 'ể', 'ễ', 'ệ'],
    ['í', 'ì', 'ỉ', 'ĩ', 'ị'],
    ['ó', 'ò', 'ỏ', 'õ', 'ọ'],
    ['ố', 'ồ', 'ổ', 'ỗ', 'ộ'],
    ['ớ', 'ờ', 'ở', 'ỡ', 'ợ'],
    ['ú', 'ù', 'ủ', 'ũ', 'ụ'],
    ['ứ', 'ừ', 'ử', 'ữ', 'ự'],
    ['ý', 'ỳ', 'ỷ', 'ỹ', 'ỵ'],
];

fn tone_index(t: Tone) -> Option<usize> {
    match t {
        Tone::None => None,
        Tone::Acute => Some(0),
        Tone::Grave => Some(1),
        Tone::Hook => Some(2),
        Tone::Tilde => Some(3),
        Tone::Dot => Some(4),
    }
}

const TONES: [Tone; 5] = [Tone::Acute, Tone::Grave, Tone::Hook, Tone::Tilde, Tone::Dot];

/// Puts tone `t` on vowel `base` (lowercase).
pub(crate) fn compose(base: char, t: Tone) -> char {
    match (BASES.iter().position(|&b| b == base), tone_index(t)) {
        (Some(row), Some(col)) => TONED[row][col],
        _ => base,
    }
}

/// Splits a lowercase precomposed character into its base letter and tone.
pub(crate) fn decompose(c: char) -> (char, Tone) {
    for (row, cols) in TONED.iter().enumerate() {
        if let Some(col) = cols.iter().position(|&x| x == c) {
            return (BASES[row], TONES[col]);
        }
    }
    (c, Tone::None)
}
