#![no_std]

extern crate alloc;

mod english;
mod expansion;
pub mod inverse;
mod secret;
pub mod syllable;
pub mod unicode;

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use secret::Secret;
use smol_str::SmolStr;
use vkey_methods::{MethodSpec, ToneOp};

pub use expansion::{Expansion, LocalDateTime, Part, format_datetime, parse_expansion};
pub use syllable::ToneStyle;

/// Maximum number of raw keystrokes buffered for a single word.
pub const MAX_WORD_KEYS: usize = 64;
/// Longer text is no amount. The keys are wiped at the next space.
const MAX_AMOUNT_KEYS: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroRule {
    pub trigger: SmolStr,
    pub expansion: SmolStr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineConfig {
    pub method: MethodSpec,
    pub tone_style: ToneStyle,
    pub free_tone_placement: bool,
    pub bracket_shortcuts: bool,
    pub restore_non_vietnamese: bool,
    pub auto_capitalise: bool,
    pub quick_telex: bool,
    pub macros_enabled: bool,
    pub macros: Vec<MacroRule>,
    /// The user's own words that are always left as typed, whatever their letters mean in the
    /// method (`test` is Telex for `tét`). Compared without regard to case.
    pub keep_words: Vec<SmolStr>,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            method: vkey_methods::telex(),
            tone_style: ToneStyle::Old,
            free_tone_placement: true,
            bracket_shortcuts: false,
            restore_non_vietnamese: true,
            auto_capitalise: false,
            quick_telex: false,
            macros_enabled: false,
            macros: Vec::new(),
            keep_words: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Backspace,
    Escape,
    Boundary(char),
    Nav,
}

/// The changed tail of the word: `old` is currently on screen, `new` replaces it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub old: SmolStr,
    pub new: SmolStr,
}

impl Edit {
    pub fn is_empty(&self) -> bool {
        self.old.is_empty() && self.new.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub edit: Edit,
    pub expansion: Option<Expansion>,
}

/// Result of flushing an active word without expanding macros (e.g. on app shortcut,
/// mode toggle, or focus loss).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flush {
    pub text: String,
    pub edit: Edit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    PassThrough,
    Update(Edit),
    Commit {
        edit: Edit,
        expansion: Option<Expansion>,
        pass_key: bool,
    },
}

/// How the current word is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reading {
    /// No key had an effect yet, so the letters are the keys.
    Plain,
    /// Keys turned into marks or tones. `complete` tells whether a word can end like this.
    Vietnamese { complete: bool },
    /// The keys, because they make no Vietnamese word. `slipped`: the key pressed last broke a word
    /// that showed marks, so that Backspace takes it back.
    Keys { slipped: bool },
    /// The keys, because the user pressed Esc.
    Restored,
}

/// Where the next word stands, for capitals at the start of a sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sentence {
    Start,
    Middle,
    /// After `.`, `!` or `?`: a space starts the next sentence.
    Ended,
}

/// A finished word that Backspace can bring back (see [`Engine::resume_previous`]).
struct FinishedWord {
    raw: Secret,
    rendered: Secret,
    reading: Reading,
    in_joined_token: bool,
    last_boundary: Option<char>,
    sentence: Sentence,
}

pub struct Engine {
    cfg: EngineConfig,
    /// The word just before the caret, separated from it by exactly one character.
    previous: Option<FinishedWord>,
    /// Raw keystrokes of the current word.
    raw: Secret,
    /// The word on screen.
    rendered: Secret,
    reading: Reading,
    /// True while typing a contiguous token joined by `.`, `/`, `\`, `@`, `_`, or `:`
    /// (URLs, domains, file paths, emails, `snake_case`) until whitespace or navigation.
    in_joined_token: bool,
    /// The keys since the last whitespace, up to [`MAX_AMOUNT_KEYS`], to tell an amount (`200k`)
    /// from an address or a path.
    token: Secret,
    /// Boundary character typed immediately before the current word, if any.
    last_boundary: Option<char>,
    sentence: Sentence,
}

impl Engine {
    pub fn new(cfg: EngineConfig) -> Self {
        Self {
            cfg,
            previous: None,
            raw: Secret::with_capacity(MAX_WORD_KEYS),
            rendered: Secret::with_capacity(MAX_WORD_KEYS * 2),
            reading: Reading::Plain,
            in_joined_token: false,
            token: Secret::with_capacity(MAX_AMOUNT_KEYS),
            last_boundary: None,
            sentence: Sentence::Middle,
        }
    }

    /// Adopt new settings between words. The keys of the word typed last belong to the old method,
    /// so it can no longer be continued.
    pub fn set_config(&mut self, cfg: EngineConfig) {
        self.cfg = cfg;
        self.previous = None;
    }

    pub fn config(&self) -> &EngineConfig {
        &self.cfg
    }

    pub fn preview(&self) -> &str {
        &self.rendered
    }

    pub fn is_composing(&self) -> bool {
        !self.raw.is_empty()
    }

    fn clear_word(&mut self) {
        self.raw.clear();
        self.rendered.clear();
        self.reading = Reading::Plain;
    }

    pub fn reset(&mut self) {
        self.previous = None;
        self.clear_word();
        self.in_joined_token = false;
        self.token.clear();
        self.last_boundary = None;
        self.sentence = Sentence::Middle;
    }

    /// Decide whether the boundary `ch` glues the current word to the next one as a
    /// technical token (URL, domain, path, email, `snake_case`) that must stay raw.
    ///
    /// Vietnamese prose also uses these separators without spaces (`và/hoặc`, `anh/chị`,
    /// `Tên:Nguyễn`, `@Nguyễn`, `rồi...thôi`), so a separator that follows a Vietnamese word
    /// does not start a technical token.
    fn joins_token(&self, ch: char) -> bool {
        if !matches!(ch, '.' | '/' | '\\' | '@' | '_' | ':') {
            return false;
        }
        if ch == '/' && is_amount(&self.token) {
            return false;
        }
        if self.raw.is_empty() {
            return match ch {
                // `...` is an ellipsis; `.gitignore` and `../` are resolved by the next key.
                '.' => self.in_joined_token && self.last_boundary != Some('.'),
                '/' | '\\' | '_' => true,
                _ => self.in_joined_token,
            };
        }
        if self.in_joined_token {
            return true;
        }
        let transformed = self.reading == Reading::Vietnamese { complete: true };
        match ch {
            '_' | '@' => true,
            '.' => !transformed,
            _ => !transformed && !self.is_plain_vietnamese_word(),
        }
    }

