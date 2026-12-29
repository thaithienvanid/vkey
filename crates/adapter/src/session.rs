//! One typing session: what happens between a key press and the edit a front end applies.
//!
//! Every front end (macOS, Windows, IBus, Fcitx5) translates its system's key events into
//! [`KeyInput`], asks a [`TypingSession`] what to do, and carries out the [`SessionAction`].

use crate::{GlobalState, ModifierTapDetector, Modifiers, apply_commit_edit, resolve_expansion};
use std::sync::Arc;
use vkey_config::{AppsConfig, InputMode};
use vkey_engine::{Engine, Flush, Key, Outcome};

/// A key press, described independently of the operating system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyInput {
    /// What the key means to the engine. `Key::Nav` stands for every key that acts on the document
    /// without typing Vietnamese (arrows, function keys, keypad); `None` for keys that have nothing
    /// to do with text (volume, Caps Lock).
    pub key: Option<Key>,
    /// The letter on the key, used only to recognise the toggle shortcuts.
    pub letter: Option<char>,
    pub mods: Modifiers,
    /// The key is an application shortcut such as Ctrl+C, not text.
    pub is_shortcut: bool,
    /// The key starts a sequence that the system must finish itself, with this many further keys:
    /// a dead key such as `´`, or Compose.
    pub sequence_keys: u8,
    /// The key is being held down and repeats. Linux does not tell.
    pub is_repeat: bool,
}

impl KeyInput {
    pub fn new(key: Option<Key>, letter: Option<char>, mods: Modifiers) -> Self {
        Self {
            key,
            letter,
            mods,
            is_shortcut: mods.has_app_shortcut(),
            sequence_keys: 0,
            is_repeat: false,
        }
    }
}

/// A change to the document that finishes or updates text at the caret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextEdit {
    /// Put `text` in the place of the composition, if any, as finished text. The word may still go
    /// on: see [`TextField::shows_composition`].
    Commit(String),
    /// Replace `old`, which must sit directly before the caret, with `new`.
    Replace { old: String, new: String },
}

/// What the front end has to do for a key. A key is consumed unless `pass_key` says otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionAction {
    PassThrough,
    /// Do nothing, and keep the key from the application.
    Consume,
    /// Show `text` as the composition; empty text removes it.
    Compose {
        text: String,
        underline: bool,
    },
    Edit {
        edit: TextEdit,
        pass_key: bool,
    },
    /// The mode changed, after applying `pending` to finish the word being typed.
    Toggled {
        pending: Option<TextEdit>,
        is_vi: bool,
    },
}

/// What a front end knows about the text field, for editing words in place. Text that VKey did not
/// type must never be overwritten, so a field that cannot answer has to say no.
pub trait TextField {
    /// A word starts at the caret. Can it be edited in place?
    fn begin_word(&mut self) -> bool;

    /// The word being typed is composed. Does the field show that it can be edited in place after
    /// all? If so, it is finished as text and continues in place.
    fn shows_composition(&self) -> bool {
        false
    }

    /// The word at the caret now reads `word`.
    fn word_is_now(&mut self, _word: &str) {}

    /// Is the caret still at the end of the word? Front ends that check this while applying the
    /// edit keep the default.
    fn caret_is_at_word(&self) -> bool {
        true
    }

    /// Is text selected at the caret, such as an inline completion that Backspace would delete?
    /// Asked only when Backspace is pressed.
    fn has_selection(&self) -> bool {
        false
    }

    /// Backspace was pressed. Will it delete `separator`, with `word` directly before it, so that
    /// typing can continue there?
    fn resume_word(&mut self, _word: &str, _separator: char) -> bool {
        false
    }
}

/// Chooses, from the user's rules, whether an application gets in-place editing.
pub type InPlaceRule = fn(&AppsConfig, &str) -> bool;

/// The character `key` types, if it is one that applications only ever insert. Enter, Tab and
/// symbols that open a menu (`/`, `@`) must reach the application as keys.
fn plain_separator(key: Key) -> Option<char> {
    match key {
        Key::Char(ch) | Key::Boundary(ch) => {
            matches!(ch, ' ' | '.' | ',' | ';' | ':' | '!' | '?').then_some(ch)
        }
        _ => None,
    }
}

