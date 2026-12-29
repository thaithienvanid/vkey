//! Accuracy on running text: Vietnamese comes out exactly, English stays as typed.
//! The word lists are described in `tests/corpus/README.md`.

mod common;

use common::syllables::all_syllables;
use common::{Field, data_lines, report, split_row, type_text};
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::UnicodeNormalization;
use vkey_engine::{Engine, EngineConfig, Key, ToneStyle, inverse::inverse_encode};
use vkey_methods::MethodSpec;

const WORDS: &str = include_str!("../../../tests/corpus/vietnamese_words.txt");
const SENTENCES: &str = include_str!("../../../tests/corpus/vietnamese_sentences.txt");
const ENGLISH: &str = include_str!("../../../tests/corpus/english_words.txt");
const DICTIONARY: &str = include_str!("../../../tests/corpus/dictionary.txt");
const CONFLICTS: &str = include_str!("../../../tests/corpus/telex_conflicts.txt");

fn words(src: &str) -> impl Iterator<Item = &str> {
    data_lines(src).flat_map(|(_, line)| line.split_whitespace())
}

fn engine(method: &MethodSpec, tone_style: ToneStyle) -> Engine {
    Engine::new(EngineConfig {
        method: method.clone(),
        tone_style,
        ..EngineConfig::default()
    })
}

/// Rewrite old-style text (`hòa`) in the modern style (`hoà`): in an open syllable ending in
/// `oa`, `oe` or `uy`, the tone moves to the second vowel. After `qu` it is there already.
fn to_modern(text: &str) -> String {
    let is_tone = |c: char| matches!(c, '\u{301}' | '\u{300}' | '\u{309}' | '\u{303}' | '\u{323}');
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| !c.is_alphabetic())
            .unwrap_or(rest.len());
        let mut word: Vec<char> = rest[..end].nfd().collect();
        if let [.., first, tone, second] = word[..]
            && is_tone(tone)
            && matches!(
                (first.to_ascii_lowercase(), second.to_ascii_lowercase()),
                ('o', 'a') | ('o', 'e') | ('u', 'y')
            )
        {
            let n = word.len();
            word.swap(n - 2, n - 1);
        }
        out.extend(word.into_iter().nfc());
        let mut after = rest[end..].chars();
        out.extend(after.next());
        rest = after.as_str();
    }
    out
}

#[derive(Debug, Clone, Copy)]
enum Order {
    /// Mark after its vowel, tone at the end: `tieengs`.
    Canonical,
    /// Tone before the final consonant: `tieesng`.
    EarlyTone,
    /// Letters first, then marks, then the tone: `tienges`.
    LateMarks,
}

/// The keys for one word.
fn keys_for(word: &str, method: &MethodSpec, order: Order) -> Vec<char> {
    let mut keys = inverse_encode(word, method);
    let has_tone = keys
        .last()
        .is_some_and(|k| method.tone_for_key(*k).is_some())
        && word
            .nfd()
            .any(|c| "\u{301}\u{300}\u{309}\u{303}\u{323}".contains(c));
    match order {
        Order::Canonical => keys,
        Order::EarlyTone => {
            if has_tone {
                let coda = word
                    .chars()
                    .rev()
                    .take_while(|c| "cghmnptk".contains(c.to_ascii_lowercase()))
                    .count();
                let tone = keys.pop().unwrap();
                keys.insert(keys.len() - coda, tone);
            }
            keys
        }
        // `xoong` cannot be typed this way: its `oo` has no marks to type late.
        Order::LateMarks if word.contains("oo") => keys,
        Order::LateMarks => {
            let plain: Vec<char> = word
                .chars()
                .map(|c| match c.nfd().next().unwrap() {
                    'đ' => 'd',
                    'Đ' => 'D',
                    base => base,
                })
                .collect();
            // Every canonical key that is not one of the letters is a mark or the tone.
            let mut letters = plain.iter().peekable();
            let late: Vec<char> = keys
                .into_iter()
                .filter(|k| letters.next_if(|l| **l == *k).is_none())
                .collect();
            plain.into_iter().chain(late).collect()
        }
    }
}

