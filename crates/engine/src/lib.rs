//! vkey's typing engine: keys in, edits out.
//!
//! The engine keeps the raw keys of the current word and renders the whole
//! word again on every key, so free tone placement, restore and undo need no
//! special state. It has no OS calls, no I/O and no clocks.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod method;
mod syllable;

use alloc::string::String;
use alloc::vec::Vec;
use zeroize::Zeroize;

pub use method::{Method, MethodKind, Op};
pub use syllable::ToneStyle;

use method::lower;
use syllable::{
    complete_valid, compose, decompose, has_mark, is_vowel, prefix_valid, split, strip,
    tone_position,
};

/// Most keys kept for one word. Reaching it commits the word.
pub const MAX_KEYS: usize = 64;

/// The six Vietnamese tones (`None` is the level tone, ngang).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tone {
    #[default]
    None,
    /// sắc
    Acute,
    /// huyền
    Grave,
    /// hỏi
    Hook,
    /// ngã
    Tilde,
    /// nặng
    Dot,
}

/// Engine settings. Built by the adapter from the user's config.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EngineConfig {
    pub method: MethodKind,
    pub tone_style: ToneStyle,
    /// At a word boundary, put back the typed keys if the word is not valid Vietnamese.
    pub restore_invalid: bool,
}

impl Default for EngineConfig {
    fn default() -> Self {
        EngineConfig {
            method: MethodKind::Telex,
            tone_style: ToneStyle::Old,
            restore_invalid: true,
        }
    }
}

/// A key event, already translated to characters by the adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A typed character. The engine decides whether it belongs to the word
    /// or ends it (space, punctuation, and digits outside VNI end a word).
    Char(char),
    Backspace,
    Escape,
    /// Arrows, Home/End, Return, Tab, mouse clicks: the word ends as it is.
    Nav,
}

/// The changed tail of the word: `old` is on screen and `new` replaces it.
/// Adapters count `old` in their own unit (UTF-16 code units for IMK and TSF,
/// grapheme clusters for a backspace-based fallback).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edit {
    pub old: String,
    pub new: String,
}

/// What the adapter should do with a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Not ours: let the app have the key.
    PassThrough,
    /// The word on screen changes. Marked-text adapters show `Engine::preview`.
    Update(Edit),
    /// The word is finished. `text` is its final form; `edit` turns what is
    /// on screen into `text`. If `pass_key`, the app should still get the key.
    Commit {
        text: String,
        edit: Edit,
        pass_key: bool,
    },
}

#[derive(Clone, Copy, Debug)]
struct Letter {
    ch: char,
    upper: bool,
    /// Typed as a lone Telex `w`.
    from_w: bool,
}

#[derive(Default)]
struct Word {
    letters: Vec<Letter>,
    tone: Tone,
    /// A repeated key cancelled a mark or tone (`uss` → `us`) while the word
    /// looked Vietnamese: from here on the word is literal letters, shown as
    /// they are even if they are not Vietnamese.
    undone: bool,
    /// The word looked Vietnamese before the key being applied.
    valid_before: bool,
    /// The key that undid a mark or tone, and whether it was a tone key.
    undo_key: Option<char>,
    undo_was_tone: bool,
    /// The first key typed after the undo.
    after_undo: Option<char>,
}

impl Word {
    fn lowered(&self) -> Vec<char> {
        self.letters.iter().map(|l| l.ch).collect()
    }

    /// A repeated key cancels its own mark or tone and stays as a letter.
    fn undo(&mut self, k: char, upper: bool) {
        self.undone |= self.valid_before;
        if self.undone && self.undo_key.is_none() {
            self.undo_key = Some(k);
        }
        self.push(k, upper);
    }

    /// After an undo, whether the letters look like an English word rather
    /// than a deliberate undo: more letters followed (`office`, `coffee`,
    /// but not `bosss`, where the extra `s` makes up for the undo), or a
    /// repeated tone key ended a word that starts with a consonant and has
    /// no Vietnamese marks left (`pass`, `less`; `uss` stays `us`).
    fn looks_english(&self) -> bool {
        if !self.undone {
            return false;
        }
        match self.after_undo {
            Some(c) => Some(c) != self.undo_key,
            None => {
                self.undo_was_tone
                    && self.letters.first().is_some_and(|l| !is_vowel(l.ch))
                    && self.letters.iter().all(|l| l.ch.is_ascii())
            }
        }
    }

    /// `ươ` with nothing after it is spelled `uơ` (thuở, huơ); the horn on
    /// the `u` comes back as soon as a final consonant follows (tương).
    fn settle(&mut self) {
        if self.undone {
            return;
        }
        let lowered = self.lowered();
        let p = split(&lowered);
        if p.nucleus_end == lowered.len()
            && lowered[p.onset_end..p.nucleus_end] == ['ư', 'ơ']
            && !self.letters[p.onset_end].from_w
        {
            self.letters[p.onset_end].ch = 'u';
        }
    }

