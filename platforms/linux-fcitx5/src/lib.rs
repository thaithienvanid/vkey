use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use vkey_adapter::{GlobalState, SessionAction, TextEdit, TypingSession, global};
use vkey_linux_common as linux;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VKeyFcitxActionKind {
    PassThrough = 0,
    UpdatePreedit = 1,
    CommitText = 2,
    DirectReplace = 3,
    ToggledMode = 4,
}

#[repr(C)]
pub struct VKeyFcitxAction {
    pub kind: VKeyFcitxActionKind,
    /// Newly allocated UTF-8 C string (free via `vkey_fcitx_free_str`), or null.
    pub text: *mut c_char,
    /// Number of Unicode scalar values to delete before cursor (used by `DirectReplace`).
    pub delete_surrounding_chars: u32,
    /// Non-zero if the triggering key event should pass through to the client app.
    pub pass_key: c_int,
    /// Non-zero if the client preedit should be rendered with an underline.
    pub show_underline: c_int,
    /// Non-zero if mode is now Vietnamese (meaningful when `kind == ToggledMode`).
    pub is_vietnamese: c_int,
}

impl VKeyFcitxAction {
    fn pass_through() -> Self {
        Self {
            kind: VKeyFcitxActionKind::PassThrough,
            text: std::ptr::null_mut(),
            delete_surrounding_chars: 0,
            pass_key: 1,
            show_underline: 0,
            is_vietnamese: 0,
        }
    }

    fn new(kind: VKeyFcitxActionKind, text: &str, pass_key: bool) -> Self {
        Self {
            kind,
            text: CString::new(text.replace('\0', ""))
                .map(CString::into_raw)
                .unwrap_or(std::ptr::null_mut()),
            pass_key: c_int::from(pass_key),
            ..Self::pass_through()
        }
    }

    fn edit(edit: &TextEdit, pass_key: bool) -> Self {
        match edit {
            TextEdit::Commit(text) => Self::new(VKeyFcitxActionKind::CommitText, text, pass_key),
            TextEdit::Replace { old, new } => Self {
                delete_surrounding_chars: old.chars().count() as u32,
                ..Self::new(VKeyFcitxActionKind::DirectReplace, new, pass_key)
            },
        }
    }

    /// `pass_toggle_key`: the key that toggled the mode still reaches the application.
    fn from_session(action: SessionAction, pass_toggle_key: bool) -> Self {
        match action {
            SessionAction::PassThrough => Self::pass_through(),
            SessionAction::Consume => Self {
                pass_key: 0,
                ..Self::pass_through()
            },
            SessionAction::Compose { text, underline } => Self {
                show_underline: c_int::from(underline),
                ..Self::new(VKeyFcitxActionKind::UpdatePreedit, &text, false)
            },
            SessionAction::Edit { edit, pass_key } => Self::edit(&edit, pass_key),
            SessionAction::Toggled { pending, is_vi } => Self {
                kind: VKeyFcitxActionKind::ToggledMode,
                pass_key: c_int::from(pass_toggle_key),
                is_vietnamese: c_int::from(is_vi),
                ..pending.map_or_else(Self::pass_through, |edit| Self::edit(&edit, false))
            },
        }
    }
}

/// Returns the clipboard as UTF-8, or null if the caller cannot read it. The text must stay valid
/// until the function that got this callback returns.
pub type VKeyReadClipboard =
    Option<unsafe extern "C-unwind" fn(context: *mut c_void) -> *const c_char>;

pub struct FcitxSession {
    session: TypingSession<linux::InPlaceEditor>,
}

impl FcitxSession {
    fn with_global(global: Arc<GlobalState>) -> Self {
        Self {
            session: TypingSession::new(
                global,
                linux::InPlaceEditor::default(),
                linux::wants_direct_replace,
            ),
        }
    }

