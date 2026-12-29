use crate::display_attribute;
use crate::guids::GUID_VKEY_COMPARTMENT_MODE;
use crate::language_bar::LanguageBarButton;
use crate::settings_app;
use crate::win_core::{
    CaretPosition, ContextPolicy, WinKeyEvent, WinSession, classify_windows_exe, clipboard_text,
    first_char, is_modifier_vk, is_sensitive_input_scope, mode_from_compartment,
    mode_to_compartment,
};
use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::LazyLock;
use vkey_adapter::{Modifiers, SessionAction, TextEdit, global};
use vkey_config::InputMode;
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, FALSE, HGLOBAL, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Variant::{VARIANT, VT_I4, VT_UNKNOWN};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, GetKeyboardState, ToUnicodeEx, VK_CONTROL, VK_LWIN, VK_MENU, VK_PACKET,
    VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
use windows::Win32::UI::TextServices::{
    CLSID_TF_CategoryMgr, GUID_COMPARTMENT_EMPTYCONTEXT, GUID_COMPARTMENT_KEYBOARD_DISABLED,
    GUID_PROP_ATTRIBUTE, GUID_PROP_INPUTSCOPE, IEnumTfDisplayAttributeInfo,
    INSERT_TEXT_AT_SELECTION_FLAGS, ITfCategoryMgr, ITfCompartment, ITfCompartmentEventSink,
    ITfCompartmentEventSink_Impl, ITfCompartmentMgr, ITfComposition, ITfCompositionSink,
    ITfCompositionSink_Impl, ITfContext, ITfContextComposition, ITfDisplayAttributeInfo,
    ITfDisplayAttributeProvider, ITfDisplayAttributeProvider_Impl, ITfDocumentMgr, ITfEditSession,
    ITfEditSession_Impl, ITfFnConfigure, ITfFnConfigure_Impl, ITfFunction, ITfFunction_Impl,
    ITfInputScope, ITfInsertAtSelection, ITfKeyEventSink, ITfKeyEventSink_Impl, ITfKeystrokeMgr,
    ITfRange, ITfSource, ITfTextInputProcessor, ITfTextInputProcessor_Impl,
    ITfTextInputProcessorEx, ITfTextInputProcessorEx_Impl, ITfThreadMgr, ITfThreadMgrEventSink,
    ITfThreadMgrEventSink_Impl, InputScope, TF_AE_NONE, TF_ANCHOR_END, TF_ANCHOR_START,
    TF_CONTEXT_EDIT_CONTEXT_FLAGS, TF_DEFAULT_SELECTION, TF_ES_ASYNCDONTCARE, TF_ES_READ,
    TF_ES_READWRITE, TF_ES_SYNC, TF_IAS_QUERYONLY, TF_INVALID_COOKIE, TF_SD_READONLY, TF_SELECTION,
    TF_SELECTIONSTYLE, TF_SS_TRANSITORY,
};
use windows_core::{
    BOOL, BSTR, ComObject, GUID, IUnknown, IUnknownImpl, Interface, Ref, Result as WinResult,
    implement,
};

const CF_UNICODETEXT: u32 = 13;

/// Every COM entry point runs through this: the DLL lives inside other applications, and a panic
/// must never unwind into (or abort) the host.
pub(crate) fn guard<T>(on_panic: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(on_panic)
}

/// Return true if Windows reports a fullscreen Direct3D/exclusive game (protects WASD keys).
fn is_fullscreen_d3d_game() -> bool {
    unsafe {
        SHQueryUserNotificationState().is_ok_and(|state| state == QUNS_RUNNING_D3D_FULL_SCREEN)
    }
}

/// Detect the current in-process host executable name and whether it defaults to English.
fn current_host_app_info() -> (String, bool) {
    static PATH: LazyLock<String> =
        LazyLock::new(|| crate::dll::module_path(None).unwrap_or_default());
    classify_windows_exe(&PATH, is_fullscreen_d3d_game())
}

/// Read UTF-16 text from the Windows clipboard lazily (only for `{clipboard}` macros).
fn read_windows_clipboard() -> Option<String> {
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let result = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
            let hglobal = HGLOBAL(handle.0);
            let ptr = GlobalLock(hglobal) as *const u16;
            if ptr.is_null() {
                return None;
            }
            // Not every program ends its text with a zero, so never read past the block.
            let units = (GlobalSize(hglobal) / size_of::<u16>()).min(32_768);
            let text = clipboard_text(std::slice::from_raw_parts(ptr, units));
            let _ = GlobalUnlock(hglobal);
            Some(text)
        })();
        let _ = CloseClipboard();
        result
    }
}

