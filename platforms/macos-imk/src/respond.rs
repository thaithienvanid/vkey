//! What to tell the client app for each engine outcome. Pure logic, so it is
//! tested on any OS; the controller only carries the result out.

use vkey_config::Config;
use vkey_engine::{Key, Outcome};

/// How the word in progress reaches the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    /// Letters go straight into the document and are corrected in place.
    Direct,
    /// The word is marked text until it is finished.
    Marked,
    /// Classic mode: corrections are sent as keystrokes, Backspace then the
    /// new letters, so they work in any app (terminals included).
    Classic,
}

/// The app's configured strategy: direct unless the user asked for the
/// underline (globally or for this app). A field that cannot report its text
/// is underlined at run time, per word or until focus moves (see the
/// controller).
pub fn strategy_for(app: Option<&str>, config: &Config) -> Strategy {
    if config.classic_for(app) {
        Strategy::Classic
    } else if config.no_underline_for(app) {
        Strategy::Direct
    } else {
        Strategy::Marked
    }
}

/// One call on the client's text input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientOp {
    /// Show this as marked text (the word in progress).
    Mark(String),
    /// Insert this text in place of the marked text (or the selection).
    Insert(String),
    /// Remove the marked text without inserting anything.
    ClearMark,
    /// Direct mode: replace `old`, which is right before the caret, with `new`.
    Replace { old: String, new: String },
    /// Classic mode: send `delete` Backspaces, then type `text`, then (if
    /// `then_key`) the key that was pressed, all as one ordered sequence.
    Keys {
        delete: usize,
        text: String,
        then_key: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub op: Option<ClientOp>,
    /// True if vkey consumed the key; false lets the app handle it too.
    pub handled: bool,
}

pub fn respond(strategy: Strategy, outcome: Outcome, key: Key, preview: &str) -> Response {
    match strategy {
        Strategy::Marked => marked(outcome, key, preview),
        Strategy::Direct => direct(outcome, key),
        Strategy::Classic => classic(outcome, key),
    }
}

fn marked(outcome: Outcome, key: Key, preview: &str) -> Response {
    match outcome {
        Outcome::PassThrough => Response {
            op: None,
            handled: false,
        },
        Outcome::Update(_) => Response {
            op: Some(ClientOp::Mark(preview.to_owned())),
            handled: true,
        },
        Outcome::Commit {
            mut text, pass_key, ..
        } => match (pass_key, key) {
            // A typed boundary (space, punctuation): insert it with the word, in order.
            (true, Key::Char(c)) => {
                text.push(c);
                Response {
                    op: Some(ClientOp::Insert(text)),
                    handled: true,
                }
            }
            // Return, arrows, Esc: finish the word, then let the app act on the key.
            (true, _) => Response {
                op: Some(finish(text)),
                handled: false,
            },
            (false, _) => Response {
                op: Some(finish(text)),
                handled: true,
            },
        },
    }
}

fn finish(text: String) -> ClientOp {
    if text.is_empty() {
        ClientOp::ClearMark
    } else {
        ClientOp::Insert(text)
    }
}

fn direct(outcome: Outcome, key: Key) -> Response {
    match outcome {
        Outcome::PassThrough => Response {
            op: None,
            handled: false,
        },
        // Backspace removing just the last character: the app's own Backspace
        // does exactly that (some apps ignore a replacement with no text).
        Outcome::Update(edit)
            if key == Key::Backspace && edit.new.is_empty() && edit.old.chars().count() == 1 =>
        {
            Response {
                op: None,
                handled: false,
            }
        }
        Outcome::Update(edit) => Response {
            op: Some(ClientOp::Replace {
                old: edit.old,
                new: edit.new,
            }),
            handled: true,
        },
        Outcome::Commit { edit, pass_key, .. } => match (pass_key, key) {
            // Insert the boundary ourselves, after any final correction, so the
            // app does not autocorrect the Vietnamese word as it sees a space.
            (true, Key::Char(c)) => {
                let mut new = edit.new;
                new.push(c);
                Response {
                    op: Some(ClientOp::Replace { old: edit.old, new }),
                    handled: true,
                }
            }
            (pass_key, _) => {
                let op = (edit.old != edit.new).then_some(ClientOp::Replace {
                    old: edit.old,
                    new: edit.new,
                });
                Response {
                    op,
                    handled: !pass_key,
                }
            }
        },
    }
}

