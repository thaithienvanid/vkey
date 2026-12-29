//! OS-independent decision logic of the Windows text service.
//!
//! Everything here compiles and is unit-tested on any platform; `tsf.rs` only translates between
//! COM and these types.

use std::path::Path;
use std::sync::Arc;
use vkey_adapter::{
    GlobalState, KeyInput, Modifiers, SessionAction, TextEdit, TextField, TypingSession,
};
use vkey_config::{AppsConfig, CompositionStrategy, InputMode};
use vkey_engine::Key;

// Win32 Virtual-Key codes (compiled on all OSes for unit testing)
pub const VK_BACK: u16 = 0x08;
pub const VK_TAB: u16 = 0x09;
pub const VK_RETURN: u16 = 0x0D;
pub const VK_SHIFT: u16 = 0x10;
pub const VK_CONTROL: u16 = 0x11;
pub const VK_MENU: u16 = 0x12; // Alt
pub const VK_CAPITAL: u16 = 0x14;
pub const VK_ESCAPE: u16 = 0x1B;
pub const VK_PRIOR: u16 = 0x21; // Page Up
pub const VK_NEXT: u16 = 0x22; // Page Down
pub const VK_END: u16 = 0x23;
pub const VK_HOME: u16 = 0x24;
pub const VK_LEFT: u16 = 0x25;
pub const VK_UP: u16 = 0x26;
pub const VK_RIGHT: u16 = 0x27;
pub const VK_DOWN: u16 = 0x28;
pub const VK_DELETE: u16 = 0x2E;
pub const VK_LWIN: u16 = 0x5B;
pub const VK_RWIN: u16 = 0x5C;
pub const VK_NUMPAD0: u16 = 0x60;
pub const VK_DIVIDE: u16 = 0x6F; // Last numeric keypad key
pub const VK_NUMLOCK: u16 = 0x90;
pub const VK_SCROLL: u16 = 0x91;
pub const VK_LSHIFT: u16 = 0xA0;
pub const VK_RSHIFT: u16 = 0xA1;
pub const VK_LCONTROL: u16 = 0xA2;
pub const VK_RCONTROL: u16 = 0xA3;
pub const VK_LMENU: u16 = 0xA4;
pub const VK_RMENU: u16 = 0xA5;
pub const VK_VOLUME_MUTE: u16 = 0xAD;
pub const VK_MEDIA_PLAY_PAUSE: u16 = 0xB3;

/// Normalized Windows key event fed into `WinSession`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinKeyEvent {
    pub vk: u16,
    pub ch: Option<char>,
    /// The key starts a dead-key sequence of the keyboard layout (`´`, `^` ...).
    pub is_dead_key: bool,
    pub is_key_up: bool,
    /// The key is held down and repeats.
    pub is_repeat: bool,
    pub mods: Modifiers,
}

impl WinKeyEvent {
    /// Alt or Ctrl alone make an application shortcut, but Ctrl+Alt is AltGr when the layout
    /// maps the combination to a character (`€`, `@`, `{` on many European layouts).
    fn is_app_shortcut(&self) -> bool {
        if self.mods.super_key {
            return true;
        }
        match (self.mods.ctrl, self.mods.alt) {
            (false, false) => false,
            (true, true) => self.ch.is_none_or(char::is_control),
            _ => true,
        }
    }

    /// The letter used to match toggle shortcuts. With Ctrl held the layout yields no character
    /// or a control code, so fall back to the virtual key, which names the letter for `A`..`Z`.
    fn shortcut_char(&self) -> Option<char> {
        if (0x41..=0x5A).contains(&self.vk) {
            return char::from_u32(u32::from(self.vk)).map(|c| c.to_ascii_lowercase());
        }
        self.ch
    }

    fn to_input(self) -> KeyInput {
        KeyInput {
            key: engine_key(&self),
            letter: self.shortcut_char(),
            mods: self.mods,
            is_shortcut: self.is_app_shortcut(),
            sequence_keys: u8::from(self.is_dead_key),
            is_repeat: self.is_repeat,
        }
    }
}