/// Read current keyboard modifiers and translate a VK + lparam into a `WinKeyEvent`.
fn build_key_event(wparam: WPARAM, lparam: LPARAM, is_key_up: bool) -> WinKeyEvent {
    let vk = (wparam.0 & 0xffff) as u16;
    let scan_code = ((lparam.0 >> 16) & 0xff) as u32;
    let mut kb_state = [0u8; 256];
    unsafe {
        let _ = GetKeyboardState(&mut kb_state);
    }

    let is_down = |k: u16| (kb_state[k as usize] & 0x80) != 0;
    let mut mods = Modifiers {
        ctrl: is_down(VK_CONTROL.0),
        shift: is_down(VK_SHIFT.0),
        alt: is_down(VK_MENU.0),
        super_key: is_down(VK_LWIN.0) || is_down(VK_RWIN.0),
    };

    // Reflect key-up transition immediately for modifier keys so release-only tap triggers accurately.
    if is_modifier_vk(vk) {
        let pressed = !is_key_up;
        match vk {
            0x10 | 0xA0 | 0xA1 => mods.shift = pressed,
            0x11 | 0xA2 | 0xA3 => mods.ctrl = pressed,
            0x12 | 0xA4 | 0xA5 => mods.alt = pressed,
            0x5B | 0x5C => mods.super_key = pressed,
            _ => {}
        }
    }

    let mut is_dead_key = false;
    // `VK_PACKET` carries text injected by other programs (password managers, emoji pickers);
    // it must arrive exactly as sent.
    let ch = if is_key_up || is_modifier_vk(vk) || vk == VK_PACKET.0 {
        None
    } else {
        let mut buf = [0u16; 8];
        let hkl = unsafe { GetKeyboardLayout(0) };
        // Flag 0x04 preserves dead-key state on Windows 10+.
        let count = unsafe {
            ToUnicodeEx(
                u32::from(vk),
                scan_code,
                &kb_state,
                &mut buf,
                0x04,
                Some(hkl),
            )
        };
        is_dead_key = count < 0;
        if count > 0 {
            first_char(&buf[..count as usize])
        } else {
            None
        }
    };

    WinKeyEvent {
        vk,
        ch,
        is_dead_key,
        is_key_up,
        // Bit 30: the key was down before this message.
        is_repeat: !is_key_up && lparam.0 & (1 << 30) != 0,
        mods,
    }
}

fn variant_i32(value: &VARIANT) -> Option<i32> {
    unsafe {
        let inner = &value.Anonymous.Anonymous;
        (inner.vt == VT_I4).then(|| inner.Anonymous.lVal)
    }
}

fn variant_unknown(value: &VARIANT) -> Option<IUnknown> {
    unsafe {
        let inner = &value.Anonymous.Anonymous;
        if inner.vt == VT_UNKNOWN {
            (*inner.Anonymous.punkVal).clone()
        } else {
            None
        }
    }
}

fn compartment_is_set(mgr: &ITfCompartmentMgr, guid: &GUID) -> bool {
    unsafe { mgr.GetCompartment(guid).and_then(|c| c.GetValue()) }
        .ok()
        .and_then(|v| variant_i32(&v))
        .is_some_and(|v| v != 0)
}

type CompositionSlot = Rc<RefCell<Option<ITfComposition>>>;

enum EditOp {
    /// Show `text` as the composition, starting one if needed.
    Compose {
        text: String,
        /// Atom of the display attribute that says how the text is drawn.
        attribute: Option<u32>,
    },
    /// Replace the composition with `text` and end it; insert at the caret if there is none.
    Commit(String),
    /// End the composition, keeping its text.
    Finish,
    /// Replace `old` directly before the caret with `new`, or fail without editing anything.
    Replace { old: String, new: String },
    /// Compare the text before the caret with `word`.
    Locate {
        word: String,
        position: Rc<Cell<CaretPosition>>,
    },
    /// Report whether the caret is in a password or PIN field.
    ReadInputScopes(Rc<Cell<bool>>),
}

impl From<TextEdit> for EditOp {
    fn from(edit: TextEdit) -> Self {
        match edit {
            TextEdit::Commit(text) => Self::Commit(text),
            TextEdit::Replace { old, new } => Self::Replace { old, new },
        }
    }
}

#[implement(ITfEditSession, Agile = false)]
struct VKeyEditSession {
    context: ITfContext,
    composition: CompositionSlot,
    composition_sink: ITfCompositionSink,
    op: EditOp,
    /// Set once the session has run: did it do its job?
    outcome: Rc<Cell<Option<bool>>>,
}

// SAFETY: TSF text services live in a single-threaded apartment (`ThreadingModel` in `dll.rs`), and
// `Agile = false` keeps COM from handing the object to another one. Only that thread uses it.
unsafe impl Send for VKeyEditSession {}
// SAFETY: as above.
unsafe impl Sync for VKeyEditSession {}

/// The current selection; an empty range at the caret when nothing is selected.
fn selection(context: &ITfContext, ec: u32) -> WinResult<ITfRange> {
    let mut sel = [TF_SELECTION::default()];
    let mut fetched = 0u32;
    unsafe {
        context.GetSelection(ec, TF_DEFAULT_SELECTION, &mut sel, &mut fetched)?;
        std::mem::ManuallyDrop::take(&mut sel[0].range)
    }
    .filter(|_| fetched > 0)
    .ok_or_else(|| E_FAIL.into())
}

