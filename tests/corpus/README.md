# Typing corpus

Written for this project, except the dictionary. `crates/engine/tests/corpus.rs` uses:

| File | Content | Requirement |
| --- | --- | --- |
| `vietnamese_words.txt` | Words chosen to cover every onset, nucleus, coda and tone | Every method, tone style and key order gives the word back, also after correcting its last letter |
| `vietnamese_sentences.txt` | Everyday sentences: chat, work, news, school, addresses, tech | The same, typed as running text with punctuation and numbers |
| `english_words.txt` | Common English and programming words | In Telex each word stays as typed, unless it is in the next file |
| `dictionary.txt` | 63,875 English words: all lower-case words without an apostrophe from the Debian package `wamerican` 2020.12.07, which is part of [SCOWL](http://wordlist.aspell.net/) ([licence](dictionary-LICENCE.txt)) | Each word comes out right, typed straight through or by repeating a key whenever a mark appears, unless the same keys spell another word |
| `telex_conflicts.txt` | English words that are also Telex for a Vietnamese syllable, with today's result | Exactly this result, so every change in accuracy shows up in review |

Vietnamese text uses the old tone style (`hòa`); the test converts it for the modern style. To add a word, such as a name that the dictionary lacks, add it to `english_words.txt` and not to the dictionary. If it has a double letter, run `cargo xtask doubles`. Then run `cargo test -p vkey-engine --test corpus`. A failure prints the row to add to `telex_conflicts.txt`; add it only if the word really is Telex for a valid Vietnamese syllable.