pub fn is_modifier_vk(vk: u16) -> bool {
    matches!(
        vk,
        VK_SHIFT
            | VK_LSHIFT
            | VK_RSHIFT
            | VK_CONTROL
            | VK_LCONTROL
            | VK_RCONTROL
            | VK_MENU
            | VK_LMENU
            | VK_RMENU
            | VK_LWIN
            | VK_RWIN
    )
}

/// Extract the executable filename from a Windows path and determine whether it should
/// default to English passthrough (terminals, IDEs, or games/fullscreen D3D for WASD controls).
pub fn classify_windows_exe(exe_path: &str, is_fullscreen_d3d: bool) -> (String, bool) {
    let file_name = exe_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(exe_path)
        .trim()
        .to_string();
    let is_dev_or_game = is_fullscreen_d3d || vkey_config::builtin_prefers_english(exe_path);
    (file_name, is_dev_or_game)
}

/// What a key means to the engine; `None` for lock and media keys, which have no effect on text.
fn engine_key(ev: &WinKeyEvent) -> Option<Key> {
    if ev.is_dead_key {
        return Some(Key::Nav);
    }
    match ev.vk {
        VK_BACK => Some(Key::Backspace),
        VK_ESCAPE => Some(Key::Escape),
        VK_RETURN => Some(Key::Boundary('\n')),
        VK_TAB => Some(Key::Boundary('\t')),
        VK_CAPITAL | VK_NUMLOCK | VK_SCROLL | VK_VOLUME_MUTE..=VK_MEDIA_PLAY_PAUSE => None,
        // The numeric keypad always types literal digits and operators, so VNI users can enter
        // numbers without producing tones.
        VK_NUMPAD0..=VK_DIVIDE => Some(Key::Nav),
        _ => Some(
            ev.ch
                .filter(|c| !c.is_control())
                .map_or(Key::Nav, Key::Char),
        ),
    }
}

/// `InputScope` values (`inputscope.h`) of fields that must never see the engine.
pub fn is_sensitive_input_scope(scope: i32) -> bool {
    const IS_PASSWORD: i32 = 31;
    const IS_NUMERIC_PASSWORD: i32 = 63;
    const IS_NUMERIC_PIN: i32 = 64;
    const IS_ALPHANUMERIC_PIN: i32 = 65;
    const IS_ALPHANUMERIC_PIN_SET: i32 = 66;
    matches!(
        scope,
        IS_PASSWORD
            | IS_NUMERIC_PASSWORD
            | IS_NUMERIC_PIN
            | IS_ALPHANUMERIC_PIN
            | IS_ALPHANUMERIC_PIN_SET
    )
}

/// What the focused text field allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ContextPolicy {
    /// Password field, read-only document or keyboard input disabled by the application.
    pub blocked: bool,
    /// Transitory (CUAS/IMM32 bridge) contexts hold only the composition, not the document, so
    /// there is no surrounding text to replace.
    pub transitory: bool,
}

/// Encoding of the V/E mode in the TSF global compartment shared by all applications.
pub fn mode_to_compartment(mode: InputMode) -> i32 {
    match mode {
        InputMode::Vietnamese => 1,
        InputMode::English => 2,
    }
}

pub fn mode_from_compartment(value: i32) -> Option<InputMode> {
    match value {
        1 => Some(InputMode::Vietnamese),
        2 => Some(InputMode::English),
        _ => None,
    }
}

/// Where the caret is, compared with the word being edited in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaretPosition {
    AfterWord {
        has_selection: bool,
    },
    /// The user clicked, or the application changed the text.
    Elsewhere,
    /// There is no text before the caret, or the application does not show it.
    Unknown,
}

impl CaretPosition {
    /// `before` is the text the application reports before the caret or selection, read as far
    /// back as `word` is long. Both are UTF-16.
    pub fn compare(before: &[u16], word: &[u16], has_selection: bool) -> Self {
        if before == word {
            Self::AfterWord { has_selection }
        } else if before.is_empty() {
            Self::Unknown
        } else {
            Self::Elsewhere
        }
    }
}

/// The first character in UTF-16 text from the keyboard layout.
pub fn first_char(units: &[u16]) -> Option<char> {
    char::decode_utf16(units.iter().copied()).next()?.ok()
}