    fn push(&mut self, ch: char, upper: bool) {
        self.letters.push(Letter {
            ch,
            upper,
            from_w: false,
        });
    }

    /// Range of the vowel nucleus, excluding the glide in `qu` and `gi`.
    fn nucleus(&self) -> (usize, usize) {
        let p = split(&self.lowered());
        (p.onset_end, p.nucleus_end)
    }

    fn apply(&mut self, key: char, method: &Method) {
        let k = lower(key);
        let upper = key != k;
        if self.undone {
            if self.after_undo.is_none() {
                self.after_undo = Some(k);
            }
            self.push(k, upper);
            return;
        }
        self.valid_before = prefix_valid(&self.lowered(), self.tone);
        if let Some(op) = method.op(k) {
            if self.apply_op(op, k, upper, method) {
                return;
            }
        }
        self.push(k, upper);
    }

    /// Applies `op`; returns false if it does not apply (the key is then a letter).
    fn apply_op(&mut self, op: Op, k: char, upper: bool, method: &Method) -> bool {
        match op {
            Op::Tone(t) => {
                if !self.letters.iter().any(|l| is_vowel(l.ch)) {
                    return false;
                }
                if t == Tone::None {
                    if self.tone == Tone::None {
                        return false;
                    }
                    self.tone = Tone::None;
                } else if self.tone == t {
                    self.tone = Tone::None;
                    self.undo(k, upper);
                    self.undo_was_tone = self.undo_key == Some(k);
                } else {
                    self.tone = t;
                }
                true
            }
            Op::Circumflex(target) => {
                let (s, e) = self.nucleus();
                let hit = (s..e).rev().find(|&i| {
                    let b = strip(self.letters[i].ch);
                    match target {
                        Some(t) => b == t,
                        None => matches!(b, 'a' | 'e' | 'o'),
                    }
                });
                let Some(i) = hit else { return false };
                let c = self.letters[i].ch;
                if matches!(c, 'â' | 'ê' | 'ô') {
                    self.letters[i].ch = strip(c);
                    self.undo(k, upper);
                } else {
                    self.letters[i].ch = match strip(c) {
                        'a' => 'â',
                        'e' => 'ê',
                        _ => 'ô',
                    };
                }
                true
            }
            Op::Mark { horn, breve } => self.apply_mark(horn, breve, k, upper, method),
            Op::Stroke => match self.letters.first().map(|l| l.ch) {
                Some('d') => {
                    self.letters[0].ch = 'đ';
                    true
                }
                Some('đ') => {
                    self.letters[0].ch = 'd';
                    self.undo(k, upper);
                    true
                }
                _ => false,
            },
            Op::Insert { ch, upper } => {
                self.push(ch, upper);
                true
            }
        }
    }

    fn apply_mark(
        &mut self,
        horn: bool,
        breve: bool,
        k: char,
        upper: bool,
        method: &Method,
    ) -> bool {
        // A second lone `w` turns the `ư` it made back into `w`.
        if method.w_alone && horn && breve {
            if let Some(last) = self.letters.last_mut() {
                if last.from_w && last.ch == 'ư' {
                    self.undone |= self.valid_before;
                    *last = Letter {
                        ch: k,
                        upper: last.upper,
                        from_w: false,
                    };
                    return true;
                }
            }
        }

        let (s, e) = self.nucleus();
        let n = &self.letters[s..e];

        if horn {
            // ươ: both letters take the horn.
            if let Some(i) = (0..n.len().saturating_sub(1))
                .find(|&i| strip(n[i].ch) == 'u' && strip(n[i + 1].ch) == 'o')
            {
                let (u, o) = (s + i, s + i + 1);
                if self.letters[u].ch == 'ư' && self.letters[o].ch == 'ơ' {
                    self.letters[u].ch = 'u';
                    self.letters[o].ch = 'o';
                    self.undo(k, upper);
                } else {
                    self.letters[u].ch = 'ư';
                    self.letters[o].ch = 'ơ';
                }
                return true;
            }
        }

        // ưa, ưi, ưu: the leading u takes the horn.
        let target = if horn
            && n.len() >= 2
            && strip(n[0].ch) == 'u'
            && matches!(strip(n[1].ch), 'a' | 'i' | 'u')
        {
            Some(s)
        } else {
            (s..e).rev().find(|&i| {
                let b = strip(self.letters[i].ch);
                (horn && matches!(b, 'o' | 'u')) || (breve && b == 'a')
            })
        };

        if let Some(i) = target {
            let c = self.letters[i].ch;
            if matches!(c, 'ă' | 'ơ' | 'ư') {
                self.letters[i].ch = strip(c);
                self.undo(k, upper);
            } else {
                self.letters[i].ch = match strip(c) {
                    'a' => 'ă',
                    'o' => 'ơ',
                    _ => 'ư',
                };
            }
            return true;
        }

        if method.w_alone && horn && breve {
            self.letters.push(Letter {
                ch: 'ư',
                upper,
                from_w: true,
            });
            return true;
        }
        false
    }

