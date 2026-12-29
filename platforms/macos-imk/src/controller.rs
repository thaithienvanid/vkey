use crate::plan::{ClientCaret, ReplacePlan, plan_replace, shows_word};
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use vkey_adapter::{
    GlobalState, KeyInput, Modifiers, SessionAction, TextEdit, TextField, TypingSession, global,
};
use vkey_config::{AppsConfig, CompositionStrategy, RuntimeState, ToggleHotkey};
use vkey_engine::Key;

const CTRL_MASK: u64 = 1 << 18; // NSEventModifierFlagControl
const SHIFT_MASK: u64 = 1 << 17; // NSEventModifierFlagShift
const OPT_MASK: u64 = 1 << 19; // NSEventModifierFlagOption
const CMD_MASK: u64 = 1 << 20; // NSEventModifierFlagCommand

/// Apps, by bundle ID, that have reported a caret and the text before it. Some apps always answer
/// `{0, 0}`, so only from these does position 0 mean an empty field. Shared by all sessions, so
/// that an app has to prove this only once, and kept in the preferences of the input method, or the
/// first words after every login would be composed with an underline.
static CARET_APPS: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(load_caret_apps()));

/// As many as the input method remembers modes for. The app learned first goes first.
const MAX_CARET_APPS: usize = RuntimeState::MAX_REMEMBERED_APPS;

fn caret_apps() -> MutexGuard<'static, Vec<String>> {
    CARET_APPS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Returns whether `app` is new.
fn remember_caret_app(apps: &mut Vec<String>, app: &str) -> bool {
    if app.is_empty() || apps.iter().any(|known| known == app) {
        return false;
    }
    apps.push(app.to_string());
    apps.drain(..apps.len().saturating_sub(MAX_CARET_APPS));
    true
}

/// Note whether `app` reports its caret and text.
fn set_caret_app(app: &str, does: bool) {
    let mut apps = caret_apps();
    let is_change = if does {
        remember_caret_app(&mut apps, app)
    } else {
        let before = apps.len();
        apps.retain(|known| known != app);
        apps.len() < before
    };
    if is_change {
        save_caret_apps(&apps);
    }
}

/// Tests must neither see nor change what the user's own input method has learned.
fn load_caret_apps() -> Vec<String> {
    if cfg!(test) {
        return Vec::new();
    }
    let ptr = unsafe { vkey_load_caret_apps() };
    let mut apps = Vec::new();
    if ptr.is_null() {
        return apps;
    }
    for app in unsafe { CStr::from_ptr(ptr) }.to_string_lossy().lines() {
        remember_caret_app(&mut apps, app);
    }
    unsafe { vkey_free_c_string(ptr) };
    apps
}

fn save_caret_apps(apps: &[String]) {
    if cfg!(test) {
        return;
    }
    if let Ok(lines) = CString::new(apps.join("\n")) {
        unsafe { vkey_save_caret_apps(lines.as_ptr()) };
    }
}

/// Function, arrow and editing keys arrive as private-use characters (`NSF1FunctionKey`, ...).
fn is_function_key_char(ch: char) -> bool {
    ('\u{F700}'..='\u{F8FF}').contains(&ch)
}

fn mods_from_nsevent(flags: u64) -> Modifiers {
    Modifiers {
        ctrl: (flags & CTRL_MASK) != 0,
        shift: (flags & SHIFT_MASK) != 0,
        alt: (flags & OPT_MASK) != 0,
        super_key: (flags & CMD_MASK) != 0,
    }
}

/// Action codes returned to the Objective-C IMK controller.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VKeyActionKind {
    PassThrough = 0,
    SetMarkedText = 1,
    CommitText = 2,
    DirectReplace = 3,
    ToggledMode = 4,
}

#[repr(C)]
pub struct VKeyAction {
    pub kind: VKeyActionKind,
    /// UTF-16 code units to replace backwards (used by DirectReplace, and by SetMarkedText to
    /// compose over text that is not marked).
    pub replace_utf16_len: usize,
    /// Newly allocated UTF-8 C string (freed by `vkey_action_free`), or null.
    pub text: *mut c_char,
    /// Expected UTF-8 text preceding the caret before replacement (freed by `vkey_action_free`), or null.
    pub expected_old_text: *mut c_char,
    /// Non-zero if the triggering key event should still be passed through to the client.
    pub pass_key: c_int,
    /// Non-zero if mode is now Vietnamese (used when kind == ToggledMode).
    pub is_vietnamese: c_int,
}

fn alloc_optional_c_string(s: &str) -> *mut c_char {
    if s.is_empty() {
        std::ptr::null_mut()
    } else {
        CString::new(s)
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }
}

impl VKeyAction {
    fn pass_through() -> Self {
        Self {
            kind: VKeyActionKind::PassThrough,
            replace_utf16_len: 0,
            text: std::ptr::null_mut(),
            expected_old_text: std::ptr::null_mut(),
            pass_key: 1,
            is_vietnamese: 0,
        }
    }

    fn with_text(kind: VKeyActionKind, text: &str, pass_key: bool) -> Self {
        Self {
            kind,
            text: CString::new(text).unwrap_or_default().into_raw(),
            pass_key: i32::from(pass_key),
            ..Self::pass_through()
        }
    }

    fn edit(edit: &TextEdit, pass_key: bool) -> Self {
        match edit {
            TextEdit::Commit(text) => Self::with_text(VKeyActionKind::CommitText, text, pass_key),
            TextEdit::Replace { old, new } => Self {
                replace_utf16_len: old.encode_utf16().count(),
                expected_old_text: alloc_optional_c_string(old),
                ..Self::with_text(VKeyActionKind::DirectReplace, new, pass_key)
            },
        }
    }
}

impl From<SessionAction> for VKeyAction {
    fn from(action: SessionAction) -> Self {
        match action {
            SessionAction::PassThrough => Self::pass_through(),
            SessionAction::Consume => Self {
                pass_key: 0,
                ..Self::pass_through()
            },
            // The controller looks up the underline setting whenever it draws marked text.
            SessionAction::Compose { text, .. } => {
                Self::with_text(VKeyActionKind::SetMarkedText, &text, false)
            }
            SessionAction::Edit { edit, pass_key } => Self::edit(&edit, pass_key),
            SessionAction::Toggled { pending, is_vi } => Self {
                kind: VKeyActionKind::ToggledMode,
                pass_key: 0,
                is_vietnamese: i32::from(is_vi),
                ..pending.map_or_else(Self::pass_through, |edit| Self::edit(&edit, false))
            },
        }
    }
}