fn set_caret_after(context: &ITfContext, ec: u32, range: &ITfRange) -> WinResult<()> {
    unsafe {
        let caret = range.Clone()?;
        caret.Collapse(ec, TF_ANCHOR_END)?;
        let mut sel = [TF_SELECTION {
            range: std::mem::ManuallyDrop::new(Some(caret)),
            style: TF_SELECTIONSTYLE {
                ase: TF_AE_NONE,
                fInterimChar: FALSE,
            },
        }];
        let result = context.SetSelection(ec, &sel);
        std::mem::ManuallyDrop::drop(&mut sel[0].range);
        result
    }
}

impl VKeyEditSession {
    // `composition` is never borrowed across a COM call: applications may re-enter the text
    // service (`OnCompositionTerminated`, focus changes) from inside any of them.

    fn compose(&self, ec: u32, text: &str, attribute: Option<u32>) -> WinResult<()> {
        let existing = self.composition.borrow().clone();
        let composition = match existing {
            Some(c) => c,
            None => {
                let insert: ITfInsertAtSelection = self.context.cast()?;
                let range = unsafe { insert.InsertTextAtSelection(ec, TF_IAS_QUERYONLY, &[])? };
                let manager: ITfContextComposition = self.context.cast()?;
                let started =
                    unsafe { manager.StartComposition(ec, &range, &self.composition_sink)? };
                let _previous = self.composition.replace(Some(started.clone()));
                started
            }
        };
        let utf16: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let range = composition.GetRange()?;
            range.SetText(ec, 0, &utf16)?;
            // New text carries no attribute, so the style is applied on every update. Without
            // one, applications draw their default underline.
            if let Some(atom) = attribute
                && let Ok(property) = self.context.GetProperty(&GUID_PROP_ATTRIBUTE)
            {
                let _ = property.SetValue(ec, &range, &VARIANT::from(atom as i32));
            }
            let _ = set_caret_after(&self.context, ec, &range);
        }
        Ok(())
    }

    fn commit(&self, ec: u32, text: &str) -> WinResult<()> {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let existing = self.composition.borrow_mut().take();
        if let Some(composition) = existing {
            let written = unsafe {
                composition.GetRange().and_then(|range| {
                    range.SetText(ec, 0, &utf16)?;
                    self.clear_attribute(ec, &range);
                    let _ = set_caret_after(&self.context, ec, &range);
                    Ok(())
                })
            };
            unsafe {
                let _ = composition.EndComposition(ec);
            }
            return written;
        }
        if utf16.is_empty() {
            return Ok(());
        }
        let insert: ITfInsertAtSelection = self.context.cast()?;
        let range =
            unsafe { insert.InsertTextAtSelection(ec, INSERT_TEXT_AT_SELECTION_FLAGS(0), &utf16)? };
        let _ = set_caret_after(&self.context, ec, &range);
        Ok(())
    }

    /// End the composition, keeping its text.
    fn finish(&self, ec: u32) -> WinResult<()> {
        let existing = self.composition.borrow_mut().take();
        let Some(composition) = existing else {
            return Ok(());
        };
        unsafe {
            if let Ok(range) = composition.GetRange() {
                self.clear_attribute(ec, &range);
            }
            composition.EndComposition(ec)
        }
    }

    /// Finished text must not keep the style of a composition.
    fn clear_attribute(&self, ec: u32, range: &ITfRange) {
        unsafe {
            if let Ok(property) = self.context.GetProperty(&GUID_PROP_ATTRIBUTE) {
                let _ = property.Clear(ec, range);
            }
        }
    }

    /// The range before `range`, up to `len` code units long, and its text.
    fn text_before(
        &self,
        ec: u32,
        range: &ITfRange,
        len: usize,
    ) -> WinResult<(ITfRange, Vec<u16>)> {
        unsafe {
            let before = range.Clone()?;
            before.Collapse(ec, TF_ANCHOR_START)?;
            let mut shifted = 0i32;
            before.ShiftStart(ec, -(len as i32), &mut shifted, std::ptr::null())?;
            let mut text = vec![0u16; len];
            let mut read = 0u32;
            before.GetText(ec, 0, &mut text, &mut read)?;
            text.truncate(read as usize);
            Ok((before, text))
        }
    }

    fn replace(&self, ec: u32, old: &str, new: &str) -> WinResult<()> {
        let old: Vec<u16> = old.encode_utf16().collect();
        let new: Vec<u16> = new.encode_utf16().collect();
        let range = selection(&self.context, ec)?;
        unsafe {
            if !old.is_empty() {
                // Verify the text before the caret so that text after a click or an edit by the
                // application is never overwritten. A selection, such as an inline
                // autocompletion, starts at the caret and is replaced along with it.
                let (before, text) = self.text_before(ec, &range, old.len())?;
                if text != old {
                    return Err(E_FAIL.into());
                }
                range.ShiftStartToRange(ec, &before, TF_ANCHOR_START)?;
            }
            range.SetText(ec, 0, &new)?;
        }
        let _ = set_caret_after(&self.context, ec, &range);
        Ok(())
    }

    fn locate(&self, ec: u32, word: &str) -> WinResult<CaretPosition> {
        let word: Vec<u16> = word.encode_utf16().collect();
        let range = selection(&self.context, ec)?;
        let has_selection = !unsafe { range.IsEmpty(ec)? }.as_bool();
        let (_, before) = self.text_before(ec, &range, word.len())?;
        Ok(CaretPosition::compare(&before, &word, has_selection))
    }

    fn has_sensitive_scope(&self, ec: u32) -> WinResult<bool> {
        let range = selection(&self.context, ec)?;
        let value = unsafe {
            self.context
                .GetAppProperty(&GUID_PROP_INPUTSCOPE)?
                .GetValue(ec, &range)?
        };
        let Some(unknown) = variant_unknown(&value) else {
            return Ok(false);
        };
        let scope: ITfInputScope = unknown.cast()?;
        let mut scopes: *mut InputScope = std::ptr::null_mut();
        let mut count = 0u32;
        unsafe {
            scope.GetInputScopes(&mut scopes, &mut count)?;
            if scopes.is_null() {
                return Ok(false);
            }
            let sensitive = std::slice::from_raw_parts(scopes, count as usize)
                .iter()
                .any(|s| is_sensitive_input_scope(s.0));
            CoTaskMemFree(Some(scopes as *const _));
            Ok(sensitive)
        }
    }
}

