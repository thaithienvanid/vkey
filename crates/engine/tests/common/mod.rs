//! A model text field that carries out the engine's edits, shared by the integration tests.

#![allow(dead_code)] // each test binary uses a part of it

pub mod syllables;

use vkey_engine::{Edit, Engine, Key, Outcome, Part};

#[derive(Default)]
pub struct Field {
    pub text: String,
}

impl Field {
    /// Replace the end of the text. The engine must always describe exactly what is there.
    pub fn apply(&mut self, edit: &Edit) {
        assert!(
            self.text.ends_with(edit.old.as_str()),
            "{:?} is not at the end of {:?}",
            edit.old,
            self.text
        );
        self.text.truncate(self.text.len() - edit.old.len());
        self.text.push_str(&edit.new);
    }

    /// Press a key; the field handles it itself when the engine passes it on.
    pub fn press(&mut self, engine: &mut Engine, key: Key) {
        let pass_key = match engine.process(key) {
            Outcome::PassThrough => true,
            Outcome::Update(edit) => {
                self.apply(&edit);
                false
            }
            Outcome::Commit {
                edit,
                expansion,
                pass_key,
            } => {
                self.apply(&edit);
                for part in expansion.into_iter().flat_map(|e| e.parts) {
                    if let Part::Text(text) = part {
                        self.text.push_str(&text);
                    }
                }
                pass_key
            }
        };
        match key {
            Key::Char(c) | Key::Boundary(c) if pass_key => self.text.push(c),
            Key::Backspace if pass_key => {
                self.text.pop();
            }
            _ => {}
        }
        assert!(self.text.ends_with(engine.preview()));
    }

    pub fn press_all(&mut self, engine: &mut Engine, keys: impl IntoIterator<Item = char>) {
        for ch in keys {
            self.press(engine, Key::Char(ch));
        }
    }

    /// Finish the last word, as a space or Enter would.
    pub fn finish(&mut self, engine: &mut Engine) {
        if let Some(commit) = engine.commit() {
            self.apply(&commit.edit);
            for part in commit.expansion.into_iter().flat_map(|e| e.parts) {
                if let Part::Text(text) = part {
                    self.text.push_str(&text);
                }
            }
        }
    }
}

/// Type `keys` into an empty field and finish the last word.
pub fn type_text(engine: &mut Engine, keys: &str) -> String {
    engine.reset();
    let mut field = Field::default();
    field.press_all(engine, keys.chars());
    field.finish(engine);
    field.text
}

/// Lines with content, and their 1-based numbers. `#` starts a comment line.
pub fn data_lines(src: &str) -> impl Iterator<Item = (usize, &str)> {
    src.lines()
        .enumerate()
        .map(|(i, line)| (i + 1, line.trim_end()))
        .filter(|(_, line)| !line.is_empty() && !line.starts_with('#'))
}

/// Split a `keys -> text` row.
pub fn split_row(line: &str) -> Option<(&str, &str)> {
    line.split_once(" -> ")
        .or_else(|| line.strip_suffix(" ->").map(|keys| (keys, "")))
}

pub fn report(what: &str, checked: usize, failures: &[String]) {
    assert!(
        failures.is_empty(),
        "{} of {checked} {what} failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