/// `kVK_Delete`: the Backspace key.
const KVK_DELETE: u16 = 51;

fn key_from_nsevent(key_code: u16, chars: &str) -> Key {
    match key_code {
        KVK_DELETE => Key::Backspace,
        53 => Key::Escape,
        36 | 76 => Key::Boundary('\n'),
        48 => Key::Boundary('\t'),
        // The keypad types numbers, which must not become tones in VNI.
        65 | 67 | 69 | 71 | 75 | 78 | 81..=89 | 91 | 92 => Key::Nav,
        _ => match chars.chars().next() {
            Some(ch) if !ch.is_control() && !is_function_key_char(ch) => Key::Char(ch),
            _ => Key::Nav,
        },
    }
}

/// Whether the key begins a sequence such as `´`, then `e`. AppKit documents that a dead key has no
/// characters. On Japanese keyboards, the two language keys (102, 104) may have none either.
fn is_dead_key(key_code: u16, chars: &str, mods: Modifiers) -> bool {
    chars.is_empty()
        && !mods.ctrl
        && !mods.super_key
        && !matches!(key_code, 102 | 104)
        && key_from_nsevent(key_code, "\u{b4}") == Key::Char('\u{b4}')
}

/// The focused text field. Whether the caret is still at the word is checked by [`plan_replace`]
/// when an edit is applied; clicks are reported by `vkey_session_pointer_moved`.
#[derive(Default)]
struct ClientField {
    /// The client reports no caret that can be relied on, so words cannot be edited in place.
    caretless: bool,
    /// An edit failed here, although the client had shown a caret. Only finished text before the
    /// caret counts now, neither position 0 nor a composed word. A field that is emptied after
    /// every word would otherwise fail again and again, so this also outlasts a change of focus.
    has_failed: bool,
    /// Before this key, the client showed the composed word before its caret.
    shows_composition: bool,
    /// Text is selected, as answered before a Backspace; see `vkey_session_needs_selection`.
    has_selection: bool,
}

impl TextField for ClientField {
    fn begin_word(&mut self) -> bool {
        !self.caretless
    }

    fn shows_composition(&self) -> bool {
        self.shows_composition
    }

    fn has_selection(&self) -> bool {
        self.has_selection
    }

    fn resume_word(&mut self, _word: &str, _separator: char) -> bool {
        !self.caretless
    }
}

fn wants_in_place(apps: &AppsConfig, bundle_id: &str) -> bool {
    apps.effective_strategy(bundle_id) == CompositionStrategy::DirectReplace
}

pub struct ClientSession {
    typing: TypingSession<ClientField>,
}

impl ClientSession {
    fn new(global: Arc<GlobalState>) -> Self {
        Self {
            typing: TypingSession::new(global, ClientField::default(), wants_in_place),
        }
    }

    fn activate(&mut self, bundle_id: &str) {
        if self.typing.app_id() != bundle_id {
            self.typing.field.has_failed = false;
        }
        self.typing.activate(bundle_id, false);
        self.typing.field.caretless = false;
        self.typing.field.shows_composition = false;
    }

    /// How much text before the caret to ask the client for before handling `key`, in UTF-16 units,
    /// or 0 if it need not be asked; see `vkey_session_probe_length`.
    fn probe_length(&self, already_probed: bool, key: Key) -> usize {
        let field = &self.typing.field;
        if !matches!(key, Key::Char(ch) if !ch.is_whitespace())
            || self.typing.is_off()
            || self.typing.is_in_system_sequence()
            || !self.typing.wants_in_place()
        {
            0
        } else if !self.typing.is_composing() {
            // Two units, so that one is left if the first is half an emoji.
            if field.caretless || !already_probed {
                2
            } else {
                0
            }
        } else if field.caretless && !field.has_failed {
            // A client that stores accents separately needs up to three units for a letter.
            self.typing.word().encode_utf16().count() * 3
        } else {
            0
        }
    }

    /// The client's answer to a probe.
    fn probed(&mut self, caret: ClientCaret) {
        if self.typing.is_composing() {
            if !shows_word(caret, self.typing.word()) {
                return;
            }
            if self.typing.is_in_place() {
                // The word is finished text by now, so this is proof.
                set_caret_app(self.typing.app_id(), true);
                self.typing.field.caretless = false;
            } else {
                self.typing.field.shows_composition = true;
            }
            return;
        }
        let app = self.typing.app_id();
        let is_reliable = if caret.is_proved() {
            set_caret_app(app, true);
            self.typing.field.has_failed = false;
            true
        } else {
            // An empty field, or a selection that the word will replace.
            let is_plausible =
                caret.location == Some(0) || (caret.location.is_some() && caret.selection_len > 0);
            is_plausible
                && !self.typing.field.has_failed
                && caret_apps().iter().any(|known| known == app)
        };
        self.typing.field.caretless = !is_reliable;
    }

    /// The client turned out not to report its caret. Forget the current word and use marked text
    /// until a probe finds one.
    fn in_place_edit_failed(&mut self) {
        self.typing.reset();
        set_caret_app(self.typing.app_id(), false);
        self.typing.field.caretless = true;
        self.typing.field.has_failed = true;
    }