impl ITfEditSession_Impl for VKeyEditSession_Impl {
    fn DoEditSession(&self, ec: u32) -> WinResult<()> {
        self.outcome.set(Some(false));
        guard(Err(E_FAIL.into()), || {
            match &self.op {
                EditOp::Compose { text, attribute } => self.compose(ec, text, *attribute)?,
                EditOp::Commit(text) => self.commit(ec, text)?,
                EditOp::Finish => self.finish(ec)?,
                EditOp::Replace { old, new } => self.replace(ec, old, new)?,
                EditOp::Locate { word, position } => position.set(self.locate(ec, word)?),
                EditOp::ReadInputScopes(sensitive) => {
                    sensitive.set(self.has_sensitive_scope(ec)?);
                }
            }
            self.outcome.set(Some(true));
            Ok(())
        })
    }
}

struct ServiceInner {
    thread_mgr: Option<ITfThreadMgr>,
    client_id: u32,
    thread_mgr_sink_cookie: u32,
    /// Shared V/E mode compartment and the cookie of our change sink.
    mode_compartment: Option<(ITfCompartment, u32)>,
    /// This service is writing the shared mode.
    is_publishing_mode: bool,
    /// V/E button in the taskbar.
    indicator: Option<ComObject<LanguageBarButton>>,
    /// Context that received the last key; a pending word belongs to it.
    context: Option<ITfContext>,
    /// Registered atoms of the (underlined, plain) composition styles.
    attribute_atoms: Option<(u32, u32)>,
    session: WinSession,
}

#[implement(
    ITfTextInputProcessorEx,
    ITfTextInputProcessor,
    ITfKeyEventSink,
    ITfCompositionSink,
    ITfThreadMgrEventSink,
    ITfCompartmentEventSink,
    ITfDisplayAttributeProvider,
    ITfFnConfigure,
    ITfFunction,
    Agile = false
)]
pub struct TextService {
    /// Never borrowed across a COM call; see `with_inner`.
    inner: RefCell<ServiceInner>,
    /// Shared by all edits of one word. The next word gets a slot of its own.
    composition: RefCell<CompositionSlot>,
}

// SAFETY: TSF text services live in a single-threaded apartment (`ThreadingModel` in `dll.rs`), and
// `Agile = false` keeps COM from handing the object to another one. Only that thread uses it.
unsafe impl Send for TextService {}
// SAFETY: as above.
unsafe impl Sync for TextService {}

impl TextService {
    pub fn new() -> Self {
        crate::dll::pin_module();
        crate::dll::inc_dll_objects();
        Self {
            inner: RefCell::new(ServiceInner {
                thread_mgr: None,
                client_id: 0,
                thread_mgr_sink_cookie: TF_INVALID_COOKIE,
                mode_compartment: None,
                is_publishing_mode: false,
                indicator: None,
                context: None,
                attribute_atoms: None,
                session: WinSession::new(global()),
            }),
            composition: RefCell::default(),
        }
    }

    /// Access the service state. Returns `None` if a re-entrant call arrives while it is in use
    /// (reading the clipboard can dispatch messages), in which case the event is ignored.
    fn with_inner<R>(&self, f: impl FnOnce(&mut ServiceInner) -> R) -> Option<R> {
        self.inner
            .try_borrow_mut()
            .ok()
            .map(|mut inner| f(&mut inner))
    }
}

impl Drop for TextService {
    fn drop(&mut self) {
        crate::dll::dec_dll_objects();
    }
}