/// The keys for a text, word by word. Punctuation and digits are typed as they are.
fn keys_for_text(text: &str, method: &MethodSpec, order: Order) -> String {
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| !c.is_alphabetic())
            .unwrap_or(rest.len());
        out.extend(keys_for(&rest[..end], method, order));
        let mut after = rest[end..].chars();
        out.extend(after.next());
        rest = after.as_str();
    }
    out
}

fn for_every_setup(mut run: impl FnMut(&MethodSpec, ToneStyle, &mut Engine)) {
    for method in MethodSpec::builtins() {
        for style in [ToneStyle::Old, ToneStyle::Modern] {
            run(&method, style, &mut engine(&method, style));
        }
    }
}

fn in_style(text: &str, style: ToneStyle) -> String {
    match style {
        ToneStyle::Old => text.to_string(),
        ToneStyle::Modern => to_modern(text),
    }
}

#[test]
fn vietnamese_text_comes_out_exactly() {
    let mut checked = 0;
    let mut failures = Vec::new();
    for_every_setup(|method, style, engine| {
        for text in words(WORDS).chain(data_lines(SENTENCES).map(|(_, line)| line)) {
            let want = in_style(text, style);
            for order in [Order::Canonical, Order::EarlyTone, Order::LateMarks] {
                let keys = keys_for_text(&want, method, order);
                let got = type_text(engine, &keys);
                checked += 1;
                if got != want {
                    failures.push(format!(
                        "{} {style:?} {order:?}: {keys} -> {got} (want {want})",
                        method.id
                    ));
                }
            }
        }
    });
    report("Vietnamese texts", checked, &failures);
}

/// Delete the last letter of a word with Backspace and type it again.
#[test]
fn correcting_the_last_letter_gives_the_word_back() {
    let mut checked = 0;
    let mut failures = Vec::new();
    for_every_setup(|method, style, engine| {
        for text in words(WORDS).chain(words(SENTENCES)) {
            let want = in_style(text.trim_matches(|c: char| !c.is_alphabetic()), style);
            let Some(last) = want.chars().last() else {
                continue;
            };
            if !want.chars().all(char::is_alphabetic) {
                continue;
            }
            engine.reset();
            let mut field = Field::default();
            field.press_all(engine, keys_for(&want, method, Order::Canonical));
            field.press(engine, Key::Backspace);
            field.press_all(engine, inverse_encode(&last.to_string(), method));
            field.finish(engine);
            checked += 1;
            if field.text != want {
                failures.push(format!(
                    "{} {style:?}: {want} became {}",
                    method.id, field.text
                ));
            }
        }
    });
    report("corrected words", checked, &failures);
}

#[test]
fn english_words_stay_as_typed_except_the_known_conflicts() {
    let conflicts: BTreeMap<&str, &str> = data_lines(CONFLICTS)
        .map(|(line_no, line)| {
            split_row(line).unwrap_or_else(|| panic!("telex_conflicts.txt:{line_no}: {line}"))
        })
        .collect();
    let list: BTreeSet<&str> = words(ENGLISH).collect();
    let mut failures = Vec::new();
    for style in [ToneStyle::Old, ToneStyle::Modern] {
        let mut engine = engine(&vkey_methods::telex(), style);
        for &word in &list {
            let want = in_style(conflicts.get(word).copied().unwrap_or(word), style);
            let got = type_text(&mut engine, word);
            if got != want {
                failures.push(format!("{word} -> {got} (want {want}, {style:?} style)"));
            }
        }
    }
    failures.extend(
        conflicts
            .iter()
            .filter(|(word, result)| word == result || !list.contains(*word))
            .map(|(word, _)| format!("telex_conflicts.txt: {word} is not a conflict on the list")),
    );
    let kept = list.len() - conflicts.len();
    println!(
        "Telex keeps {kept} of {} listed English words as typed ({:.1}%)",
        list.len(),
        100.0 * kept as f64 / list.len() as f64
    );
    report("English words", list.len(), &failures);
}

