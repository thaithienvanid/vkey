//! Pure decision logic for `DirectReplace`: given what the client reports about its caret, decide
//! which document range to overwrite, or that it is not safe to overwrite anything.

use vkey_engine::unicode::{Tone, VowelMark, decompose};

/// What the client reported about the text around its caret. Offsets are UTF-16 code units.
#[derive(Debug, Clone, Copy)]
pub struct ClientCaret<'a> {
    /// `selectedRange().location`, or `None` when the client answered `NSNotFound`.
    pub location: Option<usize>,
    /// `selectedRange().length`. Non-zero when the app highlights an inline completion after the
    /// caret (address bars, spreadsheet cells).
    pub selection_len: usize,
    /// Text immediately before the caret, which may start before the word. `None` or empty when
    /// the client does not expose it.
    pub text_before: Option<&'a str>,
}

impl<'a> ClientCaret<'a> {
    fn text(&self) -> Option<&'a str> {
        self.text_before.filter(|text| !text.is_empty())
    }

    /// The client has shown that it tracks its caret and the text there. A position alone does
    /// not: terminals can report one, for example of a mouse selection, but ignore the range to
    /// replace and append the new text.
    pub fn is_proved(&self) -> bool {
        self.selection_len == 0 && self.location.is_some_and(|at| at > 0) && self.text().is_some()
    }
}

/// Whether the client shows `word` directly before its caret, with nothing selected.
pub fn shows_word(caret: ClientCaret, word: &str) -> bool {
    caret.selection_len == 0
        && !word.is_empty()
        && matches!(plan_replace(caret, word, true), ReplacePlan::Replace { .. })
}

/// `text` with every Vietnamese letter split into its base letter and combining marks, which are
/// sorted, so that all spellings of the same text compare equal.
fn split_marks(text: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        match decompose(ch).filter(|d| !d.stroked_d) {
            Some(letter) => {
                out.push(if letter.upper {
                    letter.base.to_ascii_uppercase()
                } else {
                    letter.base
                });
                out.extend(match letter.mark {
                    VowelMark::None => None,
                    VowelMark::Circumflex => Some('\u{302}'),
                    VowelMark::Breve => Some('\u{306}'),
                    VowelMark::Horn => Some('\u{31b}'),
                });
                out.extend(match letter.tone {
                    Tone::None => None,
                    Tone::Acute => Some('\u{301}'),
                    Tone::Grave => Some('\u{300}'),
                    Tone::Hook => Some('\u{309}'),
                    Tone::Tilde => Some('\u{303}'),
                    Tone::Dot => Some('\u{323}'),
                });
            }
            None => out.push(ch),
        }
    }
    for marks in out.chunk_by_mut(|a, b| is_combining(*a) && is_combining(*b)) {
        marks.sort_unstable();
    }
    out
}

fn is_combining(ch: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&ch)
}