/// The text at the start of a clipboard block, up to its zero. A block that was cut off can end
/// inside a character, whose first half is left out.
pub fn clipboard_text(units: &[u16]) -> String {
    let len = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    let text = match &units[..len] {
        [text @ .., 0xD800..=0xDBFF] => text,
        text => text,
    };
    String::from_utf16_lossy(text)
}

/// Whether both paths name one existing file, however they are written.
pub fn is_same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Whether the focused document can be edited in place. `tsf.rs` checks before every key that the
/// caret is still at the word; see [`WinSession::caret_is`].
#[derive(Default)]
struct Document {
    transitory: bool,
    /// The application rejected an in-place edit since it was focused.
    rejected_edit: bool,
    /// The word being typed has been found before the caret, so the application shows its text.
    has_shown_word: bool,
    has_selection: bool,
    /// The text that Backspace could reopen was found before the caret.
    can_resume: bool,
}

impl TextField for Document {
    fn begin_word(&mut self) -> bool {
        self.has_shown_word = false;
        !self.transitory && !self.rejected_edit
    }

    fn has_selection(&self) -> bool {
        self.has_selection
    }

    fn resume_word(&mut self, _word: &str, _separator: char) -> bool {
        std::mem::take(&mut self.can_resume)
    }
}

fn wants_in_place(apps: &AppsConfig, app_id: &str) -> bool {
    apps.effective_strategy(app_id) == CompositionStrategy::DirectReplace
}

/// The shared typing session plus what is particular to TSF: keys are announced before they are
/// delivered, and only those that were claimed are delivered.
pub struct WinSession {
    typing: TypingSession<Document>,
}

impl WinSession {
    pub fn new(global: Arc<GlobalState>) -> Self {
        Self {
            typing: TypingSession::new(global, Document::default(), wants_in_place),
        }
    }

    pub fn is_vi(&self) -> bool {
        self.typing.is_vi()
    }

    pub fn mode(&self) -> InputMode {
        self.typing.mode()
    }

    pub fn is_composing(&self) -> bool {
        self.typing.is_composing()
    }

    pub fn activate(&mut self, app_id: &str, prefers_english: bool) {
        self.typing.activate(app_id, prefers_english);
        self.typing.field = Document::default();
    }

    /// Drop the pending word without touching the document.
    pub fn reset(&mut self) {
        self.typing.reset();
    }

    pub fn set_context_policy(&mut self, policy: ContextPolicy) {
        self.typing.set_blocked(policy.blocked);
        self.typing.field.transitory = policy.transitory;
    }

    /// Another application toggled V/E; adopt it unless this application has its own mode.
    pub fn apply_shared_mode(&mut self, mode: InputMode) {
        self.typing.apply_shared_mode(mode);
    }

    pub fn toggle(&mut self) -> SessionAction {
        self.typing.toggle()
    }

    /// The document did not accept an in-place edit. Forget the word, and use a composition for
    /// the rest of this focus session, which does not depend on the surrounding text.
    pub fn in_place_edit_failed(&mut self) {
        self.reset();
        self.typing.field.rejected_edit = true;
    }

    /// Finish the pending word (never expanding a macro) and return the edit it needs.
    pub fn flush(&mut self) -> Option<TextEdit> {
        self.typing.flush()
    }

    /// The word that must stand before the caret for the next edit in place.
    pub fn word_in_place(&self) -> Option<String> {
        self.typing.word_in_place().map(str::to_string)
    }

    /// The result of looking for [`Self::word_in_place`].
    pub fn caret_is(&mut self, position: CaretPosition) {
        match position {
            CaretPosition::AfterWord { has_selection } => {
                self.typing.field.has_selection = has_selection;
                self.typing.field.has_shown_word = true;
            }
            CaretPosition::Elsewhere => self.reset(),
            // The caret went to the start of this or another field. If that one shows no text at all,
            // the next word finds out.
            CaretPosition::Unknown if self.typing.field.has_shown_word => self.reset(),
            CaretPosition::Unknown => self.in_place_edit_failed(),
        }
    }

    /// The text that must stand before the caret for `ev` to reopen the word typed last.
    pub fn text_to_resume(&self, ev: WinKeyEvent) -> Option<String> {
        self.typing
            .resumable_text()
            .filter(|_| ev.vk == VK_BACK && !ev.is_app_shortcut())
    }