    fn process_key(
        &mut self,
        keysym: u32,
        state: u32,
        is_release: bool,
        clipboard: impl FnOnce() -> Option<String>,
    ) -> VKeyFcitxAction {
        if linux::is_modifier_keysym(keysym) {
            let mods = linux::modifiers_after(keysym, state, !is_release);
            // The application must still see the modifier being released.
            return VKeyFcitxAction::from_session(self.session.modifiers_changed(mods), true);
        }
        if is_release {
            return VKeyFcitxAction::pass_through();
        }
        let input = linux::key_input(keysym, linux::modifiers(state));
        let action = self
            .session
            .process_key(input, || clipboard().or_else(linux::read_clipboard));
        VKeyFcitxAction::from_session(action, false)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn vkey_fcitx_session_new() -> *mut FcitxSession {
    catch_unwind(|| Box::into_raw(Box::new(FcitxSession::with_global(global()))))
        .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// `ptr` must be null or a pointer returned by `vkey_fcitx_session_new` not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_fcitx_session_free(ptr: *mut FcitxSession) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !ptr.is_null() {
            unsafe {
                drop(Box::from_raw(ptr));
            }
        }
    }));
}

/// # Safety
/// `ptr` must be null or a pointer returned by this library in `VKeyFcitxAction.text`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_fcitx_free_str(ptr: *mut c_char) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !ptr.is_null() {
            unsafe {
                drop(CString::from_raw(ptr));
            }
        }
    }));
}

/// Returns non-zero if the session starts in Vietnamese mode.
///
/// # Safety
/// `ptr` must be a valid session pointer; `app_id` may be null or a valid UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_fcitx_activate(
    ptr: *mut FcitxSession,
    app_id: *const c_char,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(sess) = (unsafe { ptr.as_mut() }) else {
            return 1;
        };
        let app_id = if app_id.is_null() {
            Default::default()
        } else {
            unsafe { CStr::from_ptr(app_id) }.to_string_lossy()
        };
        sess.session.activate(&app_id, false);
        sess.session.field.clear_surrounding();
        c_int::from(sess.session.is_vi())
    }))
    .unwrap_or(1)
}

/// Report the application's text around the caret; null means it is not known. Positions count
/// characters. Only needed when `vkey_fcitx_wants_surrounding` returns non-zero, before a key and
/// before the word is finished in another way.
///
/// # Safety
/// `ptr` must be null or a valid session pointer; `text` may be null or a valid UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_fcitx_set_surrounding(
    ptr: *mut FcitxSession,
    text: *const c_char,
    caret: u32,
    anchor: u32,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let Some(sess) = (unsafe { ptr.as_mut() }) else {
            return;
        };
        if text.is_null() {
            sess.session.field.clear_surrounding();
        } else {
            let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
            sess.session.field.set_surrounding(&text, caret, anchor);
        }
    }));
}

/// # Safety
/// `ptr` must be null or a valid session pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_fcitx_wants_surrounding(ptr: *const FcitxSession) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        unsafe { ptr.as_ref() }.map_or(0, |sess| c_int::from(sess.session.wants_in_place()))
    }))
    .unwrap_or(0)
}

/// Finish the current word because the user switches to another input method.
///
/// # Safety
/// `ptr` must be null or a valid session pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_fcitx_finish(ptr: *mut FcitxSession) -> VKeyFcitxAction {
    catch_unwind(AssertUnwindSafe(|| {
        let sess = unsafe { ptr.as_mut() }?;
        let edit = sess.session.flush();
        sess.session.reset();
        edit.map(|edit| VKeyFcitxAction::edit(&edit, false))
    }))
    .ok()
    .flatten()
    .unwrap_or_else(VKeyFcitxAction::pass_through)
}

/// # Safety
/// `ptr` must be null or a valid session pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_fcitx_reset(ptr: *mut FcitxSession) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(sess) = unsafe { ptr.as_mut() } {
            sess.session.reset();
            sess.session.field.forget_word();
        }
    }));
}

/// `read_clipboard` is called with `context`, and only if a macro needs the clipboard.
///
/// # Safety
/// `ptr` must be null or a valid session pointer, and `read_clipboard` as described there.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_fcitx_process_key(
    ptr: *mut FcitxSession,
    keysym: u32,
    state: u32,
    is_release: c_int,
    read_clipboard: VKeyReadClipboard,
    context: *mut c_void,
) -> VKeyFcitxAction {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(sess) = (unsafe { ptr.as_mut() }) else {
            return VKeyFcitxAction::pass_through();
        };
        sess.process_key(keysym, state, is_release != 0, || {
            let text = unsafe { read_clipboard?(context) };
            (!text.is_null()).then(|| {
                unsafe { CStr::from_ptr(text) }
                    .to_string_lossy()
                    .into_owned()
            })
        })
    }))
    .unwrap_or_else(|_| VKeyFcitxAction::pass_through())
}