pub struct TypingSession<F: TextField> {
    global: Arc<GlobalState>,
    engine: Engine,
    config_gen: u64,
    app_id: String,
    prefers_english: bool,
    /// The next keys belong to a sequence of the system, see [`KeyInput::sequence_keys`].
    system_keys: u8,
    mode: InputMode,
    /// The mode that a rule sets for this application, as last applied.
    ruled_mode: Option<InputMode>,
    in_place_rule: InPlaceRule,
    /// In-place editing is configured for this application.
    wants_in_place: bool,
    /// The current word is edited in place; decided when it starts.
    in_place: bool,
    /// Password fields and the like: keys go straight to the application.
    blocked: bool,
    hotkey: ModifierTapDetector,
    composing_tracked: bool,
    pub field: F,
}

impl<F: TextField> Drop for TypingSession<F> {
    fn drop(&mut self) {
        self.global
            .update_composing(&mut self.composing_tracked, false);
    }
}

impl<F: TextField> TypingSession<F> {
    pub fn new(global: Arc<GlobalState>, field: F, in_place_rule: InPlaceRule) -> Self {
        Self {
            engine: Engine::new(global.engine_config()),
            config_gen: global.generation(),
            app_id: String::new(),
            prefers_english: false,
            system_keys: 0,
            mode: global.global_mode(),
            ruled_mode: None,
            wants_in_place: in_place_rule(&global.snapshot().apps, ""),
            in_place_rule,
            in_place: false,
            blocked: false,
            hotkey: ModifierTapDetector::default(),
            composing_tracked: false,
            field,
            global,
        }
    }

    pub fn mode(&self) -> InputMode {
        self.mode
    }

    pub fn is_vi(&self) -> bool {
        self.mode == InputMode::Vietnamese
    }

    pub fn is_composing(&self) -> bool {
        self.engine.is_composing()
    }

    pub fn app_id(&self) -> &str {
        &self.app_id
    }

    /// Whether in-place editing is configured for this application. The field may still refuse it.
    pub fn wants_in_place(&self) -> bool {
        self.wants_in_place
    }

    /// Whether the word being typed is edited in place.
    pub fn is_in_place(&self) -> bool {
        self.in_place
    }

    /// The word being typed, as it reads on screen.
    pub fn word(&self) -> &str {
        self.engine.preview()
    }

    /// The front end composes the current word after all, instead of editing it in place.
    pub fn compose_word(&mut self) {
        self.in_place = false;
    }

    /// The word being edited in place, as it should stand directly before the caret.
    pub fn word_in_place(&self) -> Option<&str> {
        (self.in_place && self.is_composing()).then(|| self.engine.preview())
    }

    /// The word and separator that Backspace could reopen, if they still stand before the caret.
    pub fn resumable_text(&self) -> Option<String> {
        let (word, separator) = self.engine.resumable().filter(|_| self.in_place)?;
        Some(format!("{word}{separator}"))
    }

    /// Keys have nothing to do with VKey here: English mode, excluded application, blocked field.
    pub fn is_off(&self) -> bool {
        !self.is_vi() || self.blocked || self.is_excluded()
    }

    fn is_excluded(&self) -> bool {
        self.global.snapshot().apps.is_excluded(&self.app_id)
    }

    /// Focus moved to `app_id`. `prefers_english` marks applications the front end recognises as
    /// terminals, code editors or games.
    pub fn activate(&mut self, app_id: &str, prefers_english: bool) {
        self.global.touch_activity();
        self.reset();
        self.app_id = app_id.to_string();
        self.prefers_english = prefers_english;
        self.blocked = false;
        self.sync_config();
        self.ruled_mode = self.rule_for_mode();
        self.mode = self.global.mode_for_app(app_id, prefers_english);
        self.wants_in_place = (self.in_place_rule)(&self.global.snapshot().apps, app_id);
    }

    /// The mode that the settings fix for this application, if they do.
    fn rule_for_mode(&self) -> Option<InputMode> {
        let apps = &self.global.snapshot().apps;
        if apps.is_excluded(&self.app_id) {
            Some(InputMode::English)
        } else {
            apps.pinned_mode(&self.app_id)
        }
    }