impl TextService_Impl {
    /// Run an edit session and report whether it did its job. Compositions may fall back to an
    /// asynchronous session; everything else needs the answer now.
    fn request_edit(&self, context: &ITfContext, op: EditOp) -> bool {
        let slot = self.composition.borrow().clone();
        self.request_edit_of(&slot, context, op)
    }

    /// Take the composition away from all edits of the word, also those still waiting. The caller
    /// releases it outside any borrow, as that is a COM call.
    fn forget_composition(&self) -> Option<ITfComposition> {
        let slot = self.composition.borrow().clone();
        slot.take()
    }

    /// [`Self::request_edit`] for the composition in `slot`.
    fn request_edit_of(&self, slot: &CompositionSlot, context: &ITfContext, op: EditOp) -> bool {
        let Some(client_id) = self.with_inner(|i| i.client_id) else {
            return false;
        };
        let may_defer = matches!(
            op,
            EditOp::Compose { .. } | EditOp::Commit(_) | EditOp::Finish
        );
        let access = if matches!(op, EditOp::ReadInputScopes(_) | EditOp::Locate { .. }) {
            TF_ES_READ
        } else {
            TF_ES_READWRITE
        };
        let outcome = Rc::new(Cell::new(None));
        let edit_session: ITfEditSession = VKeyEditSession {
            context: context.clone(),
            composition: Rc::clone(slot),
            composition_sink: self.to_interface(),
            op,
            outcome: Rc::clone(&outcome),
        }
        .into();

        let request = |mode: TF_CONTEXT_EDIT_CONTEXT_FLAGS| unsafe {
            context.RequestEditSession(client_id, &edit_session, mode | access)
        };
        let _ = request(TF_ES_SYNC);
        match outcome.get() {
            Some(succeeded) => succeeded,
            // The application granted no synchronous lock, so nothing has run yet.
            None => may_defer && request(TF_ES_ASYNCDONTCARE).is_ok_and(|hr| hr.is_ok()),
        }
    }