    /// `letter` is the character the key types without modifiers: with Option held, Z types `Ω`.
    fn handle_key(
        &mut self,
        key_code: u16,
        modifier_flags: u64,
        chars: &str,
        letter: &str,
        is_repeat: bool,
    ) -> VKeyAction {
        let key = key_from_nsevent(key_code, chars);
        let mods = mods_from_nsevent(modifier_flags);
        let is_dead_key = is_dead_key(key_code, chars, mods);
        let input = KeyInput {
            is_repeat,
            // `⌥E` types an accent and is no shortcut.
            is_shortcut: mods.has_app_shortcut() && !is_dead_key,
            sequence_keys: u8::from(is_dead_key),
            ..KeyInput::new(Some(key), letter.chars().next(), mods)
        };
        let shown = self.typing.word().to_string();
        let action = self.typing.process_key(input, read_system_clipboard);
        self.typing.field.shows_composition = false;
        match &action {
            // Qt would ignore the replacement and insert the key.
            SessionAction::Edit {
                edit: TextEdit::Replace { old, new },
                pass_key: false,
            } if !old.is_empty() && new == chars && self.typing.is_composing() => {
                self.typing.compose_word();
                self.typing.field.caretless = true;
                VKeyAction {
                    replace_utf16_len: shown.encode_utf16().count(),
                    expected_old_text: alloc_optional_c_string(&shown),
                    ..VKeyAction::with_text(
                        VKeyActionKind::SetMarkedText,
                        self.typing.word(),
                        false,
                    )
                }
            }
            _ => action.into(),
        }
    }
}

unsafe extern "C" {
    fn vkey_read_clipboard() -> *mut c_char;
    fn vkey_free_c_string(ptr: *mut c_char);
    fn vkey_load_caret_apps() -> *mut c_char;
    fn vkey_save_caret_apps(lines: *const c_char);
    fn vkey_imk_system_language_is_vi() -> c_int;
}

fn read_system_clipboard() -> Option<String> {
    unsafe {
        let ptr = vkey_read_clipboard();
        if ptr.is_null() {
            return None;
        }
        let s = CStr::from_ptr(ptr).to_str().ok().map(String::from);
        vkey_free_c_string(ptr);
        s
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn vkey_session_new() -> *mut ClientSession {
    catch_unwind(|| Box::into_raw(Box::new(ClientSession::new(global()))))
        .unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_session_free(ptr: *mut ClientSession) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !ptr.is_null() {
            unsafe {
                drop(Box::from_raw(ptr));
            }
        }
    }));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_action_free(text: *mut c_char) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !text.is_null() {
            unsafe {
                drop(CString::from_raw(text));
            }
        }
    }));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_session_activate(
    ptr: *mut ClientSession,
    bundle_id: *const c_char,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(sess) = (unsafe { ptr.as_mut() }) else {
            return 1;
        };
        sess.activate(unsafe { opt_str(bundle_id) }.unwrap_or(""));
        i32::from(sess.typing.is_vi())
    }))
    .unwrap_or(1)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_session_deactivate(ptr: *mut ClientSession) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(sess) = unsafe { ptr.as_mut() } {
            sess.typing.reset();
        }
    }));
}

/// An in-place edit failed because the client does not report its caret or text. Use marked text
/// until it does (see `vkey_session_probed`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_session_fallback_hidden_preedit(ptr: *mut ClientSession) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(sess) = unsafe { ptr.as_mut() } {
            sess.in_place_edit_failed();
        }
    }));
}

/// Before handling this key, the client may have to be asked for its caret and the text before it:
/// at the first word after a focus change or click, at every word while it does not report them, and
/// within a word that it has not confirmed yet. Returns how much text to ask for, or 0 not to ask.
/// Only a key that can be part of a word counts. After any other, the client may still be handling
/// the key before, and its answer would be out of date when the word begins.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_session_probe_length(
    ptr: *mut ClientSession,
    already_probed: c_int,
    key_code: u16,
    utf8_chars: *const c_char,
) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        let key = key_from_nsevent(key_code, unsafe { opt_str(utf8_chars) }.unwrap_or(""));
        unsafe { ptr.as_ref() }.map_or(0, |s| s.probe_length(already_probed != 0, key))
    }))
    .unwrap_or(0)
}

/// Report the answer to a probe: the selection, with `has_selection` 0 for `NSNotFound`, and the
/// text just before it, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_session_probed(
    ptr: *mut ClientSession,
    has_selection: c_int,
    location: usize,
    selection_len: usize,
    text_before: *const c_char,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(sess) = unsafe { ptr.as_mut() } {
            sess.probed(ClientCaret {
                location: (has_selection != 0).then_some(location),
                selection_len,
                text_before: unsafe { opt_str(text_before) },
            });
        }
    }));
}

/// Whether the key, pressed without Command, Control or Option, is a Backspace that acts
/// differently if text is selected. If so, answer with
/// `vkey_session_set_has_selection` before handling the key. Asking the client costs a round trip,
/// so it is not done for other keys.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_session_needs_selection(
    ptr: *const ClientSession,
    keycode: u16,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        unsafe { ptr.as_ref() }.is_some_and(|s| {
            keycode == KVK_DELETE
                && s.typing.is_in_place()
                && (s.typing.is_composing() || s.typing.resumable_text().is_some())
        })
    }))
    .map_or(0, i32::from)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_session_set_has_selection(
    ptr: *mut ClientSession,
    has_selection: c_int,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(sess) = unsafe { ptr.as_mut() } {
            sess.typing.field.has_selection = has_selection != 0;
        }
    }));
}

/// The user clicked somewhere, so the caret may have moved. A word being edited in place is
/// finished as it stands; marked text is committed by the client itself.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_session_pointer_moved(ptr: *mut ClientSession) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(sess) = unsafe { ptr.as_mut() } {
            sess.typing.interrupt_tap();
            if sess.typing.is_in_place() {
                sess.typing.reset();
            }
        }
    }));
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VKeyPlanKind {
    Replace = 0,
    GiveUp = 1,
    Unsupported = 2,
}

#[repr(C)]
pub struct VKeyPlan {
    pub kind: VKeyPlanKind,
    pub location: usize,
    pub length: usize,
}