    /// The result of looking for [`Self::text_to_resume`].
    pub fn set_can_resume(&mut self, found: bool) {
        // A selection is never found, and the previous word's no longer matters.
        self.typing.field.has_selection = false;
        self.typing.field.can_resume = found;
    }

    /// `OnTestKeyDown` / `OnTestKeyUp`: decide whether the service wants the key. Follows the
    /// Ctrl+Shift gesture but never changes the word being typed.
    ///
    /// TSF only delivers `OnKeyDown`/`OnKeyUp` for keys the service claims here, and modifiers
    /// must not be claimed, so the gesture is followed from the test callbacks. Seeing the same
    /// event twice is harmless.
    pub fn test_key(&mut self, ev: WinKeyEvent) -> bool {
        self.typing.sync_config();
        if is_modifier_vk(ev.vk) {
            if ev.is_key_up && ev.mods.is_empty() && self.typing.is_tap_armed() {
                // Claim only this release, so that `OnKeyUp` runs and performs the toggle.
                return true;
            }
            self.typing.track_modifiers(ev.mods);
            return false;
        }
        if ev.is_key_up {
            return false;
        }

        let input = ev.to_input();
        if self.typing.track_key(&input) {
            return true;
        }
        if self.typing.is_off() {
            return false;
        }
        if self.typing.is_in_system_sequence() || ev.is_dead_key {
            // Claimed so that `process_key` can follow the sequence; the keys pass through.
            return true;
        }
        match input.key {
            Some(Key::Char(_)) if !input.is_shortcut => true,
            Some(_) => self.is_composing() || self.typing.resumable_text().is_some(),
            None => false,
        }
    }