    fn attribute_atom(&self, show_underline: bool) -> Option<u32> {
        let cached = self.with_inner(|i| i.attribute_atoms).flatten();
        let atoms = cached.or_else(|| {
            let manager: ITfCategoryMgr =
                unsafe { CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER) }
                    .ok()?;
            let register = |show_underline| unsafe {
                manager.RegisterGUID(&display_attribute::attribute_guid(show_underline))
            };
            let atoms = (register(true).ok()?, register(false).ok()?);
            self.with_inner(|i| i.attribute_atoms = Some(atoms));
            Some(atoms)
        })?;
        Some(if show_underline { atoms.0 } else { atoms.1 })
    }

    fn apply_edit(&self, context: &ITfContext, edit: TextEdit) -> bool {
        self.request_edit(context, edit.into())
    }

    fn locate(&self, context: &ITfContext, word: String) -> CaretPosition {
        let position = Rc::new(Cell::new(CaretPosition::Unknown));
        let op = EditOp::Locate {
            word,
            position: Rc::clone(&position),
        };
        self.request_edit(context, op);
        position.get()
    }

    /// TSF does not report clicks. Before a word in place is touched again, end it if the caret
    /// has left it. Returns whether the word was ended.
    fn end_word_if_caret_left(&self, context: &ITfContext) -> bool {
        let Some(word) = self.with_inner(|i| i.session.word_in_place()).flatten() else {
            return false;
        };
        let position = self.locate(context, word);
        self.with_inner(|i| i.session.caret_is(position));
        !matches!(position, CaretPosition::AfterWord { .. })
    }

    /// Finish the word being typed in the document it belongs to. TSF does not end a
    /// composition when focus moves, so without this the text would stay in composition.
    fn finish_word(&self) {
        if let Some(context) = self.with_inner(|i| i.context.clone()).flatten() {
            self.end_word_if_caret_left(&context);
        }
        let Some((edit, context)) = self.with_inner(|i| (i.session.flush(), i.context.take()))
        else {
            return;
        };
        // The edits may run later, when the next word has begun, and after others of this word that
        // still wait: they all keep the slot of the composition that they must end.
        let slot = self.composition.replace(CompositionSlot::default());
        let Some(context) = context else {
            return;
        };
        let ends_composition = matches!(edit, Some(TextEdit::Commit(_)));
        if let Some(edit) = edit {
            self.request_edit_of(&slot, &context, edit.into());
        }
        let is_composing = slot.borrow().is_some();
        if is_composing && !ends_composition {
            self.request_edit_of(&slot, &context, EditOp::Finish);
        }
    }

    fn read_shared_mode(&self) -> Option<InputMode> {
        let compartment = self
            .with_inner(|i| i.mode_compartment.as_ref().map(|(c, _)| c.clone()))
            .flatten()?;
        let value = unsafe { compartment.GetValue() }.ok()?;
        variant_i32(&value).and_then(mode_from_compartment)
    }

    /// Tell the other applications the shared mode, which a switch here may have left alone.
    fn publish_mode(&self) {
        let mode = global().global_mode();
        let Some((compartment, client_id)) = self
            .with_inner(|i| {
                let (compartment, _) = i.mode_compartment.as_ref()?;
                i.is_publishing_mode = true;
                Some((compartment.clone(), i.client_id))
            })
            .flatten()
        else {
            return;
        };
        unsafe {
            let _ = compartment.SetValue(client_id, &VARIANT::from(mode_to_compartment(mode)));
        }
        self.with_inner(|i| i.is_publishing_mode = false);
    }

    /// Show the mode in the taskbar; does nothing while it is unchanged.
    fn update_indicator(&self) {
        if let Some((Some(indicator), mode)) =
            self.with_inner(|i| (i.indicator.clone(), i.session.mode()))
        {
            indicator.set_mode(mode);
        }
    }

    /// The user chose the other mode in the taskbar.
    fn toggle_from_indicator(&self) {
        self.finish_word();
        // Nothing changes in an excluded application, so there is nothing to tell the others.
        if let Some(SessionAction::Toggled { .. }) = self.with_inner(|i| i.session.toggle()) {
            self.publish_mode();
            self.update_indicator();
        }
    }

    fn refresh_focus(&self) {
        self.finish_word();
        let shared = self.read_shared_mode();
        let (app_id, prefers_en) = current_host_app_info();
        self.with_inner(|i| {
            if let Some(mode) = shared {
                i.session.apply_shared_mode(mode);
            }
            i.session.activate(&app_id, prefers_en);
        });
        self.update_indicator();
    }

    fn leave_focus(&self) {
        self.finish_word();
        self.with_inner(|i| i.session.reset());
    }

    /// Track the context that receives keys and what it allows. Browsers keep one context for all
    /// fields of a page, so the policy is read again at the start of every word.
    fn sync_context(&self, context: &ITfContext) {
        let Some((is_same, is_composing, is_vi, thread_mgr)) = self.with_inner(|i| {
            (
                i.context.as_ref() == Some(context),
                i.session.is_composing(),
                i.session.is_vi(),
                i.thread_mgr.clone(),
            )
        }) else {
            return;
        };
        if is_same && (is_composing || !is_vi) {
            return;
        }
        if !is_same {
            self.finish_word();
        }

        let status = unsafe { context.GetStatus() }.unwrap_or_default();
        let is_disabled = [
            context.cast::<ITfCompartmentMgr>().ok(),
            thread_mgr.and_then(|tm| tm.cast::<ITfCompartmentMgr>().ok()),
        ]
        .iter()
        .flatten()
        .any(|mgr| {
            compartment_is_set(mgr, &GUID_COMPARTMENT_KEYBOARD_DISABLED)
                || compartment_is_set(mgr, &GUID_COMPARTMENT_EMPTYCONTEXT)
        });
        let sensitive = Rc::new(Cell::new(false));
        self.request_edit(context, EditOp::ReadInputScopes(Rc::clone(&sensitive)));

        let policy = ContextPolicy {
            blocked: is_disabled
                || sensitive.get()
                || (status.dwDynamicFlags & TF_SD_READONLY) != 0,
            transitory: (status.dwStaticFlags & TF_SS_TRANSITORY) != 0,
        };
        // What was there before is released outside the borrow, as that is a COM call. The same goes
        // for the other places that store an interface.
        let _previous = self.with_inner(|i| {
            i.session.set_context_policy(policy);
            i.context.replace(context.clone())
        });
    }

    fn test_key(&self, context: Option<&ITfContext>, ev: WinKeyEvent) -> BOOL {
        if let Some(context) = context
            && !ev.is_key_up
            && !is_modifier_vk(ev.vk)
        {
            self.sync_context(context);
        }
        let is_wanted = self.with_inner(|i| i.session.test_key(ev)).unwrap_or(false);
        // The session picks up changed settings here, which can change the mode.
        self.update_indicator();
        is_wanted.into()
    }

    /// Process a key and carry out its edit. Returns whether the key was consumed.
    fn handle_key(&self, context: &ITfContext, ev: WinKeyEvent) -> bool {
        // Normally done by the preceding `OnTestKeyDown`, which an application may skip.
        if self.with_inner(|i| i.context.as_ref() != Some(context)) == Some(true) {
            self.sync_context(context);
        } else if self.end_word_if_caret_left(context) {
            // The caret may be in another field of the same page now.
            self.sync_context(context);
        }
        if let Some(text) = self.with_inner(|i| i.session.text_to_resume(ev)).flatten() {
            let found = self.locate(context, text)
                == CaretPosition::AfterWord {
                    has_selection: false,
                };
            self.with_inner(|i| i.session.set_can_resume(found));
        }
        let action = self
            .with_inner(|i| i.session.process_key(ev, read_windows_clipboard))
            .unwrap_or(SessionAction::PassThrough);

        match action {
            SessionAction::PassThrough => false,
            SessionAction::Consume => true,
            SessionAction::Compose { text, underline } => {
                let op = if text.is_empty() {
                    EditOp::Commit(text)
                } else {
                    EditOp::Compose {
                        text,
                        attribute: self.attribute_atom(underline),
                    }
                };
                let done = self.request_edit(context, op);
                if !done {
                    // The application refuses compositions: let the key through as typed.
                    let _refused = self.forget_composition();
                    self.with_inner(|i| i.session.reset());
                }
                done
            }
            SessionAction::Edit { edit, pass_key } => {
                let is_in_place = matches!(edit, TextEdit::Replace { .. });
                let done = self.apply_edit(context, edit);
                if !done && is_in_place {
                    self.with_inner(|i| i.session.in_place_edit_failed());
                }
                done && !pass_key
            }
            SessionAction::Toggled { pending, .. } => {
                if let Some(edit) = pending {
                    self.apply_edit(context, edit);
                }
                self.publish_mode();
                self.update_indicator();
                true
            }
        }
    }

    fn activate_internal(&self, thread_mgr: Option<&ITfThreadMgr>, tid: u32) -> WinResult<()> {
        let Some(tm) = thread_mgr else {
            return Err(E_INVALIDARG.into());
        };
        let _previous = self.with_inner(|i| {
            i.client_id = tid;
            i.thread_mgr.replace(tm.clone())
        });

        // Keystrokes
        let key_sink: ITfKeyEventSink = self.to_interface();
        unsafe {
            tm.cast::<ITfKeystrokeMgr>()?
                .AdviseKeyEventSink(tid, &key_sink, true)?;
        }

        // Focus changes between documents
        if let Ok(source) = tm.cast::<ITfSource>() {
            let tm_sink: ITfThreadMgrEventSink = self.to_interface();
            if let Ok(cookie) = unsafe { source.AdviseSink(&ITfThreadMgrEventSink::IID, &tm_sink) }
            {
                self.with_inner(|i| i.thread_mgr_sink_cookie = cookie);
            }
        }

        // V/E mode shared with other applications
        if let Ok(compartment) = unsafe {
            tm.GetGlobalCompartment()
                .and_then(|mgr| mgr.GetCompartment(&GUID_VKEY_COMPARTMENT_MODE))
        } {
            let sink: ITfCompartmentEventSink = self.to_interface();
            let cookie = compartment
                .cast::<ITfSource>()
                .and_then(|s| unsafe { s.AdviseSink(&ITfCompartmentEventSink::IID, &sink) })
                .unwrap_or(TF_INVALID_COOKIE);
            let _previous = self.with_inner(|i| i.mode_compartment.replace((compartment, cookie)));
        }

        self.refresh_focus();

        // Typing works without the indicator, so a failure here is not fatal.
        if let Some(mode) = self.with_inner(|i| i.session.mode()) {
            let service = self.to_object();
            let on_toggle = move || service.toggle_from_indicator();
            if let Ok(indicator) = LanguageBarButton::add(tm, mode, on_toggle) {
                let _previous = self.with_inner(|i| i.indicator.replace(indicator));
            }
        }
        Ok(())
    }

    fn deactivate_internal(&self) {
        self.leave_focus();
        let Some((tm, tid, tm_cookie, mode_compartment, indicator)) = self.with_inner(|i| {
            (
                i.thread_mgr.take(),
                i.client_id,
                std::mem::replace(&mut i.thread_mgr_sink_cookie, TF_INVALID_COOKIE),
                i.mode_compartment.take(),
                i.indicator.take(),
            )
        }) else {
            return;
        };
        let unadvise = |source: WinResult<ITfSource>, cookie: u32| {
            if let Ok(source) = source
                && cookie != TF_INVALID_COOKIE
            {
                unsafe {
                    let _ = source.UnadviseSink(cookie);
                }
            }
        };
        if let Some((compartment, cookie)) = mode_compartment {
            unadvise(compartment.cast(), cookie);
        }
        if let Some(tm) = tm {
            if let Some(indicator) = indicator {
                indicator.remove(&tm);
            }
            unadvise(tm.cast(), tm_cookie);
            if let Ok(keystroke_mgr) = tm.cast::<ITfKeystrokeMgr>() {
                unsafe {
                    let _ = keystroke_mgr.UnadviseKeyEventSink(tid);
                }
            }
        }
    }
}

