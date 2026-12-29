//! Writes `crates/engine/data/doubled.txt`: how English words with a double letter begin, for the
//! words where Telex would otherwise take the second letter as an undo
//! ([why](../../../docs/decisions.md#a-repeated-key-is-an-undo-list-only-the-english-doubles)).
//! Run it with `cargo xtask doubles`.

use std::{collections::BTreeSet, fs, ops::Bound, path::Path};
use vkey_engine::{Engine, EngineConfig, Key};

/// Both spellings are words, and the same keys type them. Normally the double letter wins, so that
/// no letter gets lost. These are much rarer than their partner (`of`, `bus`, `casino`).
const SINGLE_LETTER_WINS: &str = "
    ass basses biassed biassing buss busses carrousel carrousels cassino cassinos chaffed chaffing
    corral corrals gasses hiss mussed musses mussing off parrakeet parrakeets parred parring posse
    posses riffle riffled riffles riffling
";

fn main() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut words = BTreeSet::new();
    for list in ["dictionary.txt", "english_words.txt"] {
        let text = fs::read_to_string(root.join("tests/corpus").join(list))
            .map_err(|e| format!("{list}: {e}"))?;
        words.extend(
            text.lines()
                .filter(|line| !line.starts_with('#'))
                .flat_map(str::split_whitespace)
                .filter(|word| word.bytes().all(|b| b.is_ascii_lowercase()))
                .map(str::to_owned),
        );
    }
    let entries = entries(&words);
    let path = root.join("crates/engine/data/doubled.txt");
    let text: String = entries.iter().map(|entry| format!("{entry}\n")).collect();
    fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("{} entries in {}", entries.len(), path.display());
    Ok(())
}

fn entries(words: &BTreeSet<String>) -> BTreeSet<String> {
    let losers: BTreeSet<&str> = SINGLE_LETTER_WINS.split_whitespace().collect();
    let begins_a_word = |start: &str| {
        words
            .range::<str, _>((Bound::Included(start), Bound::Unbounded))
            .next()
            .is_some_and(|word| word.starts_with(start))
    };
    let mut endings = BTreeSet::new();
    let mut beginnings = BTreeSet::new();
    for word in words {
        for at in repeats(word) {
            let single = |end: usize| format!("{}{}", &word[..at], &word[at + 1..end]);
            let one = single(word.len());
            if losers.contains(word.as_str()) && words.contains(&one) {
                continue;
            }
            if at + 1 == word.len() {
                // `happiness` stays as it is, because a tone on `happines` never shows.
                if shows_marks(&one) {
                    endings.insert(word.clone());
                }
                continue;
            }
            // As short as possible, so that it also covers words that are not in the dictionary.
            let end = (at + 2..=word.len()).find(|end| !begins_a_word(&single(*end)));
            beginnings.insert(end.map_or_else(|| format!("{word}."), |end| word[..end].to_owned()));
        }
    }
    let is_covered = |entry: &str| (3..entry.len()).any(|end| beginnings.contains(&entry[..end]));
    let mut entries: BTreeSet<String> = beginnings
        .iter()
        .filter(|entry| !is_covered(entry))
        .cloned()
        .collect();
    entries.append(&mut endings);
    entries
}

/// Positions of letters that repeat the one before and may undo what it did.
fn repeats(word: &str) -> impl Iterator<Item = usize> {
    let letters = word.as_bytes();
    (1..letters.len()).filter(move |&at| {
        let (key, before) = (letters[at], &letters[..at - 1]);
        let has_vowel = || before.iter().any(|c| b"aeiouy".contains(c));
        letters[at - 1] == key
            && match key {
                b's' | b'f' | b'r' | b'x' | b'j' => has_vowel() || before.contains(&b'w'),
                b'w' => has_vowel(),
                // `exceed`, `daddy`: the first of the three got the mark.
                b'a' | b'e' | b'o' => before.contains(&key),
                b'd' => before.first() == Some(&key),
                _ => false,
            }
    })
}

fn shows_marks(word: &str) -> bool {
    let mut engine = Engine::new(EngineConfig::default());
    for ch in word.chars() {
        engine.process(Key::Char(ch));
    }
    !engine.preview().is_ascii()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_are_as_short_as_the_other_words_allow() {
        let words = [
            "barely",
            "barrel",
            "less",
            "mesa",
            "mess",
            "message",
            "of",
            "off",
            "offer",
            "offers",
            "happiness",
        ];
        let entries = entries(&words.map(str::to_owned).into());
        let want = ["barrel.", "less", "mess", "messag", "offe"];
        assert!(entries.iter().eq(want), "{entries:?}");
    }
}