fn classic(outcome: Outcome, key: Key) -> Response {
    // Terminals and editors delete one character per Backspace; vkey's
    // letters are precomposed, so characters, not UTF-16 units.
    let keys = |old: &str, text: String, then_key: bool| ClientOp::Keys {
        delete: old.chars().count(),
        text,
        then_key,
    };
    // A plain letter with nothing to correct: the real key types it.
    let typed = |edit: &vkey_engine::Edit, c: char| {
        edit.old.is_empty() && edit.new.chars().eq(std::iter::once(c))
    };
    let pass = Response {
        op: None,
        handled: false,
    };
    match outcome {
        Outcome::PassThrough => pass,
        Outcome::Update(edit) => match key {
            Key::Char(c) if typed(&edit, c) => pass,
            _ => Response {
                op: (edit.old != edit.new).then(|| keys(&edit.old, edit.new, false)),
                handled: true,
            },
        },
        Outcome::Commit { edit, pass_key, .. } => match (pass_key, key) {
            // Nothing to fix: the boundary key goes straight on.
            (true, _) if edit.old == edit.new => pass,
            // The boundary is typed after the correction, in the same sequence.
            (true, Key::Char(c)) => {
                let mut text = edit.new;
                text.push(c);
                Response {
                    op: Some(keys(&edit.old, text, false)),
                    handled: true,
                }
            }
            // Otherwise the key is sent again after the correction, so it can
            // never reach the app first.
            (pass_key, _) => Response {
                op: (edit.old != edit.new || pass_key).then(|| keys(&edit.old, edit.new, pass_key)),
                handled: true,
            },
        },
    }
}