    /// True if the untransformed current word reads as Vietnamese prose (`anh`, `nam`) or a
    /// measurement unit (`km/giờ`), as opposed to a path segment or URL scheme.
    fn is_plain_vietnamese_word(&self) -> bool {
        let word = self.word_keys();
        let letters: Vec<syllable::Letter> = word
            .chars()
            .map(|c| plain_letter(c.to_ascii_lowercase(), c.is_ascii_uppercase()))
            .collect();
        if letters.iter().any(|l| l.is_vowel()) {
            return syllable::parse_and_validate(&letters, unicode::Tone::None).is_some()
                && syllable::is_complete_syllable(&letters, unicode::Tone::None);
        }
        ["km", "kg", "cm", "mm", "ml", "m", "g", "l"]
            .iter()
            .any(|unit| word.eq_ignore_ascii_case(unit))
    }

    fn restore_target_if_incomplete(&self) -> Option<String> {
        // Incomplete Vietnamese prefix at a word boundary (e.g. untoned stop coda `kêp`->`keep`,
        // `rôt`->`root`, `lôp`->`loop`, or open `ră`->`raw`, `ươ`->`wow`).
        let is_incomplete = self.reading == Reading::Vietnamese { complete: false };
        // `miss` reads `mis` while it may still become `mistake`; the space settles it.
        let shows_keys = self.cfg.restore_non_vietnamese
            && self.reading != Reading::Restored
            && !self.in_joined_token
            && (is_incomplete || english::is_doubled_ending(self.word_keys()));
        shows_keys.then(|| self.capitalised(self.raw.to_string()))
    }

    /// `text` as this word shows it: with a capital at the start of a sentence.
    fn capitalised(&self, text: String) -> String {
        if self.cfg.auto_capitalise && self.sentence == Sentence::Start {
            capitalise_first(&text)
        } else {
            text
        }
    }

    /// Whether the word on screen is just what was typed.
    fn shows_keys(&self) -> bool {
        *self.rendered == *self.raw || *self.rendered == *self.capitalised(self.raw.to_string())
    }

    /// Show the word as it was typed.
    fn show_keys(&mut self) {
        self.rendered.set(self.capitalised(self.raw.to_string()));
    }

    pub fn commit_without_macro(&mut self) -> Option<Flush> {
        if self.raw.is_empty() {
            return None;
        }
        let (text, edit) = if let Some(target) = self.restore_target_if_incomplete() {
            let edit = diff_edit(&self.rendered, &target);
            (target, edit)
        } else {
            (
                self.rendered.to_string(),
                Edit {
                    old: SmolStr::default(),
                    new: SmolStr::default(),
                },
            )
        };
        self.clear_word();
        self.sentence = Sentence::Middle;
        Some(Flush { text, edit })
    }

    pub fn commit(&mut self) -> Option<Commit> {
        if self.raw.is_empty() {
            return None;
        }
        let expansion = self.match_macro();
        let edit = if expansion.is_some() {
            Edit {
                old: SmolStr::new(&*self.rendered),
                new: SmolStr::default(),
            }
        } else if let Some(target) = self.restore_target_if_incomplete() {
            diff_edit(&self.rendered, &target)
        } else {
            Edit {
                old: SmolStr::default(),
                new: SmolStr::default(),
            }
        };
        self.clear_word();
        self.sentence = Sentence::Middle;
        Some(Commit { edit, expansion })
    }

    /// The finished word and separator directly before the caret, if Backspace may reopen it.
    pub fn resumable(&self) -> Option<(&str, char)> {
        let previous = self.previous.as_ref()?;
        Some((&previous.rendered, self.last_boundary?))
    }

    /// Continue the word before the caret after the separator behind it was deleted, so that
    /// `viet`, Space, Backspace, `j` gives `viẹt`.
    ///
    /// Only for front ends that edit text in place: the word is already in the document, and the
    /// next edits replace parts of it.
    pub fn resume_previous(&mut self) -> bool {
        let Some(previous) = self.previous.take() else {
            return false;
        };
        self.raw = previous.raw;
        self.rendered = previous.rendered;
        self.reading = previous.reading;
        self.in_joined_token = previous.in_joined_token;
        self.last_boundary = previous.last_boundary;
        self.sentence = previous.sentence;
        true
    }

    /// The current word as it will read once `boundary` finishes it.
    fn finished_word(&self, boundary: char) -> Option<FinishedWord> {
        if self.raw.is_empty() || boundary.is_control() || self.match_macro().is_some() {
            return None;
        }
        let mut rendered = self.rendered.clone();
        let mut reading = self.reading;
        if let Some(keys) = self.restore_target_if_incomplete() {
            rendered.set(keys);
            reading = Reading::Keys { slipped: false };
        }
        Some(FinishedWord {
            raw: self.raw.clone(),
            rendered,
            reading,
            in_joined_token: self.in_joined_token,
            last_boundary: self.last_boundary,
            sentence: self.sentence,
        })
    }

    pub fn process(&mut self, key: Key) -> Outcome {
        let finished = match key {
            Key::Boundary(ch) => self.finished_word(ch),
            Key::Char(ch) if !self.is_word_char(ch) => self.finished_word(ch),
            _ => None,
        };
        self.previous = None;
        let slipped = self.reading == Reading::Keys { slipped: true };
        let outcome = if slipped && key == Key::Backspace {
            self.take_back_slip()
        } else {
            self.process_key(key)
        };
        self.previous = finished;
        match key {
            Key::Boundary(ch) | Key::Char(ch) if !ch.is_whitespace() => {
                if self.token.chars().count() < MAX_AMOUNT_KEYS {
                    self.token.push(ch);
                }
            }
            Key::Backspace => {
                self.token.pop();
            }
            Key::Escape => {}
            _ => self.token.clear(),
        }
        outcome
    }

    /// Show the word as it was before the key that broke it.
    fn take_back_slip(&mut self) -> Outcome {
        let prev = self.rendered.to_string();
        self.raw.pop();
        self.rerender();
        Outcome::Update(diff_edit(&prev, &self.rendered))
    }