impl ITfTextInputProcessor_Impl for TextService_Impl {
    fn Activate(&self, ptim: Ref<'_, ITfThreadMgr>, tid: u32) -> WinResult<()> {
        guard(Err(E_FAIL.into()), || {
            self.activate_internal(ptim.as_ref(), tid)
        })
    }

    fn Deactivate(&self) -> WinResult<()> {
        guard((), || self.deactivate_internal());
        Ok(())
    }
}

impl ITfTextInputProcessorEx_Impl for TextService_Impl {
    fn ActivateEx(&self, ptim: Ref<'_, ITfThreadMgr>, tid: u32, _dwflags: u32) -> WinResult<()> {
        guard(Err(E_FAIL.into()), || {
            self.activate_internal(ptim.as_ref(), tid)
        })
    }
}

impl ITfKeyEventSink_Impl for TextService_Impl {
    fn OnSetFocus(&self, fforeground: BOOL) -> WinResult<()> {
        guard((), || {
            if fforeground.as_bool() {
                self.refresh_focus();
            } else {
                self.leave_focus();
            }
        });
        Ok(())
    }

    fn OnTestKeyDown(
        &self,
        pic: Ref<'_, ITfContext>,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> WinResult<BOOL> {
        Ok(guard(FALSE, || {
            self.test_key(pic.as_ref(), build_key_event(wparam, lparam, false))
        }))
    }