    /// Forget the current word, and the start of a sequence of the system, leaving the document as
    /// it is.
    pub fn reset(&mut self) {
        self.end_word();
        self.in_place = false;
        self.system_keys = 0;
        self.hotkey.reset();
    }

    fn end_word(&mut self) {
        self.engine.reset();
        self.sync_composing();
    }

    fn sync_composing(&mut self) {
        self.global
            .update_composing(&mut self.composing_tracked, self.engine.is_composing());
    }

    pub fn set_blocked(&mut self, blocked: bool) {
        self.blocked = blocked;
    }

    /// Adopt changed settings, but never underneath a half-typed word.
    pub fn sync_config(&mut self) {
        let generation = self.global.generation();
        if generation == self.config_gen || self.engine.is_composing() {
            return;
        }
        self.engine.set_config(self.global.engine_config());
        self.config_gen = generation;
        // The word typed last can no longer be continued.
        self.in_place = false;
        self.wants_in_place = (self.in_place_rule)(&self.global.snapshot().apps, &self.app_id);
        // Only a changed rule changes the mode: a switch by the user outlasts other settings.
        let ruled_mode = self.rule_for_mode();
        if ruled_mode != self.ruled_mode {
            self.ruled_mode = ruled_mode;
            self.mode = ruled_mode
                .unwrap_or_else(|| self.global.mode_for_app(&self.app_id, self.prefers_english));
        }
    }

    /// Another application changed the shared mode. Adopt it unless this one has its own.
    pub fn apply_shared_mode(&mut self, mode: InputMode) {
        self.global.set_global_mode(mode);
        if !self.engine.is_composing() && !self.app_id.is_empty() {
            self.mode = self.global.mode_for_app(&self.app_id, self.prefers_english);
        }
    }

    /// Finish the word without expanding macros, and return the edit that takes. In place, that is
    /// the whole word: this happens when the caret may already be somewhere else, and the text to
    /// replace is all that confirms it. A missing last letter alone (`miss` shows `mis`) would be
    /// inserted anywhere.
    pub fn flush(&mut self) -> Option<TextEdit> {
        let shown = self.engine.preview().to_string();
        let flush = self.engine.commit_without_macro();
        self.end_word();
        let Flush { text, edit } = flush?;
        if !self.in_place {
            return Some(TextEdit::Commit(text));
        }
        (!edit.is_empty() && self.field.caret_is_at_word()).then_some(TextEdit::Replace {
            old: shown,
            new: text,
        })
    }

    fn flush_and_pass(&mut self) -> SessionAction {
        self.flush()
            .map_or(SessionAction::PassThrough, |edit| SessionAction::Edit {
                edit,
                pass_key: true,
            })
    }

    /// Switch between Vietnamese and English. Excluded applications never see VKey, so nothing
    /// happens there.
    pub fn toggle(&mut self) -> SessionAction {
        if self.is_excluded() {
            return SessionAction::PassThrough;
        }
        let pending = self.flush();
        self.mode = self.mode.toggled();
        self.global
            .remember_app_mode(&self.app_id, self.prefers_english, self.mode);
        SessionAction::Toggled {
            pending,
            is_vi: self.is_vi(),
        }
    }

    /// Follow the Ctrl+Shift tap. Returns whether it was just completed.
    pub fn track_modifiers(&mut self, mods: Modifiers) -> bool {
        let hotkey = self.global.snapshot().config.toggle_hotkey;
        self.hotkey.on_modifiers_changed(mods, hotkey)
    }

    /// The next key belongs to a sequence of the system, such as the letter after a dead key.
    pub fn is_in_system_sequence(&self) -> bool {
        self.system_keys > 0
    }

    /// Releasing the modifiers now may complete a Ctrl+Shift tap.
    pub fn is_tap_armed(&self) -> bool {
        self.hotkey.is_armed()
    }

    /// Something other than a key, such as a click, makes held modifiers part of a chord.
    pub fn interrupt_tap(&mut self) {
        self.hotkey.interrupt();
    }