    fn render(&self, style: ToneStyle) -> String {
        let lowered = self.lowered();
        let pos = if self.tone == Tone::None {
            None
        } else {
            tone_position(&lowered, style)
        };
        let mut out = String::with_capacity(self.letters.len() * 3);
        for (i, l) in self.letters.iter().enumerate() {
            let c = if Some(i) == pos {
                compose(l.ch, self.tone)
            } else {
                l.ch
            };
            if l.upper {
                out.extend(c.to_uppercase());
            } else {
                out.push(c);
            }
        }
        out
    }
}

impl Drop for Word {
    fn drop(&mut self) {
        for l in self.letters.iter_mut() {
            l.ch.zeroize();
        }
    }
}

/// The typing engine for one input session.
pub struct Engine {
    cfg: EngineConfig,
    method: Method,
    keys: Vec<char>,
    shown: String,
    /// After a Backspace re-derives the keys, the text that was kept. What the
    /// user "typed" is then `kept` plus the keys from `typed_from` on, so Esc
    /// and restore never show the re-derived keys.
    kept: String,
    typed_from: usize,
    /// Esc pressed, or a non-Vietnamese word is being deleted: no more transforms.
    raw_locked: bool,
}

impl Engine {
    pub fn new(cfg: EngineConfig) -> Self {
        Engine {
            cfg,
            method: Method::builtin(cfg.method),
            keys: Vec::with_capacity(MAX_KEYS),
            shown: String::new(),
            kept: String::new(),
            typed_from: 0,
            raw_locked: false,
        }
    }

    pub fn config(&self) -> EngineConfig {
        self.cfg
    }

    /// Changes settings. A word in progress is dropped, so commit it first.
    pub fn set_config(&mut self, cfg: EngineConfig) {
        self.reset();
        self.cfg = cfg;
        self.method = Method::builtin(cfg.method);
    }

    /// The word as it is currently shown.
    pub fn preview(&self) -> &str {
        &self.shown
    }

    /// Whether a word is in progress.
    pub fn is_composing(&self) -> bool {
        !self.keys.is_empty()
    }

    pub fn process(&mut self, key: Key) -> Outcome {
        match key {
            Key::Char(c) => self.on_char(c),
            Key::Backspace => self.on_backspace(),
            Key::Escape => self.on_escape(),
            Key::Nav => self.end_word(true),
        }
    }

    /// Ends the word (word boundary, focus loss). Returns its final text.
    pub fn commit(&mut self) -> Option<String> {
        if self.keys.is_empty() {
            return None;
        }
        Some(self.finish())
    }

    /// Drops the current word without committing it.
    pub fn reset(&mut self) {
        self.keys.zeroize();
        self.keys.clear();
        self.shown.zeroize();
        self.kept.zeroize();
        self.typed_from = 0;
        self.raw_locked = false;
    }

    fn on_char(&mut self, c: char) -> Outcome {
        if !self.method.is_word_key(c) {
            return self.end_word(true);
        }
        self.keys.push(c);
        if self.keys.len() >= MAX_KEYS {
            return self.end_word(false);
        }
        self.update()
    }

    fn on_backspace(&mut self) -> Outcome {
        if self.keys.is_empty() {
            return Outcome::PassThrough;
        }
        let raw = self.raw();
        if self.shown == raw && self.keys.len() > self.typed_from {
            // Shown as typed (not Vietnamese, or Esc): keep it that way while deleting.
            if !self.raw_locked && self.rendered() != raw {
                self.raw_locked = true;
            }
            self.keys.pop();
            return self.update();
        }
        // Delete the last rendered character, then find keys that render the rest.
        let mut target = self.shown.clone();
        target.pop();
        match self.encode(&target) {
            Some(keys) => {
                self.keys.zeroize();
                self.keys = keys;
                self.typed_from = self.keys.len();
                self.kept.zeroize();
                self.kept = target;
                self.raw_locked = false;
                self.update()
            }
            None => {
                // No key sequence reproduces it: commit what remains as plain text.
                let edit = diff(&self.shown, &target);
                self.reset();
                Outcome::Commit {
                    text: target,
                    edit,
                    pass_key: false,
                }
            }
        }
    }