/// See [`plan_replace`]. `text_before` may be null; `has_selection` is 0 for `NSNotFound`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_plan_replace(
    has_selection: c_int,
    location: usize,
    selection_len: usize,
    text_before: *const c_char,
    old: *const c_char,
    strict: c_int,
) -> VKeyPlan {
    let plan = catch_unwind(|| {
        let caret = ClientCaret {
            location: (has_selection != 0).then_some(location),
            selection_len,
            text_before: unsafe { opt_str(text_before) },
        };
        plan_replace(caret, unsafe { opt_str(old) }.unwrap_or(""), strict != 0)
    })
    .unwrap_or(ReplacePlan::GiveUp);
    let (kind, location, length) = match plan {
        ReplacePlan::Replace { location, length } => (VKeyPlanKind::Replace, location, length),
        ReplacePlan::GiveUp => (VKeyPlanKind::GiveUp, 0, 0),
        ReplacePlan::Unsupported => (VKeyPlanKind::Unsupported, 0, 0),
    };
    VKeyPlan {
        kind,
        location,
        length,
    }
}

/// # Safety
/// `ptr` must be null or a valid C string that outlives the returned reference.
unsafe fn opt_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        None
    } else {
        unsafe { CStr::from_ptr(ptr) }.to_str().ok()
    }
}

/// Human-readable name of the toggle shortcut for the input menu, or null when disabled.
#[unsafe(no_mangle)]
pub extern "C" fn vkey_toggle_hotkey_symbols() -> *const c_char {
    catch_unwind(|| match global().snapshot().config.toggle_hotkey {
        ToggleHotkey::CtrlShiftTap => c"\u{2303}\u{21E7}".as_ptr(),
        ToggleHotkey::OptionZ => c"\u{2325}Z".as_ptr(),
        ToggleHotkey::CtrlOptionV => c"\u{2303}\u{2325}V".as_ptr(),
        ToggleHotkey::Disabled => std::ptr::null(),
    })
    .unwrap_or(std::ptr::null())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_session_is_vi(ptr: *mut ClientSession) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        unsafe { ptr.as_ref() }
            .map(|s| i32::from(s.typing.is_vi()))
            .unwrap_or(1)
    }))
    .unwrap_or(1)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_session_toggle_mode(ptr: *mut ClientSession) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(sess) = (unsafe { ptr.as_mut() }) else {
            return 1;
        };
        sess.typing.toggle();
        i32::from(sess.typing.is_vi())
    }))
    .unwrap_or(1)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_session_handle_flags(
    ptr: *mut ClientSession,
    modifier_flags: u64,
) -> VKeyAction {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(sess) = (unsafe { ptr.as_mut() }) else {
            return VKeyAction::pass_through();
        };
        sess.typing
            .modifiers_changed(mods_from_nsevent(modifier_flags))
            .into()
    }))
    .unwrap_or_else(|_| VKeyAction::pass_through())
}

/// Handle a keyDown event from `IMKInputController`.
/// `key_code`: macOS virtual key code (51=Backspace, 53=Escape, 36/76=Return, 48=Tab, 123-126=Arrows).
/// `utf8_chars`: `event.characters`; `utf8_letter`: `event.charactersIgnoringModifiers`. Both may
/// be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_session_handle_key(
    ptr: *mut ClientSession,
    key_code: u16,
    modifier_flags: u64,
    utf8_chars: *const c_char,
    utf8_letter: *const c_char,
    is_repeat: c_int,
) -> VKeyAction {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(sess) = (unsafe { ptr.as_mut() }) else {
            return VKeyAction::pass_through();
        };
        let chars = unsafe { opt_str(utf8_chars) }.unwrap_or("");
        let letter = unsafe { opt_str(utf8_letter) }.unwrap_or("");
        sess.handle_key(key_code, modifier_flags, chars, letter, is_repeat != 0)
    }))
    .unwrap_or_else(|_| VKeyAction::pass_through())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_session_commit(ptr: *mut ClientSession) -> VKeyAction {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(sess) = (unsafe { ptr.as_mut() }) else {
            return VKeyAction::pass_through();
        };
        sess.typing
            .flush()
            .map_or_else(VKeyAction::pass_through, |edit| {
                VKeyAction::edit(&edit, false)
            })
    }))
    .unwrap_or_else(|_| VKeyAction::pass_through())
}