    /// Note that a key was pressed, which rules out a tap. Returns whether it is the toggle
    /// shortcut.
    pub fn track_key(&mut self, input: &KeyInput) -> bool {
        let hotkey = self.global.snapshot().config.toggle_hotkey;
        self.hotkey.on_key_down(input.mods, input.letter, hotkey)
    }

    /// A modifier key was pressed or released; `mods` is the state after that.
    pub fn modifiers_changed(&mut self, mods: Modifiers) -> SessionAction {
        self.global.touch_activity();
        self.sync_config();
        if self.track_modifiers(mods) {
            self.toggle()
        } else {
            SessionAction::PassThrough
        }
    }

    /// A key was pressed. `clipboard` is only called if a macro asks for it.
    pub fn process_key(
        &mut self,
        input: KeyInput,
        clipboard: impl FnOnce() -> Option<String>,
    ) -> SessionAction {
        self.global.touch_activity();
        self.sync_config();
        if self.track_key(&input) {
            if input.is_repeat && !self.is_excluded() {
                // Held for too long: one switch is enough, and the app must not get the key.
                return SessionAction::Consume;
            }
            return self.toggle();
        }
        if self.is_off() || input.is_shortcut {
            self.system_keys = 0;
            return self.flush_and_pass();
        }
        let Some(key) = input.key else {
            return SessionAction::PassThrough;
        };
        if input.sequence_keys > 0 {
            self.system_keys = input.sequence_keys;
            return self.flush_and_pass();
        }
        if self.system_keys > 0 {
            self.system_keys = match key {
                // These abandon the sequence.
                Key::Escape | Key::Nav => 0,
                Key::Boundary(ch) if ch.is_control() => 0,
                _ => self.system_keys - 1,
            };
            return SessionAction::PassThrough;
        }
        if key == Key::Backspace && self.in_place {
            if self.field.has_selection() {
                // The key deletes the selection and no letter of the word.
                self.end_word();
                return SessionAction::PassThrough;
            }
            if self.resume_word() {
                return SessionAction::PassThrough;
            }
        }

        if self.in_place && self.is_composing() && !self.field.caret_is_at_word() {
            // The caret moved (mouse click, autocomplete): leave the old word as it is.
            self.end_word();
        }
        let leaves_composition = self.is_composing()
            && !self.in_place
            && self.wants_in_place
            && self.field.shows_composition();
        if !self.is_composing() {
            self.in_place = self.wants_in_place && self.field.begin_word();
        }
        let shown = self.engine.preview().to_string();
        let outcome = self.engine.process(key);
        self.sync_composing();
        if self.in_place && self.is_composing() {
            self.field.word_is_now(self.engine.preview());
        }

        match outcome {
            Outcome::PassThrough => SessionAction::PassThrough,
            Outcome::Update(edit) if self.in_place => SessionAction::Edit {
                edit: TextEdit::Replace {
                    old: edit.old.to_string(),
                    new: edit.new.to_string(),
                },
                pass_key: false,
            },
            Outcome::Update(_) if leaves_composition && self.is_composing() => {
                self.in_place = true;
                self.field.word_is_now(self.engine.preview());
                SessionAction::Edit {
                    edit: TextEdit::Commit(self.engine.preview().to_string()),
                    pass_key: false,
                }
            }
            Outcome::Update(_) => SessionAction::Compose {
                text: self.engine.preview().to_string(),
                underline: self.global.snapshot().config.show_underline,
            },
            Outcome::Commit {
                edit,
                expansion,
                pass_key,
            } => {
                let expansion = expansion.map(|exp| resolve_expansion(&exp, clipboard));
                if self.in_place && edit.is_empty() && expansion.is_none() && pass_key {
                    return SessionAction::PassThrough;
                }
                let mut edit = if self.in_place {
                    TextEdit::Replace {
                        old: edit.old.to_string(),
                        new: expansion.unwrap_or_else(|| edit.new.to_string()),
                    }
                } else {
                    TextEdit::Commit(expansion.unwrap_or_else(|| apply_commit_edit(shown, &edit)))
                };
                // One edit instead of an edit and a key: the application draws the end of the word
                // once, and cannot handle the two in the wrong order.
                let separator = plain_separator(key).filter(|_| pass_key);
                if let Some(ch) = separator {
                    let (TextEdit::Commit(text) | TextEdit::Replace { new: text, .. }) = &mut edit;
                    text.push(ch);
                }
                let pass_key = pass_key && separator.is_none();
                SessionAction::Edit { edit, pass_key }
            }
        }
    }