/// The length of `old` at the end of `text`, in UTF-16 code units, or `None` if it is not there.
/// A client may store `ư` as `u` and a combining horn, which is longer.
fn len_at_end(text: &str, old: &str) -> Option<usize> {
    let wanted = split_marks(old);
    text.char_indices()
        .rev()
        // A mark belongs to the letter before it, so no word starts there.
        .filter(|(_, ch)| !is_combining(*ch))
        .map(|(start, _)| &text[start..])
        .take(old.chars().count())
        .find(|tail| split_marks(tail) == wanted)
        .map(|tail| tail.encode_utf16().count())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplacePlan {
    /// Overwrite this document range.
    Replace { location: usize, length: usize },
    /// The caret is not (or not provably) after the word. Leave the text alone.
    GiveUp,
    /// The client does not report its caret and the text before it, so nothing can be edited in
    /// place.
    Unsupported,
}

/// Decide how to overwrite `old`, the tail of the current word, which should be on screen just
/// before the caret. Nothing is replaced unless the client's text confirms that. With `strict`, set
/// while focus is moving away and the caret may already belong to another field, a missing answer
/// says nothing about the client.
pub fn plan_replace(caret: ClientCaret, old: &str, strict: bool) -> ReplacePlan {
    match (caret.location, caret.text()) {
        (Some(location), Some(text)) => match len_at_end(text, old) {
            Some(old_len) if location >= old_len => ReplacePlan::Replace {
                location: location - old_len,
                length: old_len + caret.selection_len,
            },
            _ => ReplacePlan::GiveUp,
        },
        _ if strict => ReplacePlan::GiveUp,
        // A word was typed, yet the client shows no text before a caret: it does not track them,
        // or it does not let anyone replace them.
        _ => ReplacePlan::Unsupported,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caret(location: usize, text: &str) -> ClientCaret<'_> {
        ClientCaret {
            location: Some(location),
            selection_len: 0,
            text_before: (!text.is_empty()).then_some(text),
        }
    }

    #[test]
    fn replaces_confirmed_text() {
        assert_eq!(
            plan_replace(caret(7, "xin tie"), "e", false),
            ReplacePlan::Replace {
                location: 6,
                length: 1
            }
        );
    }

    #[test]
    fn inline_completion_after_the_caret_is_replaced_too() {
        let mut c = caret(3, "tie");
        c.selection_len = 9;
        assert_eq!(
            plan_replace(c, "e", false),
            ReplacePlan::Replace {
                location: 2,
                length: 10
            }
        );
    }

    #[test]
    fn a_moved_caret_is_left_alone() {
        assert_eq!(
            plan_replace(caret(4, "abcd"), "e", false),
            ReplacePlan::GiveUp
        );
        assert_eq!(
            plan_replace(caret(1, "e"), "êp", false),
            ReplacePlan::GiveUp
        );
    }

    #[test]
    fn clients_without_a_caret_are_unsupported() {
        let none = ClientCaret {
            location: None,
            selection_len: 0,
            text_before: None,
        };
        assert_eq!(plan_replace(none, "a", false), ReplacePlan::Unsupported);
        assert_eq!(
            plan_replace(caret(0, ""), "a", false),
            ReplacePlan::Unsupported
        );
    }

    #[test]
    fn text_that_the_client_stores_decomposed_is_still_the_word() {
        for (before, old, length) in [
            ("u\u{31b}", "ư", 2),
            ("vie\u{302}\u{323}t", "ệt", 4),
            ("vie\u{323}\u{302}t", "ệt", 4),
            ("viê\u{323}t", "ệt", 3),
            ("A\u{306}\u{301}", "Ắ", 3),
        ] {
            let end = before.encode_utf16().count();
            assert_eq!(
                plan_replace(caret(end, before), old, true),
                ReplacePlan::Replace {
                    location: end - length,
                    length
                },
                "{before:?}"
            );
        }
        // A different accent is a different word, also when the letter itself matches.
        for (before, old) in [("e\u{301}", "e"), ("e", "é"), ("e\u{301}", "è")] {
            let end = before.encode_utf16().count();
            assert_eq!(
                plan_replace(caret(end, before), old, false),
                ReplacePlan::GiveUp,
                "{before:?}"
            );
        }
    }

    #[test]
    fn a_position_without_text_is_not_enough_to_replace() {
        // A terminal: it would append the new text and leave the old.
        assert_eq!(
            plan_replace(caret(10, ""), "ư", false),
            ReplacePlan::Unsupported
        );
    }

    #[test]
    fn a_word_is_shown_only_directly_before_a_caret_without_selection() {
        assert!(shows_word(caret(3, "tiê"), "tiê"));
        assert!(shows_word(caret(7, "xin tiê"), "tiê"));
        assert!(!shows_word(caret(0, ""), "tiê"));
        assert!(!shows_word(caret(9, ""), "tiê"));
        assert!(!shows_word(caret(3, "tie"), "tiê"));
        let mut selected = caret(3, "tiê");
        selected.selection_len = 1;
        assert!(!shows_word(selected, "tiê"));
    }

    #[test]
    fn strict_mode_never_touches_unconfirmed_text() {
        assert_eq!(plan_replace(caret(10, ""), "êp", true), ReplacePlan::GiveUp);
        assert!(matches!(
            plan_replace(caret(10, "kêp"), "êp", true),
            ReplacePlan::Replace { .. }
        ));
    }
}