/// # Safety
/// `ptr` must be null or a valid session pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_fcitx_toggle_mode(ptr: *mut FcitxSession) -> VKeyFcitxAction {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(sess) = (unsafe { ptr.as_mut() }) else {
            return VKeyFcitxAction::pass_through();
        };
        VKeyFcitxAction::from_session(sess.session.toggle(), false)
    }))
    .unwrap_or_else(|_| VKeyFcitxAction::pass_through())
}

/// # Safety
/// `ptr` must be null or a valid session pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vkey_fcitx_is_vi(ptr: *const FcitxSession) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        unsafe { ptr.as_ref() }.map_or(1, |sess| c_int::from(sess.session.is_vi()))
    }))
    .unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use vkey_config::{CompositionStrategy, ConfigSnapshot};
    use vkey_linux_common::{CONTROL_MASK as FCITX_CTRL, XK_BACKSPACE, XK_ESCAPE, XK_RETURN};

    /// Press or release a key without a clipboard.
    unsafe fn press(ptr: *mut FcitxSession, key: u32, state: u32, up: c_int) -> VKeyFcitxAction {
        unsafe { vkey_fcitx_process_key(ptr, key, state, up, None, std::ptr::null_mut()) }
    }

    fn take_text(ptr: *mut c_char) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(ptr) }
            .to_str()
            .ok()
            .map(String::from);
        unsafe { vkey_fcitx_free_str(ptr) };
        s
    }

    #[test]
    fn ffi_lifecycle_typing_backspace_escape_and_toggle() {
        let sess = Box::into_raw(Box::new(FcitxSession::with_global(
            GlobalState::from_snapshot(
                PathBuf::from("/tmp/vkey-fcitx-test"),
                ConfigSnapshot::default(),
            ),
        )));

        let app = CString::new("org.kde.kate").unwrap();
        let is_vi = unsafe { vkey_fcitx_activate(sess, app.as_ptr()) };
        assert_eq!(is_vi, 1);
        assert_eq!(unsafe { vkey_fcitx_is_vi(sess) }, 1);

        // Type "tieengs" -> "tiếng"
        let mut last_preview = String::new();
        for ch in "tieengs".chars() {
            let act = unsafe { press(sess, ch as u32, 0, 0) };
            assert_eq!(act.kind, VKeyFcitxActionKind::UpdatePreedit);
            assert_eq!(act.pass_key, 0);
            last_preview = take_text(act.text).unwrap_or_default();
        }
        assert_eq!(last_preview, "tiếng");

        // Backspace removes last rendered character -> "tiến"
        let bs = unsafe { press(sess, XK_BACKSPACE, 0, 0) };
        assert_eq!(bs.kind, VKeyFcitxActionKind::UpdatePreedit);
        assert_eq!(take_text(bs.text).as_deref(), Some("tiến"));

        // Escape restores raw keys ("tieens" after Backspace pruning)
        let esc = unsafe { press(sess, XK_ESCAPE, 0, 0) };
        assert_eq!(esc.kind, VKeyFcitxActionKind::UpdatePreedit);
        assert_eq!(take_text(esc.text).as_deref(), Some("tieens"));

        // Space is part of the commit
        let sp = unsafe { press(sess, ' ' as u32, 0, 0) };
        assert_eq!(sp.kind, VKeyFcitxActionKind::CommitText);
        assert_eq!(sp.pass_key, 0);
        assert_eq!(take_text(sp.text).as_deref(), Some("tieens "));

        // Toggle V/E mode via explicit FFI call
        let tog = unsafe { vkey_fcitx_toggle_mode(sess) };
        assert_eq!(tog.kind, VKeyFcitxActionKind::ToggledMode);
        assert_eq!(tog.is_vietnamese, 0);
        assert_eq!(unsafe { vkey_fcitx_is_vi(sess) }, 0);
        take_text(tog.text);

        // English mode passes keys through untouched
        let en = unsafe { press(sess, 'a' as u32, 0, 0) };
        assert_eq!(en.kind, VKeyFcitxActionKind::PassThrough);
        assert_eq!(en.pass_key, 1);

        // Toggle back to Vietnamese and verify finish commits pending preedit
        let tog2 = unsafe { vkey_fcitx_toggle_mode(sess) };
        assert_eq!(tog2.is_vietnamese, 1);
        take_text(tog2.text);

        for ch in "vieetj".chars() {
            let act = unsafe { press(sess, ch as u32, 0, 0) };
            take_text(act.text);
        }
        let deact = unsafe { vkey_fcitx_finish(sess) };
        assert_eq!(deact.kind, VKeyFcitxActionKind::CommitText);
        assert_eq!(take_text(deact.text).as_deref(), Some("việt"));

        unsafe {
            vkey_fcitx_reset(sess);
            vkey_fcitx_session_free(sess);
        }
    }

    #[test]
    fn incomplete_english_restores_on_shortcut_toggle_and_finish() {
        use vkey_config::AppRule;

        // 1. HiddenPreedit
        let sess_hp = Box::into_raw(Box::new(FcitxSession::with_global(
            GlobalState::from_snapshot(
                PathBuf::from("/tmp/vkey-fcitx-test-hp"),
                ConfigSnapshot::default(),
            ),
        )));
        let app = CString::new("org.kde.kate").unwrap();
        unsafe { vkey_fcitx_activate(sess_hp, app.as_ptr()) };

        for ch in "keep".chars() {
            let act = unsafe { press(sess_hp, ch as u32, 0, 0) };
            take_text(act.text);
        }
        let sc_hp = unsafe { press(sess_hp, XK_RETURN, FCITX_CTRL, 0) };
        assert_eq!(sc_hp.kind, VKeyFcitxActionKind::CommitText);
        assert_eq!(sc_hp.pass_key, 1);
        assert_eq!(take_text(sc_hp.text).as_deref(), Some("keep"));

        for ch in "keep".chars() {
            let act = unsafe { press(sess_hp, ch as u32, 0, 0) };
            take_text(act.text);
        }
        let tog_hp = unsafe { vkey_fcitx_toggle_mode(sess_hp) };
        assert_eq!(tog_hp.kind, VKeyFcitxActionKind::ToggledMode);
        assert_eq!(tog_hp.delete_surrounding_chars, 0);
        assert_eq!(take_text(tog_hp.text).as_deref(), Some("keep"));

        // Toggle back to VI and verify finish
        let tog_back = unsafe { vkey_fcitx_toggle_mode(sess_hp) };
        take_text(tog_back.text);
        for ch in "keep".chars() {
            let act = unsafe { press(sess_hp, ch as u32, 0, 0) };
            take_text(act.text);
        }
        let deact_hp = unsafe { vkey_fcitx_finish(sess_hp) };
        assert_eq!(deact_hp.kind, VKeyFcitxActionKind::CommitText);
        assert_eq!(take_text(deact_hp.text).as_deref(), Some("keep"));
        unsafe { vkey_fcitx_session_free(sess_hp) };

        // 2. DirectReplace
        let mut snap_dr = ConfigSnapshot::default();
        snap_dr.apps.rules.insert(
            "org.kde.kate".into(),
            AppRule {
                display_name: None,
                pinned_mode: None,
                strategy: CompositionStrategy::DirectReplace,
                excluded: false,
            },
        );
        let sess_dr = Box::into_raw(Box::new(FcitxSession::with_global(
            GlobalState::from_snapshot(PathBuf::from("/tmp/vkey-fcitx-test-dr"), snap_dr),
        )));
        unsafe {
            vkey_fcitx_activate(sess_dr, app.as_ptr());
            assert_eq!(vkey_fcitx_wants_surrounding(sess_dr), 1);
            vkey_fcitx_set_surrounding(sess_dr, c"".as_ptr(), 0, 0);
        }

        for ch in "keep".chars() {
            let act = unsafe { press(sess_dr, ch as u32, 0, 0) };
            take_text(act.text);
        }
        let sc_dr = unsafe { press(sess_dr, XK_RETURN, FCITX_CTRL, 0) };
        assert_eq!(sc_dr.kind, VKeyFcitxActionKind::DirectReplace);
        assert_eq!(sc_dr.delete_surrounding_chars, 3);
        assert_eq!(sc_dr.pass_key, 1);
        assert_eq!(take_text(sc_dr.text).as_deref(), Some("keep"));

        for ch in "keep".chars() {
            let act = unsafe { press(sess_dr, ch as u32, 0, 0) };
            take_text(act.text);
        }
        let tog_dr = unsafe { vkey_fcitx_toggle_mode(sess_dr) };
        assert_eq!(tog_dr.kind, VKeyFcitxActionKind::ToggledMode);
        assert_eq!(tog_dr.delete_surrounding_chars, 3);
        assert_eq!(take_text(tog_dr.text).as_deref(), Some("keep"));

        let tog_back_dr = unsafe { vkey_fcitx_toggle_mode(sess_dr) };
        take_text(tog_back_dr.text);
        for ch in "keep".chars() {
            let act = unsafe { press(sess_dr, ch as u32, 0, 0) };
            take_text(act.text);
        }
        let deact_dr = unsafe { vkey_fcitx_finish(sess_dr) };
        assert_eq!(deact_dr.kind, VKeyFcitxActionKind::DirectReplace);
        assert_eq!(deact_dr.delete_surrounding_chars, 3);
        assert_eq!(take_text(deact_dr.text).as_deref(), Some("keep"));
        unsafe { vkey_fcitx_session_free(sess_dr) };
    }

    fn session_with_clipboard_macro() -> FcitxSession {
        let mut snapshot = ConfigSnapshot::default();
        snapshot.macros.enabled = true;
        snapshot.macros.entries = vec![vkey_config::MacroEntry {
            trigger: "cb".into(),
            expansion: "<{clipboard}>".into(),
            enabled: true,
        }];
        FcitxSession::with_global(GlobalState::from_snapshot("/nonexistent".into(), snapshot))
    }

    #[test]
    fn a_macro_asks_the_caller_for_the_clipboard() {
        unsafe extern "C-unwind" fn read(context: *mut c_void) -> *const c_char {
            unsafe { *context.cast::<u32>() += 1 };
            c"Tiếng Việt".as_ptr()
        }
        let mut sess = session_with_clipboard_macro();
        let mut calls = 0u32;
        let mut texts = Vec::new();
        for ch in "a cb ".chars() {
            let context = (&raw mut calls).cast();
            let act =
                unsafe { vkey_fcitx_process_key(&mut sess, ch.into(), 0, 0, Some(read), context) };
            texts.push(take_text(act.text).unwrap_or_default());
        }
        assert_eq!(texts.last().unwrap(), "<Tiếng Việt> ");
        assert_eq!(calls, 1, "only the macro reads it");
    }

    #[test]
    fn a_panic_does_not_reach_fcitx() {
        unsafe extern "C-unwind" fn panics(_: *mut c_void) -> *const c_char {
            panic!("expected by this test")
        }
        let mut sess = session_with_clipboard_macro();
        let mut press = |ch: char| unsafe {
            vkey_fcitx_process_key(
                &mut sess,
                ch.into(),
                0,
                0,
                Some(panics),
                std::ptr::null_mut(),
            )
        };
        for ch in "cb".chars() {
            take_text(press(ch).text);
        }
        let act = press(' ');
        assert_eq!(act.kind, VKeyFcitxActionKind::PassThrough);
        assert_eq!((act.pass_key, act.text), (1, std::ptr::null_mut()));
        assert_eq!(
            take_text(press('a').text).as_deref(),
            Some("a"),
            "typing goes on"
        );

        // Fcitx5 asks for the rule of an app when it gets the focus.
        let rule = |_: &vkey_config::AppsConfig, app: &str| {
            assert_ne!(app, "bad-app", "expected by this test");
            false
        };
        let global = GlobalState::from_snapshot("/nonexistent".into(), ConfigSnapshot::default());
        let mut sess = FcitxSession {
            session: TypingSession::new(global, linux::InPlaceEditor::default(), rule),
        };
        assert_eq!(
            unsafe { vkey_fcitx_activate(&mut sess, c"bad-app".as_ptr()) },
            1
        );
    }
}