    fn on_escape(&mut self) -> Outcome {
        if self.keys.is_empty() {
            return Outcome::PassThrough;
        }
        if self.shown == self.raw() {
            return self.end_word(true);
        }
        self.raw_locked = true;
        self.update()
    }

    fn end_word(&mut self, pass_key: bool) -> Outcome {
        if self.keys.is_empty() {
            return Outcome::PassThrough;
        }
        let old = self.shown.clone();
        let text = self.finish();
        let edit = diff(&old, &text);
        Outcome::Commit {
            text,
            edit,
            pass_key,
        }
    }

    fn finish(&mut self) -> String {
        let shown = self.shown.clone();
        let raw = self.raw();
        // An undo by repeat is deliberate: keep what it shows.
        let restore =
            self.cfg.restore_invalid && !self.raw_locked && shown != raw && !self.complete() && {
                let w = self.word();
                !w.undone || w.looks_english()
            };
        let text = if restore { raw } else { shown };
        self.reset();
        text
    }

    fn update(&mut self) -> Outcome {
        let new = self.display();
        let edit = diff(&self.shown, &new);
        self.shown.zeroize();
        self.shown = new;
        Outcome::Update(edit)
    }

    /// What the user typed for this word (see `kept`).
    fn raw(&self) -> String {
        let mut s = self.kept.clone();
        s.extend(&self.keys[self.typed_from..]);
        s
    }

    fn word(&self) -> Word {
        let mut w = Word::default();
        for &k in &self.keys {
            w.apply(k, &self.method);
        }
        w.settle();
        w
    }

    fn rendered(&self) -> String {
        self.word().render(self.cfg.tone_style)
    }

    fn display(&self) -> String {
        if self.raw_locked {
            return self.raw();
        }
        let w = self.word();
        if w.undone || prefix_valid(&w.lowered(), w.tone) {
            w.render(self.cfg.tone_style)
        } else {
            self.raw()
        }
    }

    fn complete(&self) -> bool {
        let w = self.word();
        complete_valid(&w.lowered(), w.tone)
    }

    /// Keys that render exactly `target` with the current method, if any.
    fn encode(&self, target: &str) -> Option<Vec<char>> {
        let keys = encode(target, self.method.kind)?;
        let mut w = Word::default();
        for &k in &keys {
            w.apply(k, &self.method);
        }
        w.settle();
        (w.render(self.cfg.tone_style) == target && prefix_valid(&w.lowered(), w.tone))
            .then_some(keys)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.reset();
    }
}

/// The smallest edit from `old` to `new`, by common leading characters.
fn diff(old: &str, new: &str) -> Edit {
    let common: usize = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    Edit {
        old: String::from(&old[common..]),
        new: String::from(&new[common..]),
    }
}

/// Inverse encoder: keystrokes for a Vietnamese word in the given method.
/// Returns `None` for characters that are not Vietnamese letters.
pub fn encode(word: &str, method: MethodKind) -> Option<Vec<char>> {
    let telex = method != MethodKind::Vni;
    let mut keys = Vec::with_capacity(word.len() * 2);
    let mut tone = Tone::None;
    for c in word.chars() {
        let lc = lower(c);
        let upper = c != lc;
        let (base, t) = decompose(lc);
        if t != Tone::None {
            if tone != Tone::None {
                return None;
            }
            tone = t;
        }
        let plain = strip(base);
        if !(plain.is_ascii_lowercase()) {
            return None;
        }
        keys.push(if upper {
            plain.to_ascii_uppercase()
        } else {
            plain
        });
        if has_mark(base) || base == 'đ' {
            let m = match (base, telex) {
                ('â', true) => 'a',
                ('ê', true) => 'e',
                ('ô', true) => 'o',
                ('đ', true) => 'd',
                ('ă' | 'ơ' | 'ư', true) => 'w',
                ('â' | 'ê' | 'ô', false) => '6',
                ('ơ' | 'ư', false) => '7',
                ('ă', false) => '8',
                ('đ', false) => '9',
                _ => return None,
            };
            keys.push(m);
        }
    }
    if tone != Tone::None {
        keys.push(match (tone, telex) {
            (Tone::Acute, true) => 's',
            (Tone::Grave, true) => 'f',
            (Tone::Hook, true) => 'r',
            (Tone::Tilde, true) => 'x',
            (Tone::Dot, true) => 'j',
            (Tone::Acute, false) => '1',
            (Tone::Grave, false) => '2',
            (Tone::Hook, false) => '3',
            (Tone::Tilde, false) => '4',
            (Tone::Dot, false) => '5',
            (Tone::None, _) => unreachable!(),
        });
    }
    Some(keys)
}