    /// Backspace after a finished word: let the application delete the separator, and continue the
    /// word before it.
    fn resume_word(&mut self) -> bool {
        let Some((word, separator)) = self.engine.resumable() else {
            return false;
        };
        if !self.field.resume_word(word, separator) {
            return false;
        }
        self.engine.resume_previous();
        self.sync_composing();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use vkey_config::{AppRule, ConfigSnapshot, ToggleHotkey};

    /// A text field with a caret at the end, which checks every edit the way a front end does.
    #[derive(Default)]
    struct Document {
        text: String,
        in_place: bool,
        /// Shows composed text the way a field does that can be edited in place.
        shows_composition: bool,
        /// The user clicked elsewhere.
        moved: bool,
        /// An inline completion after the caret.
        selected: String,
    }

    impl TextField for Document {
        fn begin_word(&mut self) -> bool {
            self.moved = false;
            self.in_place
        }
        fn shows_composition(&self) -> bool {
            self.shows_composition
        }
        fn caret_is_at_word(&self) -> bool {
            !self.moved
        }
        fn has_selection(&self) -> bool {
            !self.selected.is_empty()
        }
        fn resume_word(&mut self, word: &str, separator: char) -> bool {
            self.text.ends_with(&format!("{word}{separator}"))
        }
    }

    type Session = TypingSession<Document>;

    fn session(snap: ConfigSnapshot, in_place: bool) -> Session {
        let global = GlobalState::from_snapshot(PathBuf::from("/nonexistent/vkey-session"), snap);
        let field = Document {
            in_place,
            ..Document::default()
        };
        let mut session = TypingSession::new(global, field, |_, _| true);
        session.activate("app", false);
        session
    }

    fn apply(session: &mut Session, edit: TextEdit) {
        let text = &mut session.field.text;
        match edit {
            TextEdit::Commit(new) => text.push_str(&new),
            TextEdit::Replace { old, new } => {
                assert!(text.ends_with(&old), "{text:?} does not end with {old:?}");
                text.truncate(text.len() - old.len());
                text.push_str(&new);
            }
        }
    }

    fn press(session: &mut Session, input: KeyInput) {
        let passes = match session.process_key(input, || Some("clip".into())) {
            SessionAction::PassThrough => true,
            SessionAction::Consume | SessionAction::Compose { .. } => false,
            SessionAction::Edit { edit, pass_key } => {
                apply(session, edit);
                pass_key
            }
            SessionAction::Toggled { pending, .. } => {
                if let Some(edit) = pending {
                    apply(session, edit);
                }
                false
            }
        };
        if passes && !input.is_shortcut {
            match input.key {
                Some(Key::Char(ch) | Key::Boundary(ch)) => session.field.text.push(ch),
                Some(Key::Backspace) if session.field.selected.is_empty() => {
                    session.field.text.pop();
                }
                Some(Key::Backspace) => session.field.selected.clear(),
                _ => {}
            }
        }
    }

    /// `<` is Backspace.
    fn type_keys(session: &mut Session, keys: &str) {
        for ch in keys.chars() {
            let key = if ch == '<' {
                Key::Backspace
            } else {
                Key::Char(ch)
            };
            press(session, KeyInput::new(Some(key), Some(ch), Modifiers::NONE));
        }
    }

    const CTRL: Modifiers = Modifiers {
        ctrl: true,
        ..Modifiers::NONE
    };

    #[test]
    fn both_ways_of_editing_give_the_same_text() {
        for keys in [
            "tieengs vieetj, xin chaof. ",
            "keep root vowis windows ",
            "thaats< thaaj<< ddi ",
            "test tesst ",
        ] {
            let mut in_place = session(ConfigSnapshot::default(), true);
            let mut composed = session(ConfigSnapshot::default(), false);
            type_keys(&mut in_place, keys);
            type_keys(&mut composed, keys);
            assert_eq!(in_place.field.text, composed.field.text, "{keys:?}");
        }
    }

    #[test]
    fn a_composed_word_goes_on_in_place_once_the_field_shows_it() {
        for (keys, shown) in [
            ("tieengs ", "tiếng "),
            ("keep ", "keep "),
            ("ww ", "w "),
            ("ddi<<", ""),
        ] {
            // The field may show the word at any letter.
            for composed in 1..keys.len() {
                let mut s = session(ConfigSnapshot::default(), false);
                let (start, rest) = keys.split_at(composed);
                type_keys(&mut s, start);
                assert!(!s.is_in_place());
                s.field.shows_composition = true;
                type_keys(&mut s, rest);
                assert_eq!(s.field.text, shown, "{keys:?} after {composed}");
            }
        }
        // Where the user wants composition, it stays.
        let mut s = session(ConfigSnapshot::default(), false);
        s.wants_in_place = false;
        s.field.shows_composition = true;
        type_keys(&mut s, "tieengs");
        assert!(s.is_composing() && !s.is_in_place());
        assert_eq!(s.field.text, "");
    }

    #[test]
    fn the_character_that_ends_a_word_is_part_of_the_same_edit() {
        let press_after = |in_place, keys: &str, key| {
            let mut s = session(ConfigSnapshot::default(), in_place);
            type_keys(&mut s, keys);
            s.process_key(KeyInput::new(Some(key), None, Modifiers::NONE), || None)
        };
        let commit = |text: &str, pass_key| SessionAction::Edit {
            edit: TextEdit::Commit(text.into()),
            pass_key,
        };
        for ch in [' ', '.', ',', ';', ':', '!', '?'] {
            for key in [Key::Char(ch), Key::Boundary(ch)] {
                let want = commit(&format!("tiếng{ch}"), false);
                assert_eq!(press_after(false, "tieengs", key), want);
            }
        }
        // The application may act on any other key instead of inserting it.
        for key in [
            Key::Boundary('\n'),
            Key::Boundary('\t'),
            Key::Char('/'),
            Key::Char('@'),
            Key::Nav,
        ] {
            assert_eq!(press_after(false, "tieengs", key), commit("tiếng", true));
        }
        assert_eq!(
            press_after(true, "keep", Key::Char(' ')),
            SessionAction::Edit {
                edit: TextEdit::Replace {
                    old: "êp".into(),
                    new: "eep ".into()
                },
                pass_key: false
            }
        );
        // A word that already reads right needs no edit.
        assert_eq!(
            press_after(true, "tieengs", Key::Char(' ')),
            SessionAction::PassThrough
        );
    }

    #[test]
    fn backspace_after_a_word_continues_it() {
        let mut s = session(ConfigSnapshot::default(), true);
        type_keys(&mut s, "xin viet <");
        assert_eq!(s.field.text, "xin viet");
        type_keys(&mut s, "ej");
        assert_eq!(s.field.text, "xin việt");
        // `vieet` alone is not a word, so Space restored its keys; the tone still completes it.
        type_keys(&mut s, " vieet <j");
        assert_eq!(s.field.text, "xin việt việt");
        // Only the word directly before the caret, and only once per separator.
        type_keys(&mut s, "  <<<");
        assert_eq!(s.field.text, "xin việt việ");
        type_keys(&mut s, "t");
        assert_eq!(s.field.text, "xin việt việt");
    }

    #[test]
    fn backspace_dismisses_an_inline_completion_and_no_letter() {
        let mut s = session(ConfigSnapshot::default(), true);
        type_keys(&mut s, "hoa");
        s.field.selected = "ng.vn".into();
        type_keys(&mut s, "<");
        assert_eq!(s.field.text, "hoa");
        type_keys(&mut s, "<");
        assert_eq!(s.field.text, "ho");
    }

    #[test]
    fn a_word_typed_with_another_method_is_not_continued() {
        let mut s = session(ConfigSnapshot::default(), true);
        type_keys(&mut s, "vieetj ");
        let mut vni = ConfigSnapshot::default();
        vni.config.method = "vni".into();
        *s.global.snapshot.write().unwrap() = Arc::new(vni);
        s.global.bump_generation();
        type_keys(&mut s, "<t");
        assert_eq!(s.field.text, "việtt");
    }

    #[test]
    fn a_word_is_not_continued_somewhere_else() {
        let mut s = session(ConfigSnapshot::default(), true);
        type_keys(&mut s, "viet ");
        s.field.text = "moved here ".into();
        type_keys(&mut s, "<s");
        assert_eq!(s.field.text, "moved heres");
    }

    #[test]
    fn a_moved_caret_ends_the_word_without_an_edit() {
        let mut s = session(ConfigSnapshot::default(), true);
        type_keys(&mut s, "keep");
        assert_eq!(s.field.text, "kêp");
        s.field.moved = true;
        assert_eq!(s.flush(), None);
    }

    #[test]
    fn holding_the_shortcut_switches_once() {
        let mut snap = ConfigSnapshot::default();
        snap.config.toggle_hotkey = vkey_config::ToggleHotkey::OptionZ;
        snap.apps.rules.insert(
            "excluded.app".into(),
            vkey_config::AppRule {
                excluded: true,
                ..Default::default()
            },
        );
        let mut s = session(snap, false);
        let mods = Modifiers {
            alt: true,
            ..Modifiers::NONE
        };
        let mut key = KeyInput::new(Some(Key::Char('z')), Some('z'), mods);
        s.process_key(key, || None);
        assert!(!s.is_vi());
        key.is_repeat = true;
        for _ in 0..3 {
            let action = s.process_key(key, || None);
            assert_eq!(action, SessionAction::Consume);
            assert!(!s.is_vi());
        }
        s.activate("excluded.app", false);
        assert!(matches!(
            s.process_key(key, || None),
            SessionAction::PassThrough
        ));
    }

    #[test]
    fn finishing_a_word_elsewhere_always_names_the_text_to_replace() {
        for (keys, old, new) in [("miss", "mis", "miss"), ("keep", "kêp", "keep")] {
            let mut s = session(ConfigSnapshot::default(), true);
            type_keys(&mut s, keys);
            let (old, new) = (old.into(), new.into());
            assert_eq!(s.flush(), Some(TextEdit::Replace { old, new }));
        }
    }

    #[test]
    fn shortcuts_finish_the_word_and_reach_the_application() {
        for (in_place, edit) in [
            (false, TextEdit::Commit("keep".into())),
            (
                true,
                TextEdit::Replace {
                    old: "kêp".into(),
                    new: "keep".into(),
                },
            ),
        ] {
            let mut s = session(ConfigSnapshot::default(), in_place);
            type_keys(&mut s, "keep");
            let copy = KeyInput::new(Some(Key::Char('c')), Some('c'), CTRL);
            assert_eq!(
                s.process_key(copy, || None),
                SessionAction::Edit {
                    edit,
                    pass_key: true
                }
            );
            assert!(!s.is_composing());
        }
    }

    #[test]
    fn macros_expand_in_both_ways_of_editing() {
        let mut snap = ConfigSnapshot::default();
        snap.macros.enabled = true;
        snap.macros.entries.push(vkey_config::MacroEntry {
            trigger: "vn".into(),
            expansion: "Việt Nam {clipboard}".into(),
            enabled: true,
        });
        for in_place in [true, false] {
            let mut s = session(snap.clone(), in_place);
            type_keys(&mut s, "vn ");
            assert_eq!(s.field.text, "Việt Nam clip ");
        }
    }

    #[test]
    fn excluded_applications_ignore_the_toggle_and_the_keys() {
        let mut snap = ConfigSnapshot::default();
        snap.config.toggle_hotkey = ToggleHotkey::OptionZ;
        snap.apps.rules.insert(
            "app".into(),
            AppRule {
                excluded: true,
                ..AppRule::default()
            },
        );
        let mut s = session(snap, true);
        let alt = Modifiers {
            alt: true,
            ..Modifiers::NONE
        };
        let toggle = KeyInput::new(Some(Key::Char('z')), Some('z'), alt);
        assert_eq!(s.process_key(toggle, || None), SessionAction::PassThrough);
        assert_eq!(s.toggle(), SessionAction::PassThrough);
        type_keys(&mut s, "vieetj");
        assert_eq!(s.field.text, "vieetj");
        assert_eq!(s.global.global_mode(), InputMode::Vietnamese);
    }

    #[test]
    fn blocked_fields_never_reach_the_engine() {
        let mut s = session(ConfigSnapshot::default(), true);
        s.set_blocked(true);
        type_keys(&mut s, "vieetj");
        assert_eq!(s.field.text, "vieetj");
        assert!(!s.is_composing());
        s.activate("other", false);
        assert!(!s.is_off(), "a new field starts unblocked");
    }

    #[test]
    fn settings_change_between_words_only() {
        let mut s = session(ConfigSnapshot::default(), false);
        type_keys(&mut s, "vie");
        let mut vni = ConfigSnapshot::default();
        vni.config.method = "vni".into();
        *s.global.snapshot.write().unwrap() = Arc::new(vni);
        s.global.bump_generation();
        type_keys(&mut s, "etj vie6t5 ");
        assert_eq!(s.field.text, "việt việt ");
    }

    #[test]
    fn pins_and_exclusions_apply_at_once() {
        let mut s = session(ConfigSnapshot::default(), true);
        for (rule, is_vi) in [
            ((Some(InputMode::English), false), false),
            ((Some(InputMode::Vietnamese), false), true),
            ((Some(InputMode::Vietnamese), true), false),
        ] {
            let mut snap = ConfigSnapshot::default();
            snap.apps.rules.insert(
                "app".into(),
                AppRule {
                    pinned_mode: rule.0,
                    excluded: rule.1,
                    ..AppRule::default()
                },
            );
            *s.global.snapshot.write().unwrap() = Arc::new(snap);
            s.global.bump_generation();
            s.sync_config();
            assert_eq!(s.is_vi(), is_vi, "{rule:?}");
        }
    }

    #[test]
    fn a_mode_set_by_a_rule_ends_with_the_rule() {
        for excluded in [true, false] {
            let mut s = session(ConfigSnapshot::default(), true);
            let set = |s: &mut Session, snap: ConfigSnapshot| {
                *s.global.snapshot.write().unwrap() = Arc::new(snap);
                s.global.bump_generation();
                s.sync_config();
            };
            let mut ruled = ConfigSnapshot::default();
            let rule = AppRule {
                pinned_mode: Some(InputMode::English),
                excluded,
                ..AppRule::default()
            };
            ruled.apps.rules.insert("app".into(), rule);
            set(&mut s, ruled.clone());
            assert!(!s.is_vi());
            if !excluded {
                // A switch by the user lasts, whatever other setting changes.
                s.toggle();
                ruled.config.show_underline = true;
                set(&mut s, ruled);
                assert!(s.is_vi());
                s.toggle();
            }
            set(&mut s, ConfigSnapshot::default());
            assert!(s.is_vi());
        }
    }

    #[test]
    fn an_abandoned_system_sequence_does_not_take_the_next_keys() {
        let compose = KeyInput {
            sequence_keys: 2,
            ..KeyInput::new(None, None, Modifiers::NONE)
        };
        let compose = KeyInput {
            key: Some(Key::Nav),
            ..compose
        };
        let mut s = session(ConfigSnapshot::default(), true);
        press(&mut s, compose);
        s.reset();
        type_keys(&mut s, "as ");
        assert_eq!(s.field.text, "á ");
        for key in [Key::Escape, Key::Nav, Key::Boundary('\n')] {
            let mut s = session(ConfigSnapshot::default(), true);
            press(&mut s, compose);
            press(&mut s, KeyInput::new(Some(key), None, Modifiers::NONE));
            s.field.text.clear();
            type_keys(&mut s, "as ");
            assert_eq!(s.field.text, "á ", "{key:?}");
        }
    }

    #[test]
    fn no_word_is_edited_in_place_after_a_reset() {
        let mut s = session(ConfigSnapshot::default(), true);
        type_keys(&mut s, "vie");
        assert!(s.is_in_place());
        s.reset();
        assert!(!s.is_in_place());
    }
}