    fn process_key(&mut self, key: Key) -> Outcome {
        match key {
            Key::Nav => {
                self.in_joined_token = false;
                self.sentence = Sentence::Middle;
                self.last_boundary = None;
                // Moving the caret finishes the word but must never expand a macro.
                if let Some(flush) = self.commit_without_macro() {
                    Outcome::Commit {
                        edit: flush.edit,
                        expansion: None,
                        pass_key: true,
                    }
                } else {
                    Outcome::PassThrough
                }
            }
            Key::Boundary(ch) => {
                let joins = self.cfg.restore_non_vietnamese && self.joins_token(ch);
                let committed = self.commit();
                self.in_joined_token = joins;
                self.last_boundary = Some(ch);
                self.sentence = match ch {
                    '.' | '!' | '?' => Sentence::Ended,
                    '\n' | '\r' => Sentence::Start,
                    // Finishing a word has set `Middle`.
                    ' ' if self.sentence != Sentence::Middle => Sentence::Start,
                    _ => Sentence::Middle,
                };

                if let Some(c) = committed {
                    Outcome::Commit {
                        edit: c.edit,
                        expansion: c.expansion,
                        pass_key: true,
                    }
                } else {
                    Outcome::PassThrough
                }
            }
            Key::Escape => {
                if self.raw.is_empty() {
                    self.in_joined_token = false;
                    return Outcome::PassThrough;
                }
                // If no Vietnamese transformation is active (plain English word or 2nd Esc
                // after restoring raw keys), commit the word as-is and let Esc pass through
                // so Spotlight, modal dialogs, autocomplete popups, and Vim work normally.
                if self.reading == Reading::Restored || self.shows_keys() {
                    self.clear_word();
                    self.in_joined_token = false;
                    self.sentence = Sentence::Middle;
                    return Outcome::Commit {
                        edit: Edit {
                            old: SmolStr::default(),
                            new: SmolStr::default(),
                        },
                        expansion: None,
                        pass_key: true,
                    };
                }
                self.reading = Reading::Restored;
                let prev = self.rendered.to_string();
                self.show_keys();
                Outcome::Update(diff_edit(&prev, &self.rendered))
            }
            Key::Backspace => {
                if self.raw.is_empty() {
                    self.in_joined_token = false;
                    self.sentence = Sentence::Middle;
                    return Outcome::PassThrough;
                }
                let prev = self.rendered.to_string();
                let is_kept = matches!(self.reading, Reading::Keys { .. } | Reading::Restored)
                    || self.in_joined_token;
                if is_kept && self.shows_keys() {
                    self.raw.pop();
                    if self.raw.is_empty() {
                        self.clear_word();
                        return Outcome::Update(diff_edit(&prev, ""));
                    }
                    // Keep showing raw keys while deleting inside a restored or joined word.
                    self.show_keys();
                    return Outcome::Update(diff_edit(&prev, &self.rendered));
                }

                // Backspace always removes the last *visible* character.
                let mut shortened = self.rendered.to_string();
                shortened.pop();
                if shortened.is_empty() {
                    self.clear_word();
                    return Outcome::Update(diff_edit(&prev, ""));
                }

                if !matches!(self.reading, Reading::Vietnamese { .. }) {
                    // Plain untransformed prefix (e.g. `via` -> Backspace -> `vi`):
                    // drop the last raw key without keeping the word as typed, so
                    // subsequent Vietnamese keystrokes (`eetj` -> `việt`) still transform!
                    let mut raw: Vec<char> = self.raw.chars().collect();
                    raw.pop();
                    if self.capitalised(self.render(&raw).text) == shortened {
                        self.raw.pop();
                        self.rerender();
                        return Outcome::Update(diff_edit(&prev, &self.rendered));
                    }
                }

                // Re-derive raw keys via the inverse encoder so subsequent keys continue
                // working naturally.
                let (new_raw, res) = self.keys_for(&shortened);
                self.raw.set(new_raw.into_iter().collect());
                // Re-render under the active tone style so deleting a coda immediately
                // rebalances tone placement (e.g. `hoàn` -> `hòa` in Classic style), while
                // preserving the exact shortened text if re-rendering would change a letter
                // (`thướ` alone reads as `thuở` without its tone).
                let is_vietnamese = matches!(res.reading, Reading::Vietnamese { .. });
                let faithful = is_vietnamese && has_same_letters(&res.text, &shortened);
                self.rendered
                    .set(if faithful { res.text } else { shortened });
                self.reading = if is_vietnamese || !self.shows_keys() {
                    // The user chose to end the word here, so Space must not bring the keys back.
                    Reading::Vietnamese { complete: true }
                } else {
                    res.reading
                };

                Outcome::Update(diff_edit(&prev, &self.rendered))
            }
            Key::Char(ch) => {
                if !self.is_word_char(ch) {
                    return self.process_key(Key::Boundary(ch));
                }

                // Buffer cap: commit the buffered word cleanly and pass the overflow key through
                // so neither HiddenPreedit nor DirectReplace loses any characters. No Vietnamese
                // word is that long, so the rest of it stays as typed too.
                if self.raw.chars().count() >= MAX_WORD_KEYS
                    && let Some(c) = self.commit()
                {
                    self.in_joined_token = true;
                    return Outcome::Commit {
                        edit: c.edit,
                        expansion: c.expansion,
                        pass_key: true,
                    };
                }

                let prev = self.rendered.to_string();
                let showed_marks = matches!(self.reading, Reading::Vietnamese { .. })
                    && prev.chars().any(is_marked_letter);
                // Repeating a key is how a mark is undone, so it is no slip.
                let is_repeat = self
                    .raw
                    .chars()
                    .next_back()
                    .is_some_and(|last| last.eq_ignore_ascii_case(&ch));
                if self.sentence == Sentence::Ended {
                    self.sentence = Sentence::Middle;
                }
                self.raw.push(ch);

                if self.reading == Reading::Restored || self.in_joined_token {
                    self.rendered.push(ch);
                    return Outcome::Update(diff_edit(&prev, &self.rendered));
                }

                self.rerender();
                if matches!(self.reading, Reading::Keys { .. }) {
                    self.reading = Reading::Keys {
                        slipped: showed_marks && !is_repeat && !self.is_keep_word(),
                    };
                }
                Outcome::Update(diff_edit(&prev, &self.rendered))
            }
        }
    }

    fn continues_macro_prefix(&self, ch: char) -> bool {
        if self.in_joined_token
            || !self.cfg.macros_enabled
            || self.cfg.macros.is_empty()
            || ch.is_whitespace()
            || ch.is_control()
        {
            return false;
        }
        self.cfg.macros.iter().any(|rule| {
            let trig = rule.trigger.as_str();
            (trig.starts_with(&*self.raw) && trig[self.raw.len()..].starts_with(ch))
                || (trig.starts_with(&*self.rendered)
                    && trig[self.rendered.len()..].starts_with(ch))
        })
    }

    fn uses_bracket_shortcuts(&self) -> bool {
        self.cfg.bracket_shortcuts || self.cfg.method.bracket_shortcuts
    }

    fn is_word_char(&self, ch: char) -> bool {
        if ch.is_ascii_alphabetic() {
            return true;
        }
        // Digits that act as tone/mark keys in the active method (e.g. VNI 0-9)
        if ch.is_ascii_digit() {
            let m = &self.cfg.method;
            if m.tone_for_key(ch).is_some()
                || m.is_circumflex_key(ch)
                || m.is_horn_key(ch)
                || m.is_breve_key(ch)
                || m.is_stroke_key(ch)
            {
                // Only treat digits as word chars if we're already inside a word
                return !self.raw.is_empty();
            }
        }
        // Optional legacy bracket shortcuts (`[`, `]`, `{`, `}`) when enabled in config or method
        if self.uses_bracket_shortcuts() && matches!(ch, '[' | ']' | '{' | '}') {
            return true;
        }
        // Symbol-prefixed or symbol-containing macro triggers (e.g. `;sig`, `/addr`, `@@`, `c++`)
        if self.continues_macro_prefix(ch) {
            return true;
        }
        false
    }