    /// `OnKeyDown` / `OnKeyUp`: process the key.
    pub fn process_key<F>(&mut self, ev: WinKeyEvent, clipboard_fn: F) -> SessionAction
    where
        F: FnOnce() -> Option<String>,
    {
        if is_modifier_vk(ev.vk) {
            return self.typing.modifiers_changed(ev.mods);
        }
        if ev.is_key_up {
            return SessionAction::PassThrough;
        }
        self.typing.process_key(ev.to_input(), clipboard_fn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use vkey_config::{AppRule, ConfigSnapshot, ToggleHotkey};

    fn test_state(snap: ConfigSnapshot) -> Arc<GlobalState> {
        GlobalState::from_snapshot(PathBuf::from("/tmp/vkey-win-test"), snap)
    }

    /// A session in an application that gets a composition.
    fn composing_session(mut snap: ConfigSnapshot) -> WinSession {
        snap.apps.rules.insert(
            "app.exe".into(),
            AppRule {
                strategy: CompositionStrategy::HiddenPreedit,
                ..AppRule::default()
            },
        );
        let mut sess = WinSession::new(test_state(snap));
        sess.activate("app.exe", false);
        sess
    }

    fn key_down(ch: char) -> WinKeyEvent {
        WinKeyEvent {
            vk: ch.to_ascii_uppercase() as u16,
            ch: Some(ch),
            is_dead_key: false,
            is_key_up: false,
            is_repeat: false,
            mods: Modifiers::NONE,
        }
    }

    fn committed(text: &str) -> SessionAction {
        SessionAction::Edit {
            edit: TextEdit::Commit(text.into()),
            pass_key: true,
        }
    }

    #[test]
    fn tsf_hidden_preedit_and_commit() {
        let mut sess = composing_session(ConfigSnapshot::default());
        for ch in "vieetj".chars() {
            let act = sess.process_key(key_down(ch), || None);
            assert!(matches!(act, SessionAction::Compose { .. }));
        }
        let commit = sess.process_key(key_down(' '), || None);
        assert_eq!(
            commit,
            SessionAction::Edit {
                edit: TextEdit::Commit("việt ".into()),
                pass_key: false,
            }
        );
    }

    #[test]
    fn direct_replace_carries_the_text_it_expects_to_replace() {
        let mut snap = ConfigSnapshot::default();
        snap.apps.rules.insert(
            "notepad.exe".into(),
            AppRule {
                display_name: None,
                pinned_mode: None,
                strategy: CompositionStrategy::DirectReplace,
                excluded: false,
            },
        );
        let mut sess = WinSession::new(test_state(snap));
        sess.activate("notepad.exe", false);

        let a1 = sess.process_key(key_down('a'), || None);
        assert_eq!(
            a1,
            SessionAction::Edit {
                edit: TextEdit::Replace {
                    old: "".into(),
                    new: "a".into()
                },
                pass_key: false
            }
        );

        let a2 = sess.process_key(key_down('a'), || None);
        assert_eq!(
            a2,
            SessionAction::Edit {
                edit: TextEdit::Replace {
                    old: "a".into(),
                    new: "â".into()
                },
                pass_key: false
            }
        );
    }

    #[test]
    fn classify_windows_exe_detects_terminals_ides_and_games() {
        let (exe, en) = classify_windows_exe(r"C:\Windows\System32\notepad.exe", false);
        assert_eq!(exe, "notepad.exe");
        assert!(!en);

        let (exe2, en2) = classify_windows_exe(
            r"C:\Program Files (x86)\Steam\steamapps\common\CS2\cs2.exe",
            false,
        );
        assert_eq!(exe2, "cs2.exe");
        assert!(en2);

        let (_, en3) = classify_windows_exe(r"C:\Games\custom_game.exe", true);
        assert!(en3);

        let (_, en4) = classify_windows_exe(
            r"C:\Users\me\AppData\Local\Programs\Microsoft VS Code\Code.exe",
            false,
        );
        assert!(en4);
    }

    fn direct_state(exe: &str) -> Arc<GlobalState> {
        let mut snap = ConfigSnapshot::default();
        snap.apps.rules.insert(
            exe.into(),
            AppRule {
                display_name: None,
                pinned_mode: None,
                strategy: CompositionStrategy::DirectReplace,
                excluded: false,
            },
        );
        test_state(snap)
    }

    fn vk_down(vk: u16, ch: Option<char>, mods: Modifiers) -> WinKeyEvent {
        WinKeyEvent {
            vk,
            ch,
            is_dead_key: false,
            is_key_up: false,
            is_repeat: false,
            mods,
        }
    }

    fn vk_up(vk: u16, mods: Modifiers) -> WinKeyEvent {
        WinKeyEvent {
            is_key_up: true,
            is_repeat: false,
            ..vk_down(vk, None, mods)
        }
    }

    const CTRL: Modifiers = Modifiers {
        ctrl: true,
        ..Modifiers::NONE
    };
    const CTRL_SHIFT: Modifiers = Modifiers {
        ctrl: true,
        shift: true,
        ..Modifiers::NONE
    };
    const CTRL_ALT: Modifiers = Modifiers {
        ctrl: true,
        alt: true,
        ..Modifiers::NONE
    };

    /// Deliver a key the way TSF does: `OnKey*` only runs if `OnTestKey*` claimed the key.
    fn deliver(sess: &mut WinSession, ev: WinKeyEvent) -> SessionAction {
        if sess.test_key(ev) {
            sess.process_key(ev, || None)
        } else {
            SessionAction::PassThrough
        }
    }

    fn type_text(sess: &mut WinSession, text: &str) {
        for ch in text.chars() {
            deliver(sess, key_down(ch));
        }
    }

    #[test]
    fn ctrl_shift_tap_toggles_through_test_callbacks() {
        let mut sess = composing_session(ConfigSnapshot::default());
        type_text(&mut sess, "vieetj");
        assert!(!sess.test_key(vk_down(VK_CONTROL, None, CTRL)));
        assert!(!sess.test_key(vk_down(VK_SHIFT, None, CTRL_SHIFT)));
        assert!(!sess.test_key(vk_up(VK_SHIFT, CTRL)));
        assert_eq!(
            deliver(&mut sess, vk_up(VK_CONTROL, Modifiers::NONE)),
            SessionAction::Toggled {
                pending: Some(TextEdit::Commit("việt".into())),
                is_vi: false,
            }
        );
        // A plain Ctrl release is never claimed.
        assert!(!sess.test_key(vk_down(VK_CONTROL, None, CTRL)));
        assert!(!sess.test_key(vk_up(VK_CONTROL, Modifiers::NONE)));
    }

    #[test]
    fn ctrl_shift_chord_seen_only_by_test_callback_does_not_toggle() {
        let mut sess = composing_session(ConfigSnapshot::default());
        sess.test_key(vk_down(VK_CONTROL, None, CTRL));
        sess.test_key(vk_down(VK_SHIFT, None, CTRL_SHIFT));
        // Not claimed (nothing is composing), so `OnKeyDown` never runs for it.
        assert!(!sess.test_key(vk_down(b'P' as u16, None, CTRL_SHIFT)));
        sess.test_key(vk_up(VK_SHIFT, CTRL));
        assert_eq!(
            deliver(&mut sess, vk_up(VK_CONTROL, Modifiers::NONE)),
            SessionAction::PassThrough
        );
        assert!(sess.is_vi());
    }

    #[test]
    fn ctrl_alt_v_toggles_although_the_layout_yields_no_character() {
        let mut snap = ConfigSnapshot::default();
        snap.config.toggle_hotkey = ToggleHotkey::CtrlOptionV;
        let mut sess = composing_session(snap);
        assert!(matches!(
            deliver(&mut sess, vk_down(b'V' as u16, None, CTRL_ALT)),
            SessionAction::Toggled { is_vi: false, .. }
        ));
    }

    #[test]
    fn altgr_characters_are_text_and_alt_shortcuts_are_not() {
        let mut sess = composing_session(ConfigSnapshot::default());
        type_text(&mut sess, "vieetj");
        let altgr_at = vk_down(b'Q' as u16, Some('@'), CTRL_ALT);
        assert!(sess.test_key(altgr_at));
        assert!(!altgr_at.is_app_shortcut());
        assert!(vk_down(b'Q' as u16, None, CTRL_ALT).is_app_shortcut());
        assert!(vk_down(b'C' as u16, Some('\u{3}'), CTRL).is_app_shortcut());
    }

    #[test]
    fn keypad_function_and_unknown_keys_commit_the_word_first() {
        for (vk, ch) in [
            (VK_NUMPAD0 + 1, Some('1')),
            (VK_DIVIDE, Some('/')),
            (0x74, None), // F5
            (0x2D, None), // Insert
        ] {
            let mut sess = composing_session(ConfigSnapshot::default());
            type_text(&mut sess, "vieetj");
            assert_eq!(
                deliver(&mut sess, vk_down(vk, ch, Modifiers::NONE)),
                committed("việt"),
                "vk={vk:#x}"
            );
            assert!(!sess.is_composing());
        }
    }

    #[test]
    fn lock_and_media_keys_leave_the_word_alone() {
        let mut sess = composing_session(ConfigSnapshot::default());
        type_text(&mut sess, "vieet");
        for vk in [VK_CAPITAL, VK_NUMLOCK, VK_VOLUME_MUTE] {
            assert!(!sess.test_key(vk_down(vk, None, Modifiers::NONE)));
        }
        assert_eq!(
            deliver(&mut sess, key_down('j')),
            SessionAction::Compose {
                text: "việt".into(),
                underline: false,
            }
        );
    }

    #[test]
    fn dead_keys_are_left_to_the_system() {
        let mut sess = composing_session(ConfigSnapshot::default());
        type_text(&mut sess, "vieetj");
        let dead = WinKeyEvent {
            is_dead_key: true,
            ..vk_down(0xDE, None, Modifiers::NONE)
        };
        assert!(matches!(
            deliver(&mut sess, dead),
            SessionAction::Edit {
                edit: TextEdit::Commit(_),
                pass_key: true
            }
        ));
        // The key that completes the accent goes to the application untouched...
        assert_eq!(
            deliver(&mut sess, key_down('e')),
            SessionAction::PassThrough
        );
        // ...and typing resumes afterwards.
        assert!(matches!(
            deliver(&mut sess, key_down('a')),
            SessionAction::Compose { .. }
        ));
    }

    #[test]
    fn deleting_the_last_letter_empties_the_composition() {
        let mut sess = composing_session(ConfigSnapshot::default());
        type_text(&mut sess, "a");
        assert_eq!(
            deliver(&mut sess, vk_down(VK_BACK, None, Modifiers::NONE)),
            SessionAction::Compose {
                text: String::new(),
                underline: false,
            }
        );
        assert!(!sess.test_key(vk_down(VK_BACK, None, Modifiers::NONE)));
    }

    #[test]
    fn blocked_fields_never_reach_the_engine() {
        let mut sess = composing_session(ConfigSnapshot::default());
        sess.activate("app.exe", false);
        sess.set_context_policy(ContextPolicy {
            blocked: true,
            transitory: false,
        });
        assert!(!sess.test_key(key_down('a')));
        assert_eq!(
            sess.process_key(key_down('a'), || None),
            SessionAction::PassThrough
        );
        assert!(!sess.is_composing());
        for scope in [31, 63, 64, 65, 66] {
            assert!(is_sensitive_input_scope(scope));
        }
        for scope in [0, 1, 5, 28, 50] {
            assert!(!is_sensitive_input_scope(scope));
        }
    }

    #[test]
    fn direct_replace_falls_back_to_composition() {
        // Transitory (CUAS) context: known before the first key.
        let mut sess = WinSession::new(direct_state("old.exe"));
        sess.activate("old.exe", false);
        sess.set_context_policy(ContextPolicy {
            blocked: false,
            transitory: true,
        });
        assert!(matches!(
            deliver(&mut sess, key_down('a')),
            SessionAction::Compose { .. }
        ));

        // Replacement rejected by the document: composition until the next focus change.
        let mut sess = WinSession::new(direct_state("old.exe"));
        sess.activate("old.exe", false);
        assert!(matches!(
            deliver(&mut sess, key_down('a')),
            SessionAction::Edit {
                edit: TextEdit::Replace { .. },
                ..
            }
        ));
        sess.in_place_edit_failed();
        assert!(!sess.is_composing());
        sess.set_context_policy(ContextPolicy::default()); // read again at the next word
        assert!(matches!(
            deliver(&mut sess, key_down('a')),
            SessionAction::Compose { .. }
        ));
        sess.activate("old.exe", false);
        assert!(matches!(
            deliver(&mut sess, key_down('a')),
            SessionAction::Edit {
                edit: TextEdit::Replace { .. },
                ..
            }
        ));
    }

    #[test]
    fn a_click_ends_the_word_and_starts_a_new_one() {
        let utf16 = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        let compare = |before: &str, word: &str, has_selection| {
            CaretPosition::compare(&utf16(before), &utf16(word), has_selection)
        };
        assert_eq!(compare("bêp", "kêp", false), CaretPosition::Elsewhere);
        assert_eq!(compare("", "kêp", false), CaretPosition::Unknown);

        let mut sess = WinSession::new(direct_state("notepad.exe"));
        sess.activate("notepad.exe", false);
        type_text(&mut sess, "keep");
        assert_eq!(sess.word_in_place().as_deref(), Some("kêp"));
        sess.caret_is(compare("kêp", "kêp", false));
        assert!(sess.is_composing());
        sess.caret_is(compare("bêp", "kêp", false));
        assert_eq!(sess.word_in_place(), None);
        assert_eq!(sess.flush(), None);
        type_text(&mut sess, "hocj");
        assert_eq!(sess.word_in_place().as_deref(), Some("học"));

        // Backspace dismisses an inline completion without touching the word.
        sess.caret_is(compare("học", "học", true));
        let backspace = vk_down(VK_BACK, None, Modifiers::NONE);
        assert_eq!(deliver(&mut sess, backspace), SessionAction::PassThrough);
        assert!(!sess.is_composing());

        // Without readable text, words are composed until the focus changes.
        type_text(&mut sess, "a");
        sess.caret_is(compare("", "a", false));
        assert!(matches!(
            deliver(&mut sess, key_down('a')),
            SessionAction::Compose { .. }
        ));
    }

    /// Fields of a web page share one focus session, so a click into an empty one shows no text.
    #[test]
    fn a_click_to_the_start_of_a_field_is_not_taken_for_a_missing_answer() {
        let after_word = CaretPosition::AfterWord {
            has_selection: false,
        };
        let is_in_place = |action| {
            matches!(
                action,
                SessionAction::Edit {
                    edit: TextEdit::Replace { .. },
                    ..
                }
            )
        };
        let mut sess = WinSession::new(direct_state("browser.exe"));
        sess.activate("browser.exe", false);
        // Again and again: each word shows anew that the app reports its text.
        for _ in 0..3 {
            type_text(&mut sess, "vi");
            sess.caret_is(after_word);
            sess.caret_is(CaretPosition::Unknown);
            assert!(!sess.is_composing());
            assert!(is_in_place(deliver(&mut sess, key_down('v'))));
        }
        // The other field shows no text at all: one word may suffer, not every word.
        sess.caret_is(CaretPosition::Unknown);
        assert!(!is_in_place(deliver(&mut sess, key_down('v'))));
    }

    #[test]
    fn clipboard_text_is_cut_between_characters() {
        let units = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        assert_eq!(clipboard_text(&units("việt\0rest")), "việt");
        // The block is full, and the last emoji does not fit any more.
        let mut full = units("a😀😀");
        full.pop();
        assert_eq!(clipboard_text(&full), "a😀");
        assert_eq!(clipboard_text(&units("a😀")), "a😀");
        assert_eq!(clipboard_text(&[]), "");
    }

    #[test]
    fn a_key_can_type_a_character_of_two_units() {
        assert_eq!(first_char(&[0x61]), Some('a'));
        assert_eq!(first_char(&[0xD83D, 0xDE00, 0x61]), Some('😀'));
        assert_eq!(first_char(&[0xD83D]), None);
        assert_eq!(first_char(&[]), None);
    }

    #[test]
    fn one_file_has_many_paths() {
        let dir = std::env::temp_dir().join(format!("vkey-same-file-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let file = dir.join("vkey_tsf.dll");
        std::fs::write(&file, "dll").unwrap();
        std::fs::write(dir.join("other.dll"), "dll").unwrap();
        assert!(is_same_file(&file, &dir.join("sub/../vkey_tsf.dll")));
        // Windows ignores case, other systems do not.
        #[cfg(windows)]
        assert!(is_same_file(&file, &dir.join("VKEY_TSF.DLL")));
        assert!(!is_same_file(&file, &dir.join("other.dll")));
        assert!(!is_same_file(&file, &dir.join("missing.dll")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn backspace_resumes_a_word_only_if_the_document_still_has_it() {
        let backspace = vk_down(VK_BACK, None, Modifiers::NONE);
        for (found, wanted) in [(true, "ệt"), (false, "j")] {
            let mut sess = WinSession::new(direct_state("notepad.exe"));
            sess.activate("notepad.exe", false);
            type_text(&mut sess, "vieet ");
            assert_eq!(sess.text_to_resume(backspace).as_deref(), Some("vieet "));
            assert!(sess.test_key(backspace));
            sess.set_can_resume(found);
            assert_eq!(
                sess.process_key(backspace, || None),
                SessionAction::PassThrough
            );
            assert!(matches!(
                deliver(&mut sess, key_down('j')),
                SessionAction::Edit { edit: TextEdit::Replace { new, .. }, .. } if new == wanted
            ));
        }
    }

    #[test]
    fn shared_mode_reaches_other_apps_but_respects_pins() {
        for mode in [InputMode::Vietnamese, InputMode::English] {
            assert_eq!(mode_from_compartment(mode_to_compartment(mode)), Some(mode));
        }
        assert_eq!(mode_from_compartment(0), None);

        let mut snap = ConfigSnapshot::default();
        snap.apps.rules.insert(
            "pinned.exe".into(),
            AppRule {
                display_name: None,
                pinned_mode: Some(InputMode::Vietnamese),
                strategy: CompositionStrategy::Auto,
                excluded: false,
            },
        );
        let state = test_state(snap);
        let mut free = WinSession::new(Arc::clone(&state));
        free.activate("free.exe", false);
        free.apply_shared_mode(InputMode::English);
        assert!(!free.is_vi());

        let mut pinned = WinSession::new(state);
        pinned.activate("pinned.exe", false);
        pinned.apply_shared_mode(InputMode::English);
        assert!(pinned.is_vi());
    }
}