/// The keys somebody presses who watches the screen: whenever a key turns into a tone or mark, they
/// press it again to get the letter back.
fn keys_correcting_by_eye(engine: &mut Engine, word: &str) -> String {
    engine.reset();
    let mut field = Field::default();
    let mut keys = String::new();
    for (end, ch) in word.char_indices() {
        for _ in 0..2 {
            let shown = field.text.len();
            field.press(engine, Key::Char(ch));
            keys.push(ch);
            // The letter is there, and nothing carries a mark.
            if field.text.is_ascii() && (field.text.len() > end || field.text.len() > shown) {
                break;
            }
        }
    }
    keys
}

/// Halfway through, these read as a corrected `guest`, `mousing`, `rouse` or `trouser`, which hides
/// one of their letters for a moment. Somebody who types it again gets it twice. Typed straight
/// through they are right, and that is tested.
fn is_misleading(word: &str) -> bool {
    ["guerrilla", "guesstimat", "mouss", "rousseau", "trousseau"]
        .iter()
        .any(|start| word.starts_with(start))
}

/// Repeating a key keeps its promise to the end of the word: `res` stays `res` when `earch`
/// follows, and does not turn into `ressearch`.
#[test]
fn letters_brought_back_by_repeating_a_key_stay() {
    let mut engine = engine(&vkey_methods::telex(), ToneStyle::Old);
    let list: BTreeSet<&str> = words(ENGLISH).collect();
    let mut failures = Vec::new();
    for &word in &list {
        let keys = keys_correcting_by_eye(&mut engine, word);
        let got = type_text(&mut engine, &keys);
        // `dessert` is a word of its own.
        if got != word && word != "desert" && !is_misleading(word) {
            failures.push(format!("{keys} -> {got} (want {word})"));
        }
    }
    report("corrected English words", list.len(), &failures);
}

/// Letters of the alphabet and abbreviations with `đ` (`ĐS`) are fine without being a syllable.
fn is_abbreviation(text: &str) -> bool {
    text == "ă" || (text.contains('đ') && !text.nfd().any(|c| "aeiouy".contains(c)))
}

/// Every word of an English dictionary, typed both ways. `d e s s e r t` is `dessert` and also a
/// corrected `desert`, so one of the two has to lose, but the result must always be a word.
#[test]
fn a_whole_dictionary_only_fails_where_the_keys_spell_another_word() {
    let all: BTreeSet<&str> = words(DICTIONARY).chain(words(ENGLISH)).collect();
    let list: Vec<&str> = all.iter().copied().collect();
    let syllables = all_syllables();
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    let results: Vec<(usize, Vec<String>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = list
            .chunks(list.len().div_ceil(threads))
            .map(|chunk| {
                let (all, syllables) = (&all, &syllables);
                scope.spawn(move || {
                    let mut engine = engine(&vkey_methods::telex(), ToneStyle::Old);
                    let (mut pairs, mut failures) = (0, Vec::new());
                    for &word in chunk {
                        let by_eye = keys_correcting_by_eye(&mut engine, word);
                        for keys in [word, &by_eye] {
                            let got = type_text(&mut engine, keys);
                            // A word that is Telex for a Vietnamese syllable is no failure here.
                            if got == word
                                || keys == word
                                    && (syllables.contains(&got) || is_abbreviation(&got))
                            {
                                continue;
                            }
                            if all.contains(got.as_str()) {
                                pairs += 1;
                            } else if keys == word || !is_misleading(word) {
                                failures.push(format!("{keys} -> {got} (want {word})"));
                            }
                        }
                    }
                    (pairs, failures)
                })
            })
            .collect();
        workers.into_iter().map(|w| w.join().unwrap()).collect()
    });
    let pairs: usize = results.iter().map(|(pairs, _)| pairs).sum();
    let failures: Vec<String> = results.into_iter().flat_map(|(_, f)| f).collect();
    println!("{pairs} of {} words lose to another word", list.len());
    report("dictionary words", list.len(), &failures);
}

/// VNI marks with digits, so words without digits can never change.
#[test]
fn english_words_never_change_in_vni() {
    let mut engine = engine(&vkey_methods::vni(), ToneStyle::Old);
    for word in words(ENGLISH) {
        assert_eq!(type_text(&mut engine, word), word);
    }
}