    fn rerender(&mut self) {
        let res = self.compute_render();
        self.rendered.set(self.capitalised(res.text));
        self.reading = res.reading;
    }

    /// Keys that reproduce `text`, and what they render to. When tones may not float to the end
    /// of the word, the tone key is moved back to where it still applies.
    fn keys_for(&self, text: &str) -> (Vec<char>, RenderResult) {
        let keys = inverse::inverse_encode(text, &self.cfg.method);
        let res = self.render(&keys);
        if self.cfg.free_tone_placement
            || res.text == text
            || !keys
                .last()
                .is_some_and(|k| self.cfg.method.tone_for_key(*k).is_some())
        {
            return (keys, res);
        }
        for at in (1..keys.len() - 1).rev() {
            let mut moved = keys.clone();
            let tone = moved.remove(keys.len() - 1);
            moved.insert(at, tone);
            let res = self.render(&moved);
            if res.text == text {
                return (moved, res);
            }
        }
        (keys, res)
    }

    fn is_keep_word(&self) -> bool {
        self.cfg.keep_words.iter().any(|word| {
            word.eq_ignore_ascii_case(&self.raw) || word.eq_ignore_ascii_case(self.word_keys())
        })
    }

    fn compute_render(&self) -> RenderResult {
        if self.is_keep_word() {
            return RenderResult::keys(&self.raw);
        }
        let raw_chars: Vec<char> = self.raw.chars().collect();
        self.render(&raw_chars)
    }

    /// How many symbols at the start of `keys` were only kept because a macro might begin with
    /// them. Once none can, the word behind them is read as usual: `(tiếng` next to a macro `(c)`.
    /// A path stays as typed.
    fn literal_prefix(&self, keys: &[char]) -> usize {
        let brackets_on = self.uses_bracket_shortcuts();
        let is_symbol = |c: &char| {
            !c.is_ascii_alphanumeric() && !(brackets_on && matches!(c, '[' | ']' | '{' | '}'))
        };
        let len = keys.iter().take_while(|c| is_symbol(c)).count();
        let starts_macro = || {
            let typed: String = keys.iter().collect();
            self.cfg
                .macros
                .iter()
                .any(|m| m.trigger.starts_with(&*typed))
        };
        if len == 0
            || len == keys.len()
            || matches!(keys[len - 1], '/' | '\\' | '_')
            || starts_macro()
        {
            return 0;
        }
        len
    }

    /// The typed keys without such symbols.
    fn word_keys(&self) -> &str {
        if self.raw.starts_with(|c: char| c.is_ascii_alphanumeric()) {
            return &self.raw;
        }
        let keys: Vec<char> = self.raw.chars().collect();
        let symbols = &keys[..self.literal_prefix(&keys)];
        &self.raw[symbols.iter().map(|c| c.len_utf8()).sum()..]
    }

    fn render(&self, raw_chars: &[char]) -> RenderResult {
        let (prefix, word) = raw_chars.split_at(self.literal_prefix(raw_chars));
        let mut res = self.render_word(word);
        if !prefix.is_empty() {
            res.text.insert_str(0, &prefix.iter().collect::<String>());
        }
        res
    }

    fn render_word(&self, raw_chars: &[char]) -> RenderResult {
        let res = self.render_keys(raw_chars);

        if self.cfg.restore_non_vietnamese
            && let Some(&(idx, kind)) = res.undos.last()
        {
            let without_repeat = without(raw_chars, idx);
            let (last, reading) =
                match self.read_undo(raw_chars, &without_repeat, &res.text, idx, kind) {
                    UndoReading::Spelling => (None, Reading::Keys { slipped: false }),
                    UndoReading::Undo if !res.is_keys() => return res,
                    UndoReading::Undo | UndoReading::Word => (Some(idx), Reading::Plain),
                };
            // Show the keys as letters, except those that only undid something, also earlier in
            // the word.
            let is_undo = |at: usize| {
                last == Some(at)
                    || (at != idx
                        && res.undos.iter().any(|(undo, _)| *undo == at)
                        && is_undo_mid_word(raw_chars, at))
            };
            let text: String = (0..raw_chars.len())
                .filter(|at| !is_undo(*at))
                .map(|at| raw_chars[at])
                .collect();
            return RenderResult::new(text, reading);
        }
        res
    }

    /// Repeating a key undoes its tone or mark (`tesst` -> `test`, `xooong` -> `xoong`),
    /// but repeated letters are also how English is spelled (`password`, `offer`, `basis`,
    /// `cheese`, `daddy`). Decide which one was meant for the key at `idx` that triggered an undo.
    /// `without_repeat` is the word as it reads if that key was only pressed to undo,
    /// and `undone` as it shows if every other key keeps its effect.
    fn read_undo(
        &self,
        raw: &[char],
        without_repeat: &str,
        undone: &str,
        idx: usize,
        kind: UndoKind,
    ) -> UndoReading {
        let key = raw[idx].to_ascii_lowercase();
        if !key.is_ascii_alphabetic() || idx == 0 {
            return UndoReading::Undo;
        }
        // `basis`, `cheese`, `awkward`: the repeats are apart, and undoing would drop a letter mid-word.
        if !raw[idx - 1].eq_ignore_ascii_case(&key) {
            return UndoReading::Spelling;
        }
        // `asString`, `toOptions`: the next word of a name in code.
        if raw[idx].is_ascii_uppercase() && raw[idx - 1].is_ascii_lowercase() {
            return UndoReading::Spelling;
        }
        let (before, after) = (&raw[..idx], &raw[idx + 1..]);
        let is_vowel = |c: &char| unicode::is_vowel_base(c.to_ascii_lowercase());
        let first_vowel = before.iter().position(is_vowel);
        // Look only before the repeat, and from the vowel on: the `s` of `swff` is no tone. Without
        // a vowel letter, the vowel is the `ư` typed as `w`.
        let rhyme = first_vowel
            .or_else(|| before.iter().position(|c| c.eq_ignore_ascii_case(&'w')))
            .unwrap_or(0);
        let has_other_tone = kind == UndoKind::Tone
            && before[rhyme..].iter().any(|c| {
                !c.eq_ignore_ascii_case(&key) && self.cfg.method.tone_for_key(*c).is_some()
            });
        match after.first() {
            Some(next) if next.eq_ignore_ascii_case(&key) => {} // `passs` is `pass`
            Some(_) => {
                // `wjje`: undoing the tone of a bare `ư` would drop a letter.
                if !is_undo_mid_word(raw, idx)
                    || (kind == UndoKind::Tone
                        && first_vowel.is_none()
                        && after.iter().any(is_vowel))
                {
                    return UndoReading::Spelling;
                }
            }
            None => {
                // `express`: somebody doubling a tone key for its letter has typed no other tone.
                // `password`, `caress`: the single-letter spelling would have been left alone
                // anyway, so there was nothing to undo.
                let single: Vec<char> = without_repeat.chars().collect();
                let alone = self.render_keys(&single);
                if has_other_tone || !matches!(alone.reading, Reading::Vietnamese { .. }) {
                    return UndoReading::Spelling;
                }
            }
        }
        // `rooff`, `wass`, `defendd`: undoing only this key would leave `rôf`, `ưas` and `dềnd`,
        // which nobody means. Nor may it lose the `r` of `caresss` or the `w` of `paywaall`.
        let is_english = match kind {
            _ if undone.is_ascii() => undone.len() < without_repeat.len(),
            UndoKind::Tone => {
                let is_double = |a: char, b: char| {
                    a.eq_ignore_ascii_case(&b) && matches!(b.to_ascii_lowercase(), 'e' | 'o')
                };
                (first_vowel == Some(1) && raw[0].eq_ignore_ascii_case(&'w'))
                    || matches!(before[rhyme..idx - 1], [a, b] if is_double(a, b))
            }
            UndoKind::Mark => key == 'd',
        };
        if is_english {
            UndoReading::Word
        } else {
            UndoReading::Undo
        }
    }