    fn OnTestKeyUp(
        &self,
        pic: Ref<'_, ITfContext>,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> WinResult<BOOL> {
        Ok(guard(FALSE, || {
            self.test_key(pic.as_ref(), build_key_event(wparam, lparam, true))
        }))
    }

    fn OnKeyDown(
        &self,
        pic: Ref<'_, ITfContext>,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> WinResult<BOOL> {
        Ok(guard(FALSE, || {
            let Some(context) = pic.as_ref() else {
                return FALSE;
            };
            self.handle_key(context, build_key_event(wparam, lparam, false))
                .into()
        }))
    }

    fn OnKeyUp(&self, pic: Ref<'_, ITfContext>, wparam: WPARAM, lparam: LPARAM) -> WinResult<BOOL> {
        guard((), || {
            if let Some(context) = pic.as_ref() {
                self.handle_key(context, build_key_event(wparam, lparam, true));
            }
        });
        // The application must still see the modifier being released.
        Ok(FALSE)
    }

    fn OnPreservedKey(&self, _pic: Ref<'_, ITfContext>, _rguid: *const GUID) -> WinResult<BOOL> {
        Ok(FALSE)
    }
}

impl ITfCompositionSink_Impl for TextService_Impl {
    /// The application ended the composition itself (mouse click, its own edit), keeping the text.
    fn OnCompositionTerminated(
        &self,
        _ecwrite: u32,
        _pcomposition: Ref<'_, ITfComposition>,
    ) -> WinResult<()> {
        guard((), || {
            let _ended = self.forget_composition();
            self.with_inner(|i| i.session.reset());
        });
        Ok(())
    }
}

impl ITfThreadMgrEventSink_Impl for TextService_Impl {
    fn OnInitDocumentMgr(&self, _pdim: Ref<'_, ITfDocumentMgr>) -> WinResult<()> {
        Ok(())
    }

    fn OnUninitDocumentMgr(&self, _pdim: Ref<'_, ITfDocumentMgr>) -> WinResult<()> {
        Ok(())
    }

    fn OnSetFocus(
        &self,
        pdimfocus: Ref<'_, ITfDocumentMgr>,
        _pdimprevfocus: Ref<'_, ITfDocumentMgr>,
    ) -> WinResult<()> {
        guard((), || {
            if pdimfocus.is_some() {
                self.refresh_focus();
            } else {
                self.leave_focus();
            }
        });
        Ok(())
    }

    fn OnPushContext(&self, _pic: Ref<'_, ITfContext>) -> WinResult<()> {
        Ok(())
    }

    fn OnPopContext(&self, _pic: Ref<'_, ITfContext>) -> WinResult<()> {
        Ok(())
    }
}

impl ITfCompartmentEventSink_Impl for TextService_Impl {
    fn OnChange(&self, _rguid: *const GUID) -> WinResult<()> {
        guard((), || {
            // Our own change comes back here too, and must not undo a toggle in an application that
            // has its own mode.
            if self.with_inner(|i| i.is_publishing_mode) == Some(false)
                && let Some(mode) = self.read_shared_mode()
            {
                self.with_inner(|i| i.session.apply_shared_mode(mode));
                self.update_indicator();
            }
        });
        Ok(())
    }
}

impl ITfFunction_Impl for TextService_Impl {
    fn GetDisplayName(&self) -> WinResult<BSTR> {
        guard(Err(E_FAIL.into()), || Ok(BSTR::from("VKey")))
    }
}

/// "Options" of the keyboard in Windows Settings. Windows creates the text service for this
/// without activating it.
impl ITfFnConfigure_Impl for TextService_Impl {
    fn Show(&self, parent: HWND, _langid: u16, _profile: *const GUID) -> WinResult<()> {
        guard(Err(E_FAIL.into()), || settings_app::open(Some(parent)))
    }
}

impl ITfDisplayAttributeProvider_Impl for TextService_Impl {
    fn EnumDisplayAttributeInfo(&self) -> WinResult<IEnumTfDisplayAttributeInfo> {
        guard(Err(E_FAIL.into()), || Ok(display_attribute::enumerate()))
    }

    fn GetDisplayAttributeInfo(&self, guid: *const GUID) -> WinResult<ITfDisplayAttributeInfo> {
        guard(Err(E_FAIL.into()), || {
            unsafe { guid.as_ref() }
                .ok_or_else(|| E_INVALIDARG.into())
                .and_then(display_attribute::attribute_info)
        })
    }
}