/// UTF-16 length, the unit of `NSRange`.
pub fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vkey_engine::{Engine, EngineConfig};

    fn run(engine: &mut Engine, strategy: Strategy, key: Key) -> Response {
        let outcome = engine.process(key);
        respond(strategy, outcome, key, engine.preview())
    }

    fn replace(old: &str, new: &str) -> Option<ClientOp> {
        Some(ClientOp::Replace {
            old: old.into(),
            new: new.into(),
        })
    }

    #[test]
    fn marked_typing_then_boundary_inserts_word_and_key() {
        let mut e = Engine::new(EngineConfig::default());
        let m = Strategy::Marked;
        assert_eq!(
            run(&mut e, m, Key::Char('a')),
            Response {
                op: Some(ClientOp::Mark("a".into())),
                handled: true
            }
        );
        assert_eq!(
            run(&mut e, m, Key::Char('s')),
            Response {
                op: Some(ClientOp::Mark("á".into())),
                handled: true
            }
        );
        assert_eq!(
            run(&mut e, m, Key::Char(' ')),
            Response {
                op: Some(ClientOp::Insert("á ".into())),
                handled: true
            }
        );
    }

    #[test]
    fn marked_boundary_with_no_word_passes_through() {
        let mut e = Engine::new(EngineConfig::default());
        assert_eq!(
            run(&mut e, Strategy::Marked, Key::Char(' ')),
            Response {
                op: None,
                handled: false
            }
        );
        assert_eq!(
            run(&mut e, Strategy::Marked, Key::Backspace),
            Response {
                op: None,
                handled: false
            }
        );
    }

    #[test]
    fn marked_return_commits_then_reaches_the_app() {
        let mut e = Engine::new(EngineConfig::default());
        run(&mut e, Strategy::Marked, Key::Char('a'));
        assert_eq!(
            run(&mut e, Strategy::Marked, Key::Nav),
            Response {
                op: Some(ClientOp::Insert("a".into())),
                handled: false
            }
        );
    }

    #[test]
    fn marked_deleting_the_whole_word_clears_the_mark() {
        let mut e = Engine::new(EngineConfig::default());
        run(&mut e, Strategy::Marked, Key::Char('a'));
        assert_eq!(
            run(&mut e, Strategy::Marked, Key::Backspace),
            Response {
                op: Some(ClientOp::Mark(String::new())),
                handled: true
            }
        );
        let out = Outcome::Commit {
            text: String::new(),
            edit: Default::default(),
            pass_key: false,
        };
        assert_eq!(
            respond(Strategy::Marked, out, Key::Backspace, ""),
            Response {
                op: Some(ClientOp::ClearMark),
                handled: true
            }
        );
    }

    #[test]
    fn direct_types_and_corrects_in_place() {
        let mut e = Engine::new(EngineConfig::default());
        let d = Strategy::Direct;
        let typed: Vec<_> = "tieengs"
            .chars()
            .map(|c| run(&mut e, d, Key::Char(c)).op)
            .collect();
        assert_eq!(
            typed,
            vec![
                replace("", "t"),
                replace("", "i"),
                replace("", "e"),
                replace("e", "ê"),
                replace("", "n"),
                replace("", "g"),
                replace("êng", "ếng"),
            ]
        );
        assert_eq!(
            run(&mut e, d, Key::Char(' ')),
            Response {
                op: replace("", " "),
                handled: true
            }
        );
    }

    #[test]
    fn direct_restores_english_at_the_boundary() {
        let mut e = Engine::new(EngineConfig::default());
        for c in "wow".chars() {
            run(&mut e, Strategy::Direct, Key::Char(c));
        }
        assert_eq!(e.preview(), "ươ");
        assert_eq!(
            run(&mut e, Strategy::Direct, Key::Char(' ')),
            Response {
                op: replace("ươ", "wow "),
                handled: true
            }
        );
    }

    #[test]
    fn direct_backspace_and_return() {
        let mut e = Engine::new(EngineConfig::default());
        for c in "as".chars() {
            run(&mut e, Strategy::Direct, Key::Char(c));
        }
        // Backspace removing the last letter is the app's own Backspace.
        assert_eq!(
            run(&mut e, Strategy::Direct, Key::Backspace),
            Response {
                op: None,
                handled: false
            }
        );
        run(&mut e, Strategy::Direct, Key::Char('b'));
        // Nothing to correct: no call, and Return reaches the app.
        assert_eq!(
            run(&mut e, Strategy::Direct, Key::Nav),
            Response {
                op: None,
                handled: false
            }
        );
        assert_eq!(
            run(&mut e, Strategy::Direct, Key::Backspace),
            Response {
                op: None,
                handled: false
            }
        );
    }

    #[test]
    fn strategy_follows_the_switch_and_overrides() {
        use vkey_config::AppSettings;
        let mut c = Config::default();
        assert_eq!(
            strategy_for(Some("com.google.Chrome"), &c),
            Strategy::Direct
        );
        assert_eq!(
            strategy_for(Some("com.apple.Terminal"), &c),
            Strategy::Direct
        );
        assert_eq!(strategy_for(None, &c), Strategy::Direct);
        c.apps.insert(
            "com.google.Chrome".into(),
            AppSettings {
                no_underline: false,
                classic: false,
            },
        );
        assert_eq!(
            strategy_for(Some("com.google.Chrome"), &c),
            Strategy::Marked
        );
        c.no_underline = false;
        assert_eq!(strategy_for(Some("com.apple.Notes"), &c), Strategy::Marked);
        c.apps.insert(
            "com.apple.Notes".into(),
            AppSettings {
                no_underline: true,
                classic: false,
            },
        );
        assert_eq!(strategy_for(Some("com.apple.Notes"), &c), Strategy::Direct);
        c.apps.insert(
            "com.superlogical.rex".into(),
            AppSettings {
                no_underline: true,
                classic: true,
            },
        );
        assert_eq!(
            strategy_for(Some("com.superlogical.rex"), &c),
            Strategy::Classic
        );
    }

    fn classic_keys(delete: usize, text: &str, then_key: bool) -> Option<ClientOp> {
        Some(ClientOp::Keys {
            delete,
            text: text.into(),
            then_key,
        })
    }

    #[test]
    fn classic_sends_backspaces_then_letters() {
        let mut e = Engine::new(EngineConfig::default());
        let mut last = None;
        for c in "tieeng".chars() {
            last = Some(run(&mut e, Strategy::Classic, Key::Char(c)));
        }
        // A plain letter: the real key types it.
        assert_eq!(
            last.unwrap(),
            Response {
                op: None,
                handled: false
            }
        );
        let r = run(&mut e, Strategy::Classic, Key::Char('s'));
        assert_eq!(r.op, classic_keys(3, "ếng", false), "tiêng -> tiếng");
        assert!(r.handled);
        // Space ends the word: nothing to fix, the real key goes through.
        let r = run(&mut e, Strategy::Classic, Key::Char(' '));
        assert_eq!(
            r,
            Response {
                op: None,
                handled: false
            }
        );
    }

    #[test]
    fn classic_corrects_marks_with_backspace() {
        let mut e = Engine::new(EngineConfig::default());
        let plain = Response {
            op: None,
            handled: false,
        };
        assert_eq!(run(&mut e, Strategy::Classic, Key::Char('d')), plain);
        let r = run(&mut e, Strategy::Classic, Key::Char('d'));
        assert_eq!(r.op, classic_keys(1, "đ", false), "dd -> đ");
        assert_eq!(run(&mut e, Strategy::Classic, Key::Char('i')), plain);
        assert_eq!(e.preview(), "đi");
    }

    #[test]
    fn classic_restores_english_before_the_boundary() {
        let mut e = Engine::new(EngineConfig::default());
        for c in "pass".chars() {
            run(&mut e, Strategy::Classic, Key::Char(c));
        }
        assert_eq!(e.preview(), "pas");
        let r = run(&mut e, Strategy::Classic, Key::Char(' '));
        assert_eq!(
            r.op,
            classic_keys(0, "s ", false),
            "pas -> pass, then the space"
        );
    }

    #[test]
    fn classic_resends_return_after_a_correction() {
        let mut e = Engine::new(EngineConfig::default());
        for c in "pass".chars() {
            run(&mut e, Strategy::Classic, Key::Char(c));
        }
        let r = run(&mut e, Strategy::Classic, Key::Nav);
        assert_eq!(r.op, classic_keys(0, "s", true));
        assert!(r.handled, "Return is consumed and sent again after the fix");

        // No correction: Return goes straight to the app.
        let mut e = Engine::new(EngineConfig::default());
        for c in "vieetj".chars() {
            run(&mut e, Strategy::Classic, Key::Char(c));
        }
        let r = run(&mut e, Strategy::Classic, Key::Nav);
        assert_eq!(r.op, None);
        assert!(!r.handled);
    }

    #[test]
    fn classic_counts_characters_not_utf16_units() {
        let mut e = Engine::new(EngineConfig::default());
        for c in "nguowif".chars() {
            run(&mut e, Strategy::Classic, Key::Char(c));
        }
        assert_eq!(e.preview(), "người");
        let r = run(&mut e, Strategy::Classic, Key::Backspace);
        assert_eq!(r.op, classic_keys(1, "", false));
    }

    #[test]
    fn direct_backspace_of_one_letter_is_the_apps_own() {
        let mut e = Engine::new(EngineConfig::default());
        for c in "tieengs".chars() {
            run(&mut e, Strategy::Direct, Key::Char(c));
        }
        let r = run(&mut e, Strategy::Direct, Key::Backspace);
        assert_eq!(
            r,
            Response {
                op: None,
                handled: false
            }
        );
        assert_eq!(e.preview(), "tiến");
    }

    #[test]
    fn utf16_counts_code_units() {
        assert_eq!(utf16_len("tiếng"), 5);
        assert_eq!(utf16_len("😀"), 2);
    }
}