    /// Whether `keys` read as a word whose marks are on screen. In `meow` or `deda` they are not, so
    /// repeating the key that carries one has nothing to undo and types a letter.
    fn shows_marks(&self, keys: &[char]) -> bool {
        !self.render_keys(keys).is_keys()
    }

    fn render_keys(&self, raw_chars: &[char]) -> RenderResult {
        if raw_chars.is_empty() {
            return RenderResult::new(String::new(), Reading::Plain);
        }
        let typed = || raw_chars.iter().collect::<String>();
        // `www` is always the web prefix, never a doubled undo of `ư`.
        if raw_chars.len() >= 3 && raw_chars[..3].iter().all(|c| c.eq_ignore_ascii_case(&'w')) {
            return RenderResult::new(typed(), Reading::Plain);
        }

        let m = &self.cfg.method;
        let brackets_on = self.uses_bracket_shortcuts();
        // Symbol-prefixed or symbol-containing tokens (e.g. `;sig`, `/addr`, `@@`, `c++`
        // buffered for macro matching) never undergo Vietnamese Telex/VNI diacritic transforms.
        if raw_chars.iter().any(|&c| {
            !c.is_ascii_alphanumeric() && !(brackets_on && matches!(c, '[' | ']' | '{' | '}'))
        }) {
            return RenderResult::new(typed(), Reading::Plain);
        }

        let mut letters: Vec<syllable::Letter> = Vec::with_capacity(raw_chars.len());
        let mut word_tone = unicode::Tone::None;
        let mut undone_tone: Option<ToneOp> = None;
        let mut undone_stroke = false;
        let mut undone_cfx = false;
        let mut undone_horn_breve = false;
        let mut undone_by: Option<usize> = None;
        let mut undos: Vec<(usize, UndoKind)> = Vec::new();
        let mut locked_raw = false;
        let mut transformed = false;

        // Optional Quick Telex onset expansion: cc->ch, gg->gi, kk->kh, nn->ng, pp->ph, qq->qu, tt->th
        let mut start_idx = 0;
        if self.cfg.quick_telex && raw_chars.len() >= 2 {
            let a = raw_chars[0].to_ascii_lowercase();
            let b = raw_chars[1].to_ascii_lowercase();
            let third_same = raw_chars
                .get(2)
                .is_some_and(|c| c.to_ascii_lowercase() == a);
            if a == b
                && !third_same
                && let Some(second) = quick_telex_second(a)
            {
                letters.push(syllable::Letter {
                    base: a,
                    upper: raw_chars[0].is_ascii_uppercase(),
                    mark: unicode::VowelMark::None,
                    stroked_d: false,
                    from_standalone_w: false,
                });
                letters.push(syllable::Letter {
                    base: second,
                    upper: raw_chars[1].is_ascii_uppercase(),
                    mark: unicode::VowelMark::None,
                    stroked_d: false,
                    from_standalone_w: false,
                });
                start_idx = 2;
                transformed = true;
            }
        }

        for (key_idx, &ch) in raw_chars.iter().enumerate().skip(start_idx) {
            let lower = ch.to_ascii_lowercase();
            let upper = ch.is_ascii_uppercase();
            let is_stroke_trigger =
                (m.marks.stroke_same_key && lower == 'd') || m.is_stroke_key(ch);

            // Vowel-less abbreviations take `đ` in any position (`QĐ`, `HĐND`, `NĐ`).
            // This runs before the raw lock because clusters such as `hd` are not onsets.
            if is_stroke_trigger
                && letters.len() >= 2
                && letters.last().is_some_and(|l| l.base == 'd')
                && !letters.iter().any(|l| l.is_vowel())
            {
                let last = letters.len() - 1;
                if letters[last].stroked_d {
                    letters[last].stroked_d = false;
                    undone_stroke = true;
                    undone_by = Some(key_idx);
                    letters.push(plain_letter(lower, upper));
                    continue;
                } else if !undone_stroke {
                    letters[last].stroked_d = true;
                    transformed = true;
                    continue;
                }
            }

            // Once the word is permanently non-Vietnamese (e.g. `vietn`, `pr`, `datab`)
            // or after an undo that broke Vietnamese structure (`ww`, `ress`, `ddd`),
            // stop applying Telex/VNI transforms and append remaining keys literally.
            if locked_raw {
                letters.push(plain_letter(lower, upper));
                continue;
            }

            // 1. Bracket shortcuts: [ -> ơ, ] -> ư, { -> Ơ, } -> Ư
            if brackets_on && matches!(ch, '[' | ']' | '{' | '}') {
                let (base, is_upper) = match ch {
                    '[' => ('o', false),
                    '{' => ('o', true),
                    ']' => ('u', false),
                    '}' => ('u', true),
                    _ => unreachable!(),
                };
                if let Some(last) = letters.last()
                    && last.base == base
                    && last.mark == unicode::VowelMark::Horn
                    && last.from_standalone_w
                {
                    // `t[s[`: undoing `ơ` would leave the tone without a vowel. In `a[` there is
                    // none on screen.
                    if raw_chars[key_idx - 1] != ch || !self.shows_marks(&raw_chars[..key_idx]) {
                        return RenderResult {
                            undos,
                            ..RenderResult::keys(&typed())
                        };
                    }
                    letters.pop();
                    undone_by = Some(key_idx);
                    locked_raw = true;
                    letters.push(syllable::Letter {
                        base: ch,
                        upper: false,
                        mark: unicode::VowelMark::None,
                        stroked_d: false,
                        from_standalone_w: false,
                    });
                    continue;
                }
                letters.push(syllable::Letter {
                    base,
                    upper: is_upper,
                    mark: unicode::VowelMark::Horn,
                    stroked_d: false,
                    from_standalone_w: true,
                });
                transformed = true;
                continue;
            }

            // 2. Stroke (`d` -> `đ`): Telex `dd` or VNI `9`
            if is_stroke_trigger && !letters.is_empty() && letters[0].base == 'd' {
                if letters[0].stroked_d {
                    // Repeat undoes stroke and appends literal key
                    if !self.shows_marks(&raw_chars[..key_idx]) {
                        return RenderResult {
                            undos,
                            ..RenderResult::keys(&typed())
                        };
                    }
                    letters[0].stroked_d = false;
                    undos.push((key_idx, UndoKind::Mark));
                    undone_stroke = true;
                    undone_by = Some(key_idx);
                    letters.push(plain_letter(lower, upper));
                    if syllable::is_permanently_non_vietnamese(&letters) {
                        locked_raw = true;
                    }
                    continue;
                } else if !undone_stroke {
                    letters[0].stroked_d = true;
                    transformed = true;
                    continue;
                }
            }

            // 3. Circumflex (`a`->`â`, `e`->`ê`, `o`->`ô`): Telex same-key or VNI `6`
            let is_cfx_same = m.is_circumflex_same_key(ch);
            let is_cfx_dedicated = m.is_circumflex_key(ch);
            if is_cfx_same || is_cfx_dedicated {
                // In Vietnamese, `oa`/`oe` + `o` forms the triphthong `oao`/`oeo` (e.g. `ngoáo`,
                // `ngoèo`, `khoèo`), never `ôa`/`ôe`. Don't turn the earlier `o` into `ô`.
                let is_oao_or_oeo_triphthong = is_cfx_same
                    && lower == 'o'
                    && letters.len() >= 2
                    && letters[letters.len() - 2].base == 'o'
                    && letters[letters.len() - 2].mark == unicode::VowelMark::None
                    && matches!(letters[letters.len() - 1].base, 'a' | 'e')
                    && letters[letters.len() - 1].mark == unicode::VowelMark::None;

                let target_idx = if is_oao_or_oeo_triphthong {
                    None
                } else {
                    letters.iter().rposition(|l| {
                        if is_cfx_dedicated {
                            matches!(l.base, 'a' | 'e' | 'o')
                        } else {
                            l.base == lower
                        }
                    })
                };
                if let Some(idx) = target_idx {
                    if letters[idx].mark == unicode::VowelMark::Circumflex {
                        if !self.shows_marks(&raw_chars[..key_idx]) {
                            return RenderResult {
                                undos,
                                ..RenderResult::keys(&typed())
                            };
                        }
                        letters[idx].mark = unicode::VowelMark::None;
                        undone_cfx = true;
                        undos.push((key_idx, UndoKind::Mark));
                        undone_by = Some(key_idx);
                        letters.push(plain_letter(lower, upper));
                        if syllable::is_permanently_non_vietnamese(&letters) {
                            locked_raw = true;
                        }
                        continue;
                    } else if !undone_cfx {
                        letters[idx].mark = unicode::VowelMark::Circumflex;
                        transformed = true;
                        continue;
                    }
                }
            }

            // 4. Horn / Breve (`w` in Telex, `7`/`8` in VNI)
            let is_horn = m.is_horn_key(ch);
            let is_breve = m.is_breve_key(ch);
            if is_horn || is_breve {
                // Undo standalone `w` -> `ư` back to literal `w` (`ww` -> `w`)
                if m.standalone_w_to_u_horn
                    && lower == 'w'
                    && let Some(last) = letters.last()
                    && last.from_standalone_w
                    && last.base == 'u'
                {
                    // `wsw`: undoing `ư` would leave the tone without a vowel.
                    if !raw_chars[key_idx - 1].eq_ignore_ascii_case(&'w')
                        || !self.shows_marks(&raw_chars[..key_idx])
                    {
                        return RenderResult {
                            undos,
                            ..RenderResult::keys(&typed())
                        };
                    }
                    letters.pop();
                    undone_horn_breve = true;
                    undone_by = Some(key_idx);
                    letters.push(plain_letter(lower, upper));
                    locked_raw = true;
                    continue;
                }
                let applied =
                    apply_horn_or_breve(&mut letters, is_horn, is_breve, &mut undone_horn_breve);
                match applied {
                    MarkAction::Applied => {
                        transformed = true;
                        continue;
                    }
                    MarkAction::Undone => {
                        if !self.shows_marks(&raw_chars[..key_idx]) {
                            return RenderResult {
                                undos,
                                ..RenderResult::keys(&typed())
                            };
                        }
                        undos.push((key_idx, UndoKind::Mark));
                        undone_by = Some(key_idx);
                        letters.push(plain_letter(lower, upper));
                        if syllable::is_permanently_non_vietnamese(&letters) {
                            locked_raw = true;
                        }
                        continue;
                    }
                    MarkAction::NoTarget => {
                        // Standalone `w` -> `ư` in Telex
                        if m.standalone_w_to_u_horn && lower == 'w' && !undone_horn_breve {
                            letters.push(syllable::Letter {
                                base: 'u',
                                upper,
                                mark: unicode::VowelMark::Horn,
                                stroked_d: false,
                                from_standalone_w: true,
                            });
                            transformed = true;
                            continue;
                        }
                    }
                }
            }

            // 5. Tone (`s`, `f`, `r`, `x`, `j`, `z` in Telex; `1`..`5`, `0` in VNI)
            if let Some(op) = m.tone_for_key(ch) {
                let has_vowel = letters.iter().any(|l| l.is_vowel());
                let allowed_position =
                    self.cfg.free_tone_placement || letters.last().is_some_and(|l| l.is_vowel());

                if has_vowel && allowed_position {
                    if op == ToneOp::Clear {
                        if word_tone != unicode::Tone::None {
                            word_tone = unicode::Tone::None;
                            transformed = true;
                            continue;
                        }
                        // No tone to clear: fall through and emit literal key
                    } else if let Some(new_tone) = unicode::Tone::from_op(op) {
                        if word_tone == new_tone {
                            // Repeat tone key undoes tone and emits literal key (`ass` -> `as`),
                            // unless no tone is on screen (`main1`): then it is a letter.
                            // `caresss` stays `caress`, like `passs`.
                            let is_tripled = ch.is_ascii_alphabetic()
                                && raw_chars
                                    .get(key_idx + 1)
                                    .is_some_and(|next| next.eq_ignore_ascii_case(&ch));
                            if !is_tripled && !self.shows_marks(&raw_chars[..key_idx]) {
                                return RenderResult {
                                    undos,
                                    ..RenderResult::keys(&typed())
                                };
                            }
                            word_tone = unicode::Tone::None;
                            undone_tone = Some(op);
                            undos.push((key_idx, UndoKind::Tone));
                            undone_by = Some(key_idx);
                            letters.push(plain_letter(lower, upper));
                            if syllable::is_permanently_non_vietnamese(&letters) {
                                locked_raw = true;
                            }
                            continue;
                        } else if undone_tone != Some(op) {
                            word_tone = new_tone;
                            transformed = true;
                            continue;
                        }
                    }
                }
            }

            // 6. Regular character
            letters.push(plain_letter(lower, upper));
            if self.cfg.restore_non_vietnamese && syllable::is_permanently_non_vietnamese(&letters)
            {
                locked_raw = true;
            }
        }

        normalise_uo_horns(&mut letters, raw_chars[0].eq_ignore_ascii_case(&'w'));

        let reading = |complete| {
            if transformed {
                Reading::Vietnamese { complete }
            } else {
                Reading::Plain
            }
        };

        // Check if we only have consonants so far (e.g. `đ` before typing `i`)
        let has_vowel = letters.iter().any(|l| l.is_vowel());
        if !has_vowel {
            // `TTHC` and `pptx` are abbreviations, not `THHC` and `phtx`.
            if start_idx > 0
                && self.cfg.restore_non_vietnamese
                && syllable::is_permanently_non_vietnamese(&letters)
            {
                return RenderResult::keys(&typed());
            }
            let out = render_letters(&letters, None, unicode::Tone::None);
            return RenderResult {
                undos,
                ..RenderResult::new(out, reading(true))
            };
        }

        // Parse and validate Vietnamese syllable
        let parsed = syllable::parse_and_validate(&letters, word_tone);
        if parsed.is_none() && self.cfg.restore_non_vietnamese {
            // Preserve an explicit double-tap undo (e.g. `ww`+`e`->`we`, `ress`+`earch`->`research`,
            // `ass`->`as`, `dddi`->`ddi`, `tieengss`->`tiêngs`) only when no dangling Vietnamese
            // tone/diacritic remains on a broken word (or the prefix before the undone key is valid).
            let has_dangling_vietnamese = word_tone != unicode::Tone::None
                || letters
                    .iter()
                    .any(|l| l.mark != unicode::VowelMark::None || l.stroked_d);
            // `woww`: the first `w` was a letter too, so no `ư` may stay behind.
            if let Some(key_idx) = undone_by
                && raw_chars[key_idx].eq_ignore_ascii_case(&'w')
                && letters.iter().any(|l| l.from_standalone_w)
            {
                return RenderResult::new(without(raw_chars, key_idx), Reading::Plain);
            }
            let valid_prefixed_undo = {
                let prefix = &letters[..letters.len().saturating_sub(1)];
                !prefix.is_empty() && syllable::parse_and_validate(prefix, word_tone).is_some()
            };
            if undone_by.is_none() || (has_dangling_vietnamese && !valid_prefixed_undo) {
                return RenderResult {
                    undos,
                    ..RenderResult::keys(&typed())
                };
            }
        }

        let complete = undone_by.is_some() || syllable::is_complete_syllable(&letters, word_tone);

        let tone_idx = if word_tone != unicode::Tone::None {
            if let Some(p) = parsed {
                Some(syllable::choose_tone_index(
                    &letters,
                    p,
                    self.cfg.tone_style,
                ))
            } else {
                letters.iter().rposition(|l| l.is_vowel())
            }
        } else {
            None
        };

        let out = render_letters(&letters, tone_idx, word_tone);
        RenderResult {
            undos,
            ..RenderResult::new(out, reading(complete))
        }
    }