/// The name of the current method if it is one of the user's own, to be freed with
/// `vkey_action_free`, or null.
#[unsafe(no_mangle)]
pub extern "C" fn vkey_custom_method_name() -> *mut c_char {
    catch_unwind(|| {
        global()
            .custom_method_name()
            .map_or(std::ptr::null_mut(), |name| alloc_optional_c_string(&name))
    })
    .unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_is_method(id: *const c_char) -> c_int {
    catch_unwind(|| {
        let current = &global().snapshot().config.method;
        i32::from(unsafe { opt_str(id) } == Some(current.as_str()))
    })
    .unwrap_or(0)
}

/// Non-zero if an administrator has fixed the typing method.
#[unsafe(no_mangle)]
pub extern "C" fn vkey_is_method_locked() -> c_int {
    catch_unwind(|| i32::from(global().is_method_locked())).unwrap_or(1)
}

/// See [`GlobalState::choose_method`]. Returns zero if the method could not be changed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_choose_method(id: *const c_char) -> c_int {
    catch_unwind(|| {
        let id = unsafe { opt_str(id) }.unwrap_or("");
        i32::from(global().choose_method(id))
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn vkey_should_show_badge() -> c_int {
    catch_unwind(|| i32::from(global().snapshot().config.show_caret_badge)).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn vkey_should_show_underline() -> c_int {
    catch_unwind(|| i32::from(global().snapshot().config.show_underline)).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn vkey_is_ui_vietnamese() -> c_int {
    catch_unwind(|| match global().snapshot().config.ui_language {
        vkey_config::UiLanguage::Vietnamese => 1,
        vkey_config::UiLanguage::English => 0,
        vkey_config::UiLanguage::System => unsafe { vkey_imk_system_language_is_vi() },
    })
    .unwrap_or(1)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_build_issue_url(bundle_id: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let app = unsafe { opt_str(bundle_id) };
        let url = vkey_config::typing_issue_url(&global().snapshot(), "macOS", app);
        CString::new(url).map_or(std::ptr::null_mut(), CString::into_raw)
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Memory hygiene check: returns 1 when no word is being typed, the IME has been idle for five
/// minutes and its footprint exceeds the leak ceiling (see `GlobalState::should_idle_exit`).
#[unsafe(no_mangle)]
pub extern "C" fn vkey_should_idle_exit(rss_bytes: u64) -> c_int {
    catch_unwind(|| i32::from(global().should_idle_exit(rss_bytes))).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vkey_config::{AppRule, ConfigSnapshot};

    /// Stand-ins for the Objective-C half, so the session logic is testable on any platform.
    #[cfg(not(target_os = "macos"))]
    mod bridge_stubs {
        use super::*;

        #[unsafe(no_mangle)]
        extern "C" fn vkey_read_clipboard() -> *mut c_char {
            std::ptr::null_mut()
        }
        #[unsafe(no_mangle)]
        extern "C" fn vkey_free_c_string(_: *mut c_char) {}
        #[unsafe(no_mangle)]
        extern "C" fn vkey_load_caret_apps() -> *mut c_char {
            std::ptr::null_mut()
        }
        #[unsafe(no_mangle)]
        extern "C" fn vkey_save_caret_apps(_: *const c_char) {}
        #[unsafe(no_mangle)]
        extern "C" fn vkey_imk_system_language_is_vi() -> c_int {
            0
        }
    }

    /// A session of its own in Notes, with settings and mode that no other test shares.
    fn session(strategy: CompositionStrategy) -> ClientSession {
        let mut snap = ConfigSnapshot::default();
        snap.config.toggle_hotkey = ToggleHotkey::OptionZ;
        snap.apps.rules.insert(
            APP.into(),
            AppRule {
                strategy,
                ..AppRule::default()
            },
        );
        let mut sess = ClientSession::new(GlobalState::from_snapshot("/nonexistent".into(), snap));
        sess.activate(APP);
        sess
    }

    const APP: &str = "com.apple.Notes";

    fn press(sess: &mut ClientSession, code: u16, chars: &str) -> VKeyAction {
        sess.handle_key(code, 0, chars, chars, false)
    }

    fn type_text(sess: &mut ClientSession, text: &str) {
        for ch in text.chars() {
            press(sess, 0, &ch.to_string());
        }
    }

    #[test]
    fn function_keys_finish_the_word_instead_of_joining_it() {
        let mut sess = session(CompositionStrategy::HiddenPreedit);
        press(&mut sess, 0, "a");
        let f5 = press(&mut sess, 96, "\u{F708}");
        assert_eq!(f5.kind, VKeyActionKind::CommitText);
        assert_eq!(f5.pass_key, 1);
        assert_eq!(take_text(f5.text).as_deref(), Some("a"));
        assert!(!sess.typing.is_composing());
    }

    #[test]
    fn keypad_digits_are_numbers_and_not_tones() {
        let mut snap = ConfigSnapshot::default();
        snap.config.method = "vni".into();
        for (code, kind) in [
            (83, VKeyActionKind::PassThrough),
            (18, VKeyActionKind::DirectReplace),
        ] {
            let global = GlobalState::from_snapshot("/nonexistent".into(), snap.clone());
            let mut sess = ClientSession::new(global);
            sess.activate(APP);
            type_text(&mut sess, "ban");
            assert_eq!(press(&mut sess, code, "1").kind, kind, "{code}");
        }
    }

    #[test]
    fn option_z_toggles_although_it_types_another_character() {
        let mut sess = session(CompositionStrategy::DirectReplace);
        let toggled = sess.handle_key(6, OPT_MASK, "\u{3a9}", "z", false);
        assert_eq!(toggled.kind, VKeyActionKind::ToggledMode);
        assert_eq!(toggled.is_vietnamese, 0);
    }

    /// `´`, then `e`: macOS puts the two together, if both reach the app.
    #[test]
    fn dead_keys_are_left_to_the_system() {
        for flags in [0, OPT_MASK] {
            let mut sess = session(CompositionStrategy::HiddenPreedit);
            type_text(&mut sess, "vieetj");
            // AppKit reports a dead key as a key without characters.
            let dead = sess.handle_key(14, flags, "", "e", false);
            assert_eq!((dead.kind, dead.pass_key), (VKeyActionKind::CommitText, 1));
            assert_eq!(take_text(dead.text).as_deref(), Some("việt"));
            assert!(!should_probe(&mut sess, false, (14, "e")));
            assert_eq!(
                press(&mut sess, 14, "e").kind,
                VKeyActionKind::PassThrough,
                "{flags:#x}"
            );
            // Typing goes on afterwards.
            assert_eq!(press(&mut sess, 0, "a").kind, VKeyActionKind::SetMarkedText);
        }
    }

    #[test]
    fn a_shortcut_or_language_key_without_characters_is_no_dead_key() {
        for (code, flags) in [(14, CTRL_MASK), (14, CMD_MASK), (102, 0), (104, 0)] {
            let mut sess = session(CompositionStrategy::HiddenPreedit);
            sess.handle_key(code, flags, "", "", false);
            assert_eq!(press(&mut sess, 0, "a").kind, VKeyActionKind::SetMarkedText);
        }
    }

    #[test]
    fn backspace_dismisses_an_inline_completion_and_no_letter() {
        let mut sess = session(CompositionStrategy::DirectReplace);
        assert_eq!(unsafe { vkey_session_needs_selection(&sess, 51) }, 0);
        press(&mut sess, 0, "a");
        assert_eq!(unsafe { vkey_session_needs_selection(&sess, 0) }, 0);
        assert_eq!(unsafe { vkey_session_needs_selection(&sess, 51) }, 1);
        unsafe { vkey_session_set_has_selection(&mut sess, 1) };
        assert_eq!(
            press(&mut sess, 51, "\u{7f}").kind,
            VKeyActionKind::PassThrough
        );
        assert!(!sess.typing.is_composing());
    }

    /// `⌥⌫` deletes a word and `⌘⌫` a line, so the app need not be asked for its selection.
    #[test]
    fn a_selection_makes_no_difference_to_a_backspace_with_modifiers() {
        for flags in [CTRL_MASK, OPT_MASK, CMD_MASK] {
            for typed in ["keep", "viet "] {
                let [with, without] = [1, 0].map(|has_selection| {
                    let mut sess = session(CompositionStrategy::DirectReplace);
                    type_text(&mut sess, typed);
                    unsafe { vkey_session_set_has_selection(&mut sess, has_selection) };
                    let action = sess.handle_key(51, flags, "\u{7f}", "\u{7f}", false);
                    // The next Backspace asks again, if the answer matters.
                    assert_eq!(unsafe { vkey_session_needs_selection(&sess, 51) }, 0);
                    let next = press(&mut sess, 0, "a");
                    (
                        (action.kind, action.pass_key, action.replace_utf16_len),
                        take_text(action.text),
                        take_text(action.expected_old_text),
                        (next.kind, take_text(next.text)),
                    )
                });
                assert_eq!(with, without, "{flags:#x} {typed:?}");
            }
        }
    }

    #[test]
    fn only_the_last_apps_are_remembered() {
        let mut apps = Vec::new();
        for n in 0..=MAX_CARET_APPS {
            assert!(remember_caret_app(&mut apps, &format!("test.{n}")));
        }
        assert_eq!(apps.len(), MAX_CARET_APPS);
        assert!(!apps.contains(&"test.0".to_string()));
        assert_eq!(apps.last(), Some(&format!("test.{MAX_CARET_APPS}")));
        assert!(!remember_caret_app(&mut apps, "test.1"));
        assert!(!remember_caret_app(&mut apps, ""));
    }

    #[test]
    fn a_click_finishes_an_in_place_word_but_not_marked_text() {
        for (strategy, still_composing) in [
            (CompositionStrategy::DirectReplace, false),
            (CompositionStrategy::HiddenPreedit, true),
        ] {
            let mut sess = session(strategy);
            press(&mut sess, 0, "a");
            unsafe { vkey_session_pointer_moved(&mut sess) };
            assert_eq!(sess.typing.is_composing(), still_composing);
        }
    }

    #[test]
    fn a_control_shift_tap_toggles_unless_something_is_clicked() {
        for (clicked, kind) in [
            (false, VKeyActionKind::ToggledMode),
            (true, VKeyActionKind::PassThrough),
        ] {
            let global =
                GlobalState::from_snapshot("/nonexistent".into(), ConfigSnapshot::default());
            let mut sess = ClientSession::new(global);
            sess.activate(APP);
            // A click into the text field before the keys go down does not count.
            unsafe { vkey_session_pointer_moved(&mut sess) };
            for flags in [CTRL_MASK, CTRL_MASK | SHIFT_MASK] {
                unsafe { vkey_session_handle_flags(&mut sess, flags) };
            }
            if clicked {
                unsafe { vkey_session_pointer_moved(&mut sess) };
            }
            unsafe { vkey_session_handle_flags(&mut sess, SHIFT_MASK) };
            let released = unsafe { vkey_session_handle_flags(&mut sess, 0) };
            assert_eq!(released.kind, kind);
        }
    }

    #[test]
    fn a_click_also_prevents_resuming_the_finished_word() {
        let mut sess = session(CompositionStrategy::DirectReplace);
        type_text(&mut sess, "viet ");
        assert!(sess.typing.resumable_text().is_some());
        unsafe { vkey_session_pointer_moved(&mut sess) };
        assert!(sess.typing.resumable_text().is_none());
    }

    /// A new session in `app`, as after a switch of windows, and what the client then answers.
    fn probed_session(app: &str, answer: Option<usize>) -> ClientSession {
        let global = GlobalState::from_snapshot("/nonexistent".into(), ConfigSnapshot::default());
        let mut sess = ClientSession::new(global);
        sess.activate(app);
        probe(&mut sess, answer);
        sess
    }

    fn should_probe(sess: &mut ClientSession, already_probed: bool, key: (u16, &str)) -> bool {
        let chars = CString::new(key.1).unwrap();
        unsafe {
            vkey_session_probe_length(sess, i32::from(already_probed), key.0, chars.as_ptr()) != 0
        }
    }

    /// An ordinary text field answers with its caret, behind some text unless it is at 0.
    fn probe(sess: &mut ClientSession, answer: Option<usize>) {
        assert!(should_probe(sess, false, (0, "a")));
        sess.probed(ClientCaret {
            location: answer,
            selection_len: 0,
            text_before: answer.filter(|at| *at > 0).map(|_| "x"),
        });
    }

    #[test]
    fn a_position_proves_a_caret_only_together_with_the_text_before_it() {
        let app = "test.terminal";
        for (selection_len, text_before) in [(0, None), (0, Some("")), (5, Some("hello"))] {
            let mut sess = probed_session(app, None);
            sess.probed(ClientCaret {
                location: Some(40),
                selection_len,
                text_before,
            });
            assert!(
                !edits_in_place(&mut sess),
                "{selection_len} {text_before:?}"
            );
            assert!(!edits_in_place(&mut probed_session(app, Some(0))));
        }
    }

    #[test]
    fn replacing_selected_text_stays_in_place_where_the_caret_is_proved() {
        let app = "test.selection";
        let mut sess = probed_session(app, Some(3));
        sess.probed(ClientCaret {
            location: Some(4),
            selection_len: 5,
            text_before: Some("n "),
        });
        assert!(edits_in_place(&mut sess));
    }

    #[test]
    fn only_a_key_that_can_begin_a_word_asks_for_the_caret() {
        let mut sess = session(CompositionStrategy::DirectReplace);
        for key in [
            (49, " "),
            (36, "\r"),
            (48, "\t"),
            (51, "\u{7f}"),
            (53, "\u{1b}"),
            (123, "\u{F702}"),
        ] {
            assert!(!should_probe(&mut sess, false, key), "{key:?}");
        }
        assert!(should_probe(&mut sess, false, (0, "a")));
        assert!(should_probe(&mut sess, false, (33, "[")));
    }

    fn edits_in_place(sess: &mut ClientSession) -> bool {
        let action = press(sess, 0, "a");
        sess.typing.reset();
        take_text(action.text);
        action.kind == VKeyActionKind::DirectReplace
    }

    #[test]
    fn position_zero_is_believed_only_from_an_app_that_reported_another() {
        let app = "test.unproven";
        let mut sess = probed_session(app, Some(0));
        assert!(!edits_in_place(&mut sess));
        assert!(should_probe(&mut sess, true, (0, "a")));
        probe(&mut sess, Some(5));
        assert!(edits_in_place(&mut sess));
        assert!(!should_probe(&mut sess, true, (0, "a")));
        // An empty field in the same app, for example after sending a message.
        assert!(edits_in_place(&mut probed_session(app, Some(0))));
    }

    #[test]
    fn a_missing_caret_affects_only_the_word_that_starts_there() {
        let app = "test.no-caret-yet";
        probed_session(app, Some(3));
        let mut sess = probed_session(app, None);
        assert!(!edits_in_place(&mut sess));
        probe(&mut sess, Some(0));
        assert!(edits_in_place(&mut sess));
    }

    #[test]
    fn a_failed_edit_makes_the_app_prove_its_caret_again() {
        let app = "test.failed-edit";
        let mut sess = probed_session(app, Some(3));
        assert!(edits_in_place(&mut sess));
        unsafe { vkey_session_fallback_hidden_preedit(&mut sess) };
        assert!(!edits_in_place(&mut sess));
        assert!(!edits_in_place(&mut probed_session(app, Some(0))));
        assert!(edits_in_place(&mut probed_session(app, Some(7))));
    }

    /// How an app answers the input method, and what it makes of the edits.
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        /// An ordinary text field.
        Editor,
        /// libghostty: no caret, only a mouse selection. Every insertion is appended.
        Ghostty,
        /// xterm.js: a hidden text field that works, and a program that gets only what is added.
        WebTerminal,
        /// Reports the text being composed, but never finished text.
        MarkedOnly,
        /// A web page that takes finished text out of a hidden field and draws it itself.
        EmptiedField,
        /// Ignores a replacement by what the key types, and inserts the key.
        Qt,
    }

    /// Carries out actions the way `VKeyIMKBridge.m` does.
    struct App {
        kind: Kind,
        sess: ClientSession,
        probed: bool,
        field: String,
        /// What the user sees: the text of the field, or what the program in the terminal got.
        output: String,
        /// The word being composed.
        marked: String,
        /// The longest composition so far, in letters.
        longest_marked: usize,
        mouse_selection: Option<&'static str>,
    }

    impl App {
        fn new(kind: Kind, id: &str, strategy: CompositionStrategy) -> Self {
            let mut snap = ConfigSnapshot::default();
            snap.apps.rules.insert(
                id.into(),
                AppRule {
                    strategy,
                    ..AppRule::default()
                },
            );
            let global = GlobalState::from_snapshot("/nonexistent".into(), snap);
            let mut sess = ClientSession::new(global);
            sess.activate(id);
            Self {
                kind,
                sess,
                probed: false,
                field: String::new(),
                output: String::new(),
                marked: String::new(),
                longest_marked: 0,
                mouse_selection: None,
            }
        }

        /// The text of the field as the app reports it.
        fn reported(&self) -> String {
            match self.kind {
                Kind::Ghostty => self.mouse_selection.unwrap_or_default().to_string(),
                Kind::MarkedOnly => self.marked.clone(),
                _ => format!("{}{}", self.field, self.marked),
            }
        }

        fn caret<'a>(&self, reported: &'a str) -> ClientCaret<'a> {
            let (location, selection_len, text) = match (self.kind, self.mouse_selection) {
                (Kind::Ghostty, Some(_)) => (40, reported.len(), reported),
                (Kind::Ghostty, None) => (0, 0, ""),
                _ => (reported.encode_utf16().count(), 0, reported),
            };
            ClientCaret {
                location: Some(location),
                selection_len,
                text_before: (!text.is_empty()).then_some(text),
            }
        }

        fn insert(&mut self, text: &str, replaced: usize) {
            self.marked.clear();
            for _ in 0..replaced {
                self.field.pop();
            }
            self.field.push_str(text);
            if matches!(self.kind, Kind::Editor | Kind::Qt) {
                self.output = self.field.clone();
            } else {
                self.output.push_str(text);
            }
            if self.kind == Kind::EmptiedField {
                self.field.clear();
            }
        }

        fn press(&mut self, code: u16, chars: &str) {
            if should_probe(&mut self.sess, self.probed, (code, chars)) {
                self.probed = true;
                let reported = self.reported();
                let caret = self.caret(&reported);
                self.sess.probed(caret);
            }
            let action = press(&mut self.sess, code, chars);
            let old = take_text(action.expected_old_text).unwrap_or_default();
            let text = take_text(action.text).unwrap_or_default();
            let mut passes = action.pass_key != 0;
            match action.kind {
                VKeyActionKind::PassThrough => {}
                VKeyActionKind::SetMarkedText => {
                    if !old.is_empty() {
                        let reported = self.reported();
                        let plan = plan_replace(self.caret(&reported), &old, false);
                        assert!(matches!(plan, ReplacePlan::Replace { .. }));
                        self.insert("", old.chars().count());
                    }
                    self.longest_marked = self.longest_marked.max(text.chars().count());
                    self.marked = text;
                }
                VKeyActionKind::DirectReplace if !old.is_empty() => {
                    let reported = self.reported();
                    match plan_replace(self.caret(&reported), &old, false) {
                        ReplacePlan::Replace { .. } if self.kind == Kind::Qt && text == chars => {
                            self.insert(chars, 0);
                        }
                        ReplacePlan::Replace { .. } => self.insert(&text, old.chars().count()),
                        plan => {
                            passes = true;
                            if plan == ReplacePlan::Unsupported {
                                self.sess.in_place_edit_failed();
                            } else {
                                self.sess.typing.reset();
                            }
                        }
                    }
                }
                _ => self.insert(&text, 0),
            }
            if passes {
                self.insert(chars, 0);
                if code == 36 && self.kind == Kind::WebTerminal {
                    self.field.clear();
                }
            }
        }

        fn type_text(&mut self, text: &str) {
            for ch in text.chars() {
                self.press(if ch == '\r' { 36 } else { 0 }, &ch.to_string());
            }
        }
    }

    const TYPED: &str = "ww aa as tieengs vieetj \rww aa xin chaof ";
    const SHOWN: &str = "w â á tiếng việt \rw â xin chào ";

    #[test]
    fn typing_reaches_every_kind_of_app() {
        for (kind, id, strategy) in [
            (Kind::Editor, "test.editor", CompositionStrategy::Auto),
            (Kind::Ghostty, "test.ghostty", CompositionStrategy::Auto),
            (
                Kind::WebTerminal,
                "test.web-terminal",
                CompositionStrategy::HiddenPreedit,
            ),
            (
                Kind::WebTerminal,
                "com.stablyai.orca",
                CompositionStrategy::Auto,
            ),
        ] {
            let mut app = App::new(kind, id, strategy);
            app.type_text(TYPED);
            assert_eq!(app.output, SHOWN, "{id}");
        }
    }

    /// Every message of a chat starts in an empty field, and many are only one word long.
    #[test]
    fn a_chat_of_single_words_is_composed_for_one_letter_only() {
        let mut app = App::new(Kind::Editor, "test.chat", CompositionStrategy::Auto);
        for (typed, shown) in [("hello", "hello"), ("ddungs", "đúng"), ("aanf", "ần")] {
            app.type_text(typed);
            assert_eq!(app.output, shown);
            assert!(app.marked.is_empty(), "{typed}: Enter would not be sent");
            assert_eq!(app.longest_marked, 1, "only at the start of the first word");
            app.sess.typing.reset();
            app.field.clear();
        }
        // The app is known now, so nothing is composed any more, also in another window.
        let mut app = App::new(Kind::Editor, "test.chat", CompositionStrategy::Auto);
        app.type_text("ddungs");
        assert_eq!((app.output.as_str(), app.longest_marked), ("đúng", 0));
    }

    #[test]
    fn a_word_goes_on_in_place_whatever_its_letters_become() {
        for (i, (typed, shown)) in [
            ("aa ", "â "),
            ("ww ", "w "),
            ("dd ", "đ "),
            ("as ", "á "),
            ("keep ", "keep "),
            ("nguwowif ", "người "),
            ("a\r", "a\r"),
            ("ko/ddi ", "ko/đi "),
        ]
        .into_iter()
        .enumerate()
        {
            let id = format!("test.goes-on.{i}");
            let mut app = App::new(Kind::Editor, &id, CompositionStrategy::Auto);
            app.type_text(typed);
            assert_eq!(app.output, shown);
        }
    }

    #[test]
    fn a_replacement_that_reads_like_the_key_is_not_ignored() {
        for kind in [Kind::Editor, Kind::Qt] {
            let id = format!("test.like-the-key.{}", kind == Kind::Qt);
            // Known or not, at the start of the field and behind other text.
            for _ in 0..2 {
                for (typed, shown) in [
                    ("ww ", "w "),
                    ("www.vn ", "www.vn "),
                    ("nww ", "nw "),
                    ("xin ww ddaay ", "xin w đây "),
                    ("wwindows ", "windows "),
                    (TYPED, SHOWN),
                ] {
                    let mut app = App::new(kind, &id, CompositionStrategy::Auto);
                    app.type_text(typed);
                    assert_eq!(app.output, shown, "{id}");
                }
            }
        }
    }

    #[test]
    fn an_app_set_to_compose_composes_the_whole_word() {
        let mut app = App::new(
            Kind::Editor,
            "test.set-to-compose",
            CompositionStrategy::HiddenPreedit,
        );
        app.type_text("xin chaof");
        assert_eq!(app.marked, "chào");
    }

    /// The first word can lose its accents, because nothing tells such a field from another before
    /// it is edited. No other word may.
    #[test]
    fn a_field_that_loses_finished_text_costs_one_word_at_most() {
        for (kind, id) in [
            (Kind::MarkedOnly, "test.marked-only"),
            (Kind::EmptiedField, "test.emptied-field"),
        ] {
            let mut app = App::new(kind, id, CompositionStrategy::Auto);
            app.type_text("tieengs vieetj aa ddi ");
            assert!(app.output.ends_with(" việt â đi "), "{}", app.output);
            // The app proves itself in another field, and the focus comes back to this one.
            set_caret_app(id, true);
            app.sess.activate(id);
            app.probed = false;
            app.output.clear();
            app.type_text("vieetj ");
            assert_eq!(app.output, "việt ");
            set_caret_app(id, false);
        }
    }

    #[test]
    fn a_mouse_selection_in_a_terminal_does_not_change_how_it_is_typed_in() {
        let mut app = App::new(
            Kind::Ghostty,
            "test.ghostty-selection",
            CompositionStrategy::Auto,
        );
        app.mouse_selection = Some("some output");
        app.type_text("ww ");
        app.mouse_selection = None;
        app.type_text("ww aa ");
        assert_eq!(app.output, "w w â ");
    }

    fn take_text(ptr: *mut c_char) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(ptr) }
            .to_str()
            .ok()
            .map(String::from);
        unsafe { vkey_action_free(ptr) };
        s
    }

    #[test]
    fn an_unfinished_word_is_settled_by_shortcuts_toggles_and_focus_changes() {
        for (strategy, kind, old, new) in [
            (
                CompositionStrategy::HiddenPreedit,
                VKeyActionKind::CommitText,
                None,
                "keep",
            ),
            (
                CompositionStrategy::DirectReplace,
                VKeyActionKind::DirectReplace,
                Some("kêp"),
                "keep",
            ),
        ] {
            let check = |action: VKeyAction, kind, pass_key| {
                assert_eq!(action.kind, kind);
                assert_eq!(action.pass_key, pass_key);
                assert_eq!(
                    action.replace_utf16_len,
                    old.map_or(0, |o: &str| o.encode_utf16().count())
                );
                assert_eq!(take_text(action.text).as_deref(), Some(new));
                assert_eq!(take_text(action.expected_old_text).as_deref(), old);
            };
            let mut sess = session(strategy);
            type_text(&mut sess, "keep");
            check(sess.handle_key(36, CMD_MASK, "\r", "\r", false), kind, 1);
            type_text(&mut sess, "keep");
            check(unsafe { vkey_session_commit(&mut sess) }, kind, 0);
            type_text(&mut sess, "keep");
            let toggled = sess.handle_key(6, OPT_MASK, "\u{3a9}", "z", false);
            check(toggled, VKeyActionKind::ToggledMode, 0);
        }
    }
}
