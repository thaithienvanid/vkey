//! Vietnamese syllable parser, phonotactic validator, and tone placer.

use crate::unicode::{Tone, VowelMark, is_vowel_base};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToneStyle {
    Modern,
    Old,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Letter {
    pub base: char, // lowercase ASCII 'a'..='z'
    pub upper: bool,
    pub mark: VowelMark,
    pub stroked_d: bool,
    pub from_standalone_w: bool,
}

impl Letter {
    pub fn is_vowel(&self) -> bool {
        is_vowel_base(self.base)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedSyllable {
    pub onset_end: usize,
    pub vowel_start: usize,
    pub vowel_end: usize,
    pub coda_start: usize,
}

impl ParsedSyllable {
    pub fn vowel_range(&self) -> core::ops::Range<usize> {
        self.vowel_start..self.vowel_end
    }

    pub fn has_coda(&self, len: usize) -> bool {
        self.coda_start < len
    }
}

/// Valid Vietnamese onsets (base ASCII lowercase; `đ` is represented as `d` with `stroked_d = true`).
const VALID_ONSETS: &[&str] = &[
    "", "b", "c", "ch", "d", "g", "gh", "gi", "h", "k", "kh", "l", "m", "n", "ng", "ngh", "nh",
    "p", "ph", "qu", "r", "s", "t", "th", "tr", "v", "x",
];

/// Valid Vietnamese codas (including single-letter prefixes of digraphs while typing).
const VALID_CODAS: &[&str] = &["", "c", "ch", "m", "n", "ng", "nh", "p", "t"];

/// Place names written with their original final `k`: `Đắk Lắk`, `Đăk Tô`. Only `ăk` occurs.
/// `is_final` also requires the breve, which may still be missing while typing (`Dak` + `w`).
fn is_ak_rime(vowels: &[Letter], coda: &[Letter], is_final: bool) -> bool {
    eq_letters(coda, "k")
        && eq_letters(vowels, "a")
        && (vowels[0].mark == VowelMark::Breve || !is_final)
}

fn is_stop_coda(coda: &[Letter]) -> bool {
    ["p", "t", "c", "ch", "k"]
        .iter()
        .any(|&c| eq_letters(coda, c))
}

fn eq_letters(letters: &[Letter], s: &str) -> bool {
    if letters.len() != s.len() {
        return false;
    }
    letters.iter().zip(s.chars()).all(|(l, c)| l.base == c)
}

/// Returns true if `letters` is *permanently* non-Vietnamese — i.e., no subsequent
/// vowel mark or tone key can ever turn it into a valid Vietnamese syllable.
/// Examples: non-Vietnamese letters (`w`, `f`, `j`, `z`), invalid onset (`pr`, `st`, `cr`),
/// multi-syllable vowel-after-coda (`vietna`, `datab`, `reme`), or invalid coda (`tn`, `tb`).
/// Note: temporarily incomplete prefixes like `q` (before `qu`) or `thuan` (before `thuân`)
/// return `false` so free-order Vietnamese typing still works.
pub fn is_permanently_non_vietnamese(letters: &[Letter]) -> bool {
    if letters.is_empty() {
        return false;
    }
    for l in letters {
        if matches!(l.base, 'f' | 'j' | 'w' | 'z') || !l.base.is_ascii_alphabetic() {
            return true;
        }
    }

    let Some(mut first_vowel) = letters.iter().position(|l| l.is_vowel()) else {
        // Consonants only so far: allow valid onsets plus `q` (prefix of `qu`).
        if letters.len() > 3 {
            return true;
        }
        return !(eq_letters(letters, "q") || VALID_ONSETS.iter().any(|&o| eq_letters(letters, o)));
    };

    if first_vowel == 1
        && letters[0].base == 'q'
        && letters[1].base == 'u'
        && letters[1].mark == VowelMark::None
        && letters.len() > 2
        && letters[2].is_vowel()
    {
        first_vowel = 2;
    }
    if first_vowel == 1
        && letters[0].base == 'g'
        && letters[1].base == 'i'
        && letters[1].mark == VowelMark::None
        && letters.len() > 2
        && letters[2].is_vowel()
    {
        first_vowel = 2;
    }

    let onset = &letters[..first_vowel];
    let is_qu_prefix = eq_letters(onset, "q") && letters.get(1).is_some_and(|l| l.base == 'u');
    if onset.len() > 3 || (!is_qu_prefix && !VALID_ONSETS.iter().any(|&o| eq_letters(onset, o))) {
        return true;
    }

    let first_v = letters[first_vowel].base;
    // Not for `k`: names keep it before other vowels too (`Bắc Kạn`, `Hồng Kông`).
    if (eq_letters(onset, "gh") || eq_letters(onset, "ngh")) && !matches!(first_v, 'e' | 'i' | 'y')
    {
        return true;
    }
    if (eq_letters(onset, "c") || eq_letters(onset, "ng")) && matches!(first_v, 'e' | 'i' | 'y') {
        return true;
    }
    if eq_letters(onset, "g") && !letters[0].stroked_d && matches!(first_v, 'e' | 'y') {
        return true;
    }

    let mut vowel_end = first_vowel;
    while vowel_end < letters.len() && letters[vowel_end].is_vowel() {
        vowel_end += 1;
    }
    if vowel_end - first_vowel > 3 {
        return true;
    }

    let coda = &letters[vowel_end..];
    if coda.len() > 2 || coda.iter().any(|l| l.is_vowel()) {
        return true;
    }
    !VALID_CODAS.iter().any(|&c| eq_letters(coda, c))
        && !is_ak_rime(&letters[first_vowel..vowel_end], coda, false)
}

/// Parse a slice of letters into `(onset, vowels, coda)` and validate Vietnamese phonotactics.
/// Returns `None` if the letter sequence cannot be a valid Vietnamese syllable (or prefix).
pub fn parse_and_validate(letters: &[Letter], tone: Tone) -> Option<ParsedSyllable> {
    if letters.is_empty() {
        return None;
    }

    // Reject non-Vietnamese letters anywhere in the syllable
    for l in letters {
        if matches!(l.base, 'f' | 'j' | 'w' | 'z') || !l.base.is_ascii_alphabetic() {
            return None;
        }
    }

    // Find first vowel
    let mut first_vowel = letters.iter().position(|l| l.is_vowel())?;

    // Special onset handling for `qu` and `gi`:
    // - `qu` + vowel: `u` is part of the `qu` onset (unless `u` is marked like `ư`, which is invalid anyway).
    if first_vowel == 1
        && letters[0].base == 'q'
        && letters[1].base == 'u'
        && letters[1].mark == VowelMark::None
        && letters.len() > 2
        && letters[2].is_vowel()
    {
        first_vowel = 2;
    }
    // - `gi` + vowel: `i` is part of the `gi` onset (e.g. `già`, `giường`, `giết`).
    //   When `i` is the ONLY vowel (e.g. `gì`, `gìn`, `gỉ`), `i` stays in the vowel nucleus!
    if first_vowel == 1
        && letters[0].base == 'g'
        && letters[1].base == 'i'
        && letters[1].mark == VowelMark::None
        && letters.len() > 2
        && letters[2].is_vowel()
    {
        first_vowel = 2;
    }

    let onset = &letters[..first_vowel];
    if onset.len() > 3 {
        return None;
    }

    // Validate onset
    if !VALID_ONSETS.iter().any(|&o| eq_letters(onset, o)) {
        return None;
    }

    // `đ` can only appear as a single-letter onset
    for (idx, l) in letters.iter().enumerate() {
        if l.stroked_d && (idx != 0 || onset.len() != 1) {
            return None;
        }
    }

    // Find contiguous vowel nucleus
    let mut vowel_end = first_vowel;
    while vowel_end < letters.len() && letters[vowel_end].is_vowel() {
        vowel_end += 1;
    }
    let vowels = &letters[first_vowel..vowel_end];
    if vowels.is_empty() || vowels.len() > 3 {
        return None;
    }

    // Validate coda
    let coda = &letters[vowel_end..];
    if coda.len() > 2 {
        return None;
    }
    if !VALID_CODAS.iter().any(|&c| eq_letters(coda, c)) && !is_ak_rime(vowels, coda, true) {
        return None;
    }

    // Orthography rules for onset + first vowel:
    let first_v = vowels[0].base;
    // Not for `k`: names keep it before other vowels too (`Bắc Kạn`, `Hồng Kông`).
    if (eq_letters(onset, "gh") || eq_letters(onset, "ngh")) && !matches!(first_v, 'e' | 'i' | 'y')
    {
        return None;
    }
    if (eq_letters(onset, "c") || eq_letters(onset, "ng")) && matches!(first_v, 'e' | 'i' | 'y') {
        return None;
    }
    if eq_letters(onset, "g") && matches!(first_v, 'e' | 'y') {
        return None;
    }
    if eq_letters(onset, "q") {
        // `q` must be followed by `u`
        if first_v != 'u' {
            return None;
        }
    }

    // Labialized `oe` / `oeo` only occurs after valid Vietnamese onsets
    // ("", ch, h, kh, l, ng, nh, t, th, tr, x — never b, c, d, đ, g, k, m, n, p, ph, r, s, v).
    if vowels.len() >= 2
        && vowels[0].base == 'o'
        && vowels[0].mark == VowelMark::None
        && vowels[1].base == 'e'
        && vowels[1].mark == VowelMark::None
    {
        let valid_oe_onset = !letters[0].stroked_d
            && ["", "ch", "h", "kh", "l", "ng", "nh", "t", "th", "tr", "x"]
                .iter()
                .any(|&o| eq_letters(onset, o));
        if !valid_oe_onset {
            return None;
        }
    }

    // After /k/ the glide is always spelled `qu` (`qua`, `quét`), so `coa` is not a syllable.
    if eq_letters(onset, "c") && vowels.len() >= 2 && vowels[0].base == 'o' && vowels[1].base == 'a'
    {
        return None;
    }

    // `gi` and `qu` already end in the sound that these vowels start with: `gì`, `quý`, `quốc`.
    if eq_letters(onset, "gi") && matches!(first_v, 'i' | 'y') {
        return None;
    }
    if eq_letters(onset, "qu") && (first_v == 'u' || (first_v == 'o' && vowels.len() > 1)) {
        return None;
    }

    // Validate vowel cluster
    if !is_valid_vowel_cluster(vowels) {
        return None;
    }

    // Off-glide diphthongs/triphthongs (ai, ay, ao, au, âu, ây, eo, êu, iu, oi, ôi, ơi,
    // ui, ưi, ưu, ia, ua, ưa, and all 3-vowel clusters except uyê/uye) cannot take a coda.
    // This single Vietnamese phonotactic rule automatically restores English words like
    // `main`, `coin`, `suit`, `about`, `point`, `cloud`, `train` without a wordlist.
    if !coda.is_empty() && !vowel_cluster_allows_coda(vowels) {
        return None;
    }

    if !coda_fits_vowel(onset, vowels, coda) {
        return None;
    }

    // Stop-coda tone restriction: -p, -t, -c, -ch, -k only allow None, Acute, or Dot.
    if is_stop_coda(coda) && !matches!(tone, Tone::None | Tone::Acute | Tone::Dot) {
        return None;
    }

    Some(ParsedSyllable {
        onset_end: first_vowel,
        vowel_start: first_vowel,
        vowel_end,
        coda_start: vowel_end,
    })
}

/// Finds English endings that look possible: `kings`, `borsch`, `lynx`.
fn coda_fits_vowel(onset: &[Letter], vowels: &[Letter], coda: &[Letter]) -> bool {
    let last = vowels[vowels.len() - 1];
    // `ich`, `inh`, `uynh`, `ach`, `ênh`, but no `och`, `ăch` or `iêch`. `e` may still become `ê`.
    if eq_letters(coda, "ch") || eq_letters(coda, "nh") {
        let after_glide = matches!(vowels, [.., glide, _] if matches!(glide.base, 'i' | 'y'));
        return match last.base {
            'a' => last.mark == VowelMark::None,
            'e' => !after_glide,
            'i' | 'y' => true,
            _ => false,
        };
    }
    // Vietnamese spells it `inh`.
    if eq_letters(coda, "ng") && matches!(last.base, 'i' | 'y') {
        return false;
    }
    // `quynh` and `huynh`, but no `lyn`.
    !(eq_letters(vowels, "y") && !coda.is_empty() && !eq_letters(onset, "qu"))
}

fn is_valid_vowel_cluster(vowels: &[Letter]) -> bool {
    match vowels.len() {
        1 => true,
        2 => {
            let a = (vowels[0].base, vowels[0].mark);
            let b = (vowels[1].base, vowels[1].mark);
            matches!(
                (a, b),
                // a- clusters
                (('a', VowelMark::None), ('i' | 'o' | 'u' | 'y', VowelMark::None))
                    | (('a', VowelMark::Circumflex), ('u' | 'y', VowelMark::None))
                    // e- clusters
                    | (('e', VowelMark::None), ('o', VowelMark::None))
                    | (('e', VowelMark::Circumflex), ('u', VowelMark::None))
                    // i- clusters
                    | (('i', VowelMark::None), ('a' | 'e' | 'u', VowelMark::None))
                    | (('i', VowelMark::None), ('e', VowelMark::Circumflex))
                    // o- clusters
                    | (('o', VowelMark::None), ('a' | 'e' | 'i' | 'o', VowelMark::None))
                    | (('o', VowelMark::None), ('a', VowelMark::Breve))
                    | (('o', VowelMark::Circumflex), ('i', VowelMark::None))
                    | (('o', VowelMark::Horn), ('i', VowelMark::None))
                    // u- clusters (note: unmarked `ue` only exists after `q` onset as `que`,
                    // where `u` is already part of `qu`; otherwise Vietnamese always uses `uê`)
                    | (('u', VowelMark::None), ('a' | 'i' | 'o' | 'y', VowelMark::None))
                    | (('u', VowelMark::None), ('a', VowelMark::Circumflex | VowelMark::Breve))
                    | (('u', VowelMark::None), ('e', VowelMark::Circumflex))
                    | (('u', VowelMark::None), ('o', VowelMark::Circumflex | VowelMark::Horn))
                    | (('u', VowelMark::Horn), ('a' | 'i' | 'u', VowelMark::None))
                    | (('u', VowelMark::Horn), ('o', VowelMark::Horn | VowelMark::None))
                    // y- clusters
                    | (('y', VowelMark::None), ('e', VowelMark::None | VowelMark::Circumflex))
            )
        }
        3 => {
            let a = (vowels[0].base, vowels[0].mark);
            let b = (vowels[1].base, vowels[1].mark);
            let c = (vowels[2].base, vowels[2].mark);
            matches!(
                (a, b, c),
                // iêu, yêu
                (('i' | 'y', VowelMark::None), ('e', VowelMark::Circumflex | VowelMark::None), ('u', VowelMark::None))
                    // oai, oao, oay, oeo
                    | (('o', VowelMark::None), ('a', VowelMark::None), ('i' | 'o' | 'y', VowelMark::None))
                    | (('o', VowelMark::None), ('e', VowelMark::None), ('o', VowelMark::None))
                    // uai, uay, uây
                    | (('u', VowelMark::None), ('a', VowelMark::None), ('i' | 'y', VowelMark::None))
                    | (('u', VowelMark::None), ('a', VowelMark::Circumflex), ('y', VowelMark::None))
                    // uôi
                    | (('u', VowelMark::None), ('o', VowelMark::Circumflex | VowelMark::None), ('i', VowelMark::None))
                    // uya, uyê, uyu
                    | (('u', VowelMark::None), ('y', VowelMark::None), ('a' | 'e' | 'u', VowelMark::None))
                    | (('u', VowelMark::None), ('y', VowelMark::None), ('e', VowelMark::Circumflex))
                    // ươi, ươu
                    | (('u', VowelMark::Horn), ('o', VowelMark::Horn), ('i' | 'u', VowelMark::None))
            )
        }
        _ => false,
    }
}

/// Returns true if a validated Vietnamese vowel nucleus can be followed by a consonant coda.
fn vowel_cluster_allows_coda(vowels: &[Letter]) -> bool {
    match vowels.len() {
        1 => true,
        2 => {
            let a = (vowels[0].base, vowels[0].mark);
            let b = (vowels[1].base, vowels[1].mark);
            matches!(
                (a, b),
                // iê / ie (tiếng, việt, biển)
                (('i', VowelMark::None), ('e', VowelMark::Circumflex | VowelMark::None))
                    // yê / ye (yến, yết)
                    | (('y', VowelMark::None), ('e', VowelMark::Circumflex | VowelMark::None))
                    // oa / oă (toán, hoàn, hoặc, xoắn)
                    | (('o', VowelMark::None), ('a', VowelMark::None | VowelMark::Breve))
                    // oe (khoen, loét)
                    | (('o', VowelMark::None), ('e', VowelMark::None))
                    // oo (boong, xoong)
                    | (('o', VowelMark::None), ('o', VowelMark::None))
                    // uâ / uă (xuân, tuần, quất)
                    | (('u', VowelMark::None), ('a', VowelMark::Circumflex | VowelMark::Breve))
                    // uê / ue (khuếch, tuếch)
                    | (('u', VowelMark::None), ('e', VowelMark::Circumflex | VowelMark::None))
                    // uô / uo (cuốn, uống, muốn)
                    | (('u', VowelMark::None), ('o', VowelMark::Circumflex | VowelMark::None))
                    // uy (huỳnh, tuýt, suýt)
                    | (('u', VowelMark::None), ('y', VowelMark::None))
                    // ươ (nước, thương, đường)
                    | (('u', VowelMark::Horn), ('o', VowelMark::Horn))
            )
        }
        3 => {
            // Only `uyê` / `uye` (chuyện, nguyễn, tuyến, quyết) takes a coda.
            vowels[0].base == 'u'
                && vowels[0].mark == VowelMark::None
                && vowels[1].base == 'y'
                && vowels[1].mark == VowelMark::None
                && vowels[2].base == 'e'
                && matches!(vowels[2].mark, VowelMark::Circumflex | VowelMark::None)
        }
        _ => false,
    }
}

/// Returns true if `letters` + `tone` forms a *complete* Vietnamese word (or standalone
/// alphabet vowel/consonant like `ă`, `â`, `đ`) suitable for committing at a word boundary.
/// Prefixes that are valid mid-typing but impossible as a finished Vietnamese word
/// (e.g. untoned stop codas `kêp`/`rôt`/`lôp`, open `ră`/`să`/`lă` with an onset, or open `ươ`/`iê`/`uô`)
/// return `false` so English words like `keep`, `root`, `loop`, `raw`, `saw`, `wow` restore cleanly on Space.
pub fn is_complete_syllable(letters: &[Letter], tone: Tone) -> bool {
    if letters.is_empty() || !letters.iter().any(|l| l.is_vowel()) {
        return true;
    }
    let Some(parsed) = parse_and_validate(letters, tone) else {
        return false;
    };
    let vowels = &letters[parsed.vowel_start..parsed.vowel_end];
    let coda = &letters[parsed.coda_start..];

    // 1. Stop codas must carry Acute (sắc) or Dot (nặng) in a finished word. The place name
    //    `Đăk` has no tone; typing `đ` already shows that the word is not English (`hawk`).
    let is_place_name = letters[0].stroked_d && eq_letters(coda, "k");
    if is_stop_coda(coda) && !is_place_name && !matches!(tone, Tone::Acute | Tone::Dot) {
        return false;
    }

    // 2. These are allowed while typing, because the mark may follow later (`dietj` + `e`), but no
    //    finished word is spelled `ie`, `ye`, `uo` or `uye` (`diets`, `liens`, `lieus`).
    let is_plain = |at: usize, base| vowels[at].base == base && vowels[at].mark == VowelMark::None;
    let lacks_circumflex = vowels.windows(2).enumerate().any(|(at, pair)| {
        matches!((pair[0].base, pair[1].base), ('i' | 'y', 'e') | ('u', 'o'))
            && is_plain(at, pair[0].base)
            && is_plain(at + 1, pair[1].base)
    });
    if lacks_circumflex {
        return false;
    }

    // 3. The same goes for some endings: `ic` becomes `ich`, `ech` becomes `êch`, `uên` `uênh`.
    let is_palatal = eq_letters(coda, "ch") || eq_letters(coda, "nh");
    let is_unfinished = match vowels[vowels.len() - 1] {
        last if last.base == 'e' && last.mark == VowelMark::None => is_palatal,
        last if last.base == 'e' && last.mark == VowelMark::Circumflex => {
            eq_letters(coda, "c") && vowels.len() == 1
                || eq_letters(vowels, "ue") && !coda.is_empty() && !is_palatal
        }
        last => matches!(last.base, 'i' | 'y') && eq_letters(coda, "c"),
    };
    if is_unfinished {
        return false;
    }

    // 4. Open syllables (no coda) cannot end in an incomplete short/compound vowel nucleus.
    if coda.is_empty() {
        let incomplete_open = match vowels.len() {
            // Short vowels `ă` and `â` always need a coda (`ră`, `ắ` are not words). On their own
            // and without a tone they are letters of the alphabet (`aw`, `aa`).
            1 => {
                (parsed.onset_end > 0 || tone != Tone::None)
                    && vowels[0].base == 'a'
                    && matches!(vowels[0].mark, VowelMark::Breve | VowelMark::Circumflex)
            }
            // `iê`, `yê`, `uô`, `ưo`, `ươ`, `oă`, `uă`, `uâ` and `oo` require a coda or off-glide in
            // a finished word (note: open `huơ`/`thuơ` has `u` and `ơ` and remains valid).
            2 => matches!(
                (
                    (vowels[0].base, vowels[0].mark),
                    (vowels[1].base, vowels[1].mark)
                ),
                (('i' | 'y', VowelMark::None), ('e', VowelMark::Circumflex))
                    | (('u', VowelMark::None), ('o', VowelMark::Circumflex))
                    | (
                        ('u', VowelMark::Horn),
                        ('o', VowelMark::Horn | VowelMark::None)
                    )
                    | (
                        ('o' | 'u', VowelMark::None),
                        ('a', VowelMark::Breve | VowelMark::Circumflex)
                    )
                    | (('o', VowelMark::None), ('o', VowelMark::None))
            ),
            // `uyê` always requires a coda (-n / -t).
            3 => vowels[0].base == 'u' && vowels[1].base == 'y' && vowels[2].base == 'e',
            _ => false,
        };
        if incomplete_open {
            return false;
        }
    }

    true
}

/// Choose the index within `letters` that should carry the tone mark.
pub fn choose_tone_index(letters: &[Letter], parsed: ParsedSyllable, style: ToneStyle) -> usize {
    let vowels = &letters[parsed.vowel_start..parsed.vowel_end];
    let has_coda = parsed.has_coda(letters.len());

    let rel = match vowels.len() {
        0 => 0,
        1 => 0,
        2 => {
            // If `ươ`, tone always goes on `ơ` (index 1)
            if vowels[0].base == 'u'
                && vowels[0].mark == VowelMark::Horn
                && vowels[1].base == 'o'
                && vowels[1].mark == VowelMark::Horn
            {
                1
            } else if let Some(pos) = vowels.iter().rposition(|v| v.mark != VowelMark::None) {
                // Any marked vowel (â, ă, ê, ô, ơ, ư) takes the tone
                pos
            } else if has_coda {
                // Closed syllable with 2 unmarked vowels: tone on 2nd vowel (toán, hoàn, quản)
                1
            } else {
                // Open syllable with 2 unmarked vowels:
                // oa, oe, uy depend on Modern vs Old style
                let pair = (vowels[0].base, vowels[1].base);
                if matches!(pair, ('o', 'a') | ('o', 'e') | ('u', 'y')) {
                    match style {
                        ToneStyle::Modern => 1, // hoà, khoẻ, thuý
                        ToneStyle::Old => 0,    // hòa, khỏe, thúy
                    }
                } else {
                    0 // hái, báo, màu, mèo, mía, nói, mùa, túi
                }
            }
        }
        _ => {
            // 3 vowels: marked vowel if any (e.g. uyê -> ê, iêu -> ê, ươi -> ơ), else middle vowel (oái, khuỷa)
            if vowels[0].base == 'u'
                && vowels[0].mark == VowelMark::Horn
                && vowels[1].base == 'o'
                && vowels[1].mark == VowelMark::Horn
            {
                1
            } else {
                vowels
                    .iter()
                    .rposition(|v| v.mark != VowelMark::None)
                    .unwrap_or(1)
            }
        }
    };

    parsed.vowel_start + rel
}