    fn match_macro(&self) -> Option<Expansion> {
        // Esc asked for the keys as they are.
        if self.reading == Reading::Restored
            || self.in_joined_token
            || !self.cfg.macros_enabled
            || self.cfg.macros.is_empty()
        {
            return None;
        }
        for rule in &self.cfg.macros {
            if *rule.trigger == *self.rendered || *rule.trigger == *self.raw {
                return Some(parse_expansion(&rule.expansion));
            }
        }
        None
    }
}

/// Whether `token` can be the amount in `200k/tháng`, `8h/ngày` or `1.000.000.000/tháng`, whatever
/// the unit. Years (`2024/`), dates (`2024/09/`) and addresses (`192.168.1.1/`, `127.0.0.1:8080/`)
/// are none.
fn is_amount(token: &str) -> bool {
    if token.chars().count() >= MAX_AMOUNT_KEYS || !token.starts_with(|c: char| c.is_ascii_digit())
    {
        return false;
    }
    let unit_at = token
        .find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ','))
        .unwrap_or(token.len());
    let (number, unit) = token.split_at(unit_at);
    if unit.contains(['/', '\\', '@', '_', ':', '.']) {
        return false;
    }
    let groups: Vec<&str> = number.split(['.', ',']).collect();
    match groups[..] {
        [year] => !(unit.is_empty() && year.len() == 4 && matches!(&year[..2], "19" | "20")),
        [_, decimals] => !decimals.is_empty(),
        _ => {
            let is_address_part =
                |part: &&str| !part.starts_with('0') && part.parse::<u16>().is_ok_and(|n| n < 256);
            groups[1..].iter().all(|group| group.len() == 3)
                && !(groups.len() == 4 && groups.iter().all(is_address_part))
        }
    }
}

/// Whether two words differ in nothing but their tone.
fn has_same_letters(a: &str, b: &str) -> bool {
    let letters = |text: &str| -> Vec<_> {
        text.chars()
            .map(|c| {
                let letter = unicode::decompose(c);
                (
                    letter.map_or(c, |d| d.base),
                    letter.map(|d| (d.mark, d.stroked_d, d.upper)),
                )
            })
            .collect()
    };
    letters(a) == letters(b)
}

/// A letter with a circumflex, horn or breve, or `đ`.
fn is_marked_letter(ch: char) -> bool {
    unicode::decompose(ch).is_some_and(|d| d.stroked_d || d.mark != unicode::VowelMark::None)
}

struct RenderResult {
    text: String,
    reading: Reading,
    /// The raw keys that undid a tone or mark, in the order they were typed.
    undos: Vec<(usize, UndoKind)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UndoKind {
    Tone,
    Mark,
}

/// What a repeated key that undid something was meant as.
enum UndoReading {
    /// The undo stands, and the rest of the word is read as usual.
    Undo,
    /// The undo stands, and the other keys were letters as well: show them without the extra one.
    Word,
    /// The word is spelled with two letters: show every key.
    Spelling,
}

impl RenderResult {
    fn new(text: String, reading: Reading) -> Self {
        Self {
            text,
            reading,
            undos: Vec::new(),
        }
    }

    /// The keys make no Vietnamese word.
    fn keys(typed: &str) -> Self {
        Self::new(String::from(typed), Reading::Keys { slipped: false })
    }

    fn is_keys(&self) -> bool {
        matches!(self.reading, Reading::Keys { .. })
    }
}

/// Reconcile the two horns of the `uo` nucleus once the whole word is known.
///
/// - `ư` + plain `o` followed by anything is always `ươ` (`nuwoc` -> `nươc`).
/// - Open `ươ` is not a Vietnamese rime; it is the medial glide `uơ` (`huow` -> `huơ`,
///   `thuowr` -> `thuở`, `khuow` -> `khuơ`).
fn normalise_uo_horns(letters: &mut [syllable::Letter], starts_with_w: bool) {
    let n = letters.len();
    let Some(u) = (0..n.saturating_sub(1)).find(|&i| {
        letters[i].base == 'u'
            && letters[i].mark == unicode::VowelMark::Horn
            && letters[i + 1].base == 'o'
    }) else {
        return;
    };
    let is_open = u + 2 == n;
    match letters[u + 1].mark {
        // `w` typed alone at the start (`won`) is far more likely English than `ươn`.
        unicode::VowelMark::None if !is_open && !(u == 0 && starts_with_w) => {
            letters[u + 1].mark = unicode::VowelMark::Horn;
        }
        unicode::VowelMark::Horn if is_open && !letters[u].from_standalone_w => {
            let glide_onset = ["", "h", "kh", "th"].iter().any(|onset| {
                onset.len() == u && onset.chars().zip(letters.iter()).all(|(c, l)| c == l.base)
            });
            if glide_onset {
                letters[u].mark = unicode::VowelMark::None;
            }
        }
        _ => {}
    }
}

/// Whether the repeated key at `idx`, which more letters follow, only undid a mark. `mess|age` and
/// `ress|earch` look alike, so only knowing the words tells them apart.
fn is_undo_mid_word(raw: &[char], idx: usize) -> bool {
    idx > 0
        && raw[idx - 1].eq_ignore_ascii_case(&raw[idx])
        && !english::is_doubled(&raw.iter().collect::<String>(), idx)
}

/// `keys` as text, except the one at `idx`.
fn without(keys: &[char], idx: usize) -> String {
    keys[..idx].iter().chain(&keys[idx + 1..]).collect()
}

fn plain_letter(base: char, upper: bool) -> syllable::Letter {
    syllable::Letter {
        base,
        upper,
        mark: unicode::VowelMark::None,
        stroked_d: false,
        from_standalone_w: false,
    }
}

fn quick_telex_second(first: char) -> Option<char> {
    match first {
        'c' => Some('h'),
        'g' => Some('i'),
        'k' => Some('h'),
        'n' => Some('g'),
        'p' => Some('h'),
        'q' => Some('u'),
        't' => Some('h'),
        _ => None,
    }
}

enum MarkAction {
    Applied,
    Undone,
    NoTarget,
}

fn apply_horn_or_breve(
    letters: &mut [syllable::Letter],
    is_horn: bool,
    is_breve: bool,
    undone: &mut bool,
) -> MarkAction {
    // Helper: is `letters[i]` the `u` inside a `qu` onset?
    let is_qu_u = |idx: usize, ls: &[syllable::Letter]| -> bool {
        idx == 1 && ls[0].base == 'q' && ls[1].base == 'u'
    };

    // 1. Vowel pairs whose first `u` takes the horn (never the glide of `qu`).
    if is_horn {
        for i in 0..letters.len().saturating_sub(1) {
            if letters[i].base != 'u' || letters[i].from_standalone_w || is_qu_u(i, letters) {
                continue;
            }
            let is_last_pair = i + 2 == letters.len();
            match letters[i + 1].base {
                // `uo` -> `ươ`. One key marks both vowels (`uow`); typing the horn on each
                // vowel in turn (`uwow`) completes the pair rather than undoing it.
                'o' => {
                    if letters[i].mark == unicode::VowelMark::Horn
                        && letters[i + 1].mark == unicode::VowelMark::Horn
                    {
                        letters[i].mark = unicode::VowelMark::None;
                        letters[i + 1].mark = unicode::VowelMark::None;
                        *undone = true;
                        return MarkAction::Undone;
                    } else if !*undone {
                        letters[i].mark = unicode::VowelMark::Horn;
                        letters[i + 1].mark = unicode::VowelMark::Horn;
                        return MarkAction::Applied;
                    }
                }
                // Open `uu` -> `ưu` (`luuw`) and `ua` -> `ưa` (`muaw`). `uă` needs a coda.
                'u' | 'a' if is_last_pair && letters[i + 1].mark == unicode::VowelMark::None => {
                    if letters[i].mark == unicode::VowelMark::Horn {
                        letters[i].mark = unicode::VowelMark::None;
                        *undone = true;
                        return MarkAction::Undone;
                    } else if !*undone {
                        letters[i].mark = unicode::VowelMark::Horn;
                        return MarkAction::Applied;
                    }
                }
                _ => {}
            }
        }
    }

    // 2. Single vowel: search backwards for eligible `a` (breve) or `o`/`u` (horn)
    for i in (0..letters.len()).rev() {
        let base = letters[i].base;
        if is_breve && base == 'a' {
            if letters[i].mark == unicode::VowelMark::Breve {
                letters[i].mark = unicode::VowelMark::None;
                *undone = true;
                return MarkAction::Undone;
            } else if !*undone {
                letters[i].mark = unicode::VowelMark::Breve;
                return MarkAction::Applied;
            }
        }
        if is_horn
            && (base == 'o'
                || (base == 'u' && !letters[i].from_standalone_w && !is_qu_u(i, letters)))
        {
            if letters[i].mark == unicode::VowelMark::Horn {
                letters[i].mark = unicode::VowelMark::None;
                *undone = true;
                return MarkAction::Undone;
            } else if !*undone {
                letters[i].mark = unicode::VowelMark::Horn;
                return MarkAction::Applied;
            }
        }
    }

    MarkAction::NoTarget
}

fn render_letters(
    letters: &[syllable::Letter],
    tone_idx: Option<usize>,
    word_tone: unicode::Tone,
) -> String {
    let mut out = String::with_capacity(letters.len() * 2);
    for (i, l) in letters.iter().enumerate() {
        if l.base == 'd' && l.stroked_d {
            out.push(unicode::compose_d(true, l.upper));
        } else if l.is_vowel() {
            let tone = if tone_idx == Some(i) {
                word_tone
            } else {
                unicode::Tone::None
            };
            out.push(unicode::compose_vowel(l.base, l.mark, tone, l.upper));
        } else if l.upper {
            out.push(l.base.to_ascii_uppercase());
        } else {
            out.push(l.base);
        }
    }
    out
}

fn capitalise_first(s: &str) -> String {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(s.len());
    for c in first.to_uppercase() {
        out.push(c);
    }
    out.push_str(chars.as_str());
    out
}

/// Compute minimal tail replacement from `old_screen` to `new_screen`.
pub fn diff_edit(old_screen: &str, new_screen: &str) -> Edit {
    let mut prefix_bytes = 0;
    for (a, b) in old_screen.chars().zip(new_screen.chars()) {
        if a == b {
            prefix_bytes += a.len_utf8();
        } else {
            break;
        }
    }
    Edit {
        old: SmolStr::new(&old_screen[prefix_bytes..]),
        new: SmolStr::new(&new_screen[prefix_bytes..]),
    }
}
