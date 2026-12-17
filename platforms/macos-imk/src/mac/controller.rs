//! The InputMethodKit controller: one instance per client text session.
//!
//! Two composition strategies (see `respond`):
//! * Direct: letters go straight into the document and are corrected with
//!   `insertText:replacementRange:`. Before every edit the text before the
//!   caret is checked against the word on screen; on any mismatch the word is
//!   dropped instead of touching the document.
//! * Marked: the word is marked text, committed at a word boundary.
//!
//! No borrow of controller state is held while calling into the client,
//! because clients may call back into the controller.

use std::cell::{Cell, RefCell};
use std::process::Command;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSMenu, NSMenuItem,
    NSUnderlineStyleAttributeName,
};
use objc2_foundation::{
    NSAttributedString, NSDictionary, NSInteger, NSNotFound, NSNumber, NSRange, NSString,
    NSUInteger,
};
use objc2_input_method_kit::{IMKInputController, IMKServer};
use vkey_config::{Config, Mode, Toggle};
use vkey_engine::Engine;

use super::{post, shared};
use crate::hotkey::{Mods, TapToggle};
use crate::keys::{Action, classify};
use crate::respond::{ClientOp, Strategy, respond, strategy_for, utf16_len};
use vkey_macos_tis as tis;

/// `kTextServiceInputModePropertyTag` ('imim'): the input mode was changed from the menu.
const MODE_TAG: NSInteger = 0x696D_696D;

pub struct Ivars {
    engine: RefCell<Engine>,
    toggle: RefCell<TapToggle>,
    app: RefCell<Option<String>>,
    /// The app's strategy from the settings.
    configured: Cell<Strategy>,
    /// What vkey knows about the focused field, learned per field (never per
    /// app) and forgotten when focus moves.
    field: Cell<Field>,
    /// The current word's strategy, decided at its first key.
    strategy: Cell<Strategy>,
    /// Keys logged since the last activation (only the first few are).
    keys_logged: Cell<u32>,
    /// Direct mode: where the caret was after vkey's last edit.
    caret_after_edit: Cell<Option<usize>>,
}

/// Keys logged after each activation, for diagnosing "nothing types".
const KEYS_TO_LOG: u32 = 20;

/// Whether the focused field reports its text as it shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    /// Not checked yet.
    Unknown,
    /// Reports what it shows: words are fixed in place (no underline).
    Reliable,
    /// Reports something else (some terminals): classic mode, or the
    /// underline without permission.
    Unreliable,
}

impl Ivars {
    fn new() -> Self {
        let cfg = shared::with(|s| s.config.engine());
        Ivars {
            engine: RefCell::new(Engine::new(cfg)),
            toggle: RefCell::default(),
            app: RefCell::new(None),
            configured: Cell::new(Strategy::Marked),
            field: Cell::new(Field::Unknown),
            strategy: Cell::new(Strategy::Marked),
            keys_logged: Cell::new(0),
            caret_after_edit: Cell::new(None),
        }
    }
}

define_class!(
    // SAFETY: IMKInputController is designed to be subclassed; we do not implement Drop.
    #[unsafe(super(IMKInputController, NSObject))]
    #[name = "VKeyInputController"]
    #[ivars = Ivars]
    pub struct Controller;

    impl Controller {
        #[unsafe(method_id(initWithServer:delegate:client:))]
        fn init_with_server(
            this: Allocated<Self>,
            server: Option<&IMKServer>,
            delegate: Option<&AnyObject>,
            client: Option<&AnyObject>,
        ) -> Option<Retained<Self>> {
            let this = this.set_ivars(Ivars::new());
            unsafe { msg_send![super(this), initWithServer: server, delegate: delegate, client: client] }
        }

        #[unsafe(method(recognizedEvents:))]
        fn recognized_events(&self, _sender: Option<&AnyObject>) -> NSUInteger {
            (NSEventMask::KeyDown | NSEventMask::FlagsChanged).bits() as NSUInteger
        }

        #[unsafe(method(handleEvent:client:))]
        fn handle_event(&self, event: Option<&NSEvent>, client: Option<&AnyObject>) -> bool {
            match (event, client) {
                (Some(event), Some(client)) => self.on_event(event, client),
                _ => false,
            }
        }

        #[unsafe(method(activateServer:))]
        fn activate_server(&self, sender: Option<&AnyObject>) {
            self.on_activate(sender);
        }

        #[unsafe(method(deactivateServer:))]
        fn deactivate_server(&self, sender: Option<&AnyObject>) {
            vlog!("deactivate");
            self.commit(sender);
        }

        #[unsafe(method(commitComposition:))]
        fn commit_composition(&self, sender: Option<&AnyObject>) {
            self.commit(sender);
        }

        #[unsafe(method(setValue:forTag:client:))]
        fn set_value(&self, value: Option<&AnyObject>, tag: NSInteger, sender: Option<&AnyObject>) {
            if tag != MODE_TAG {
                return;
            }
            let Some(id) = value.and_then(|v| v.downcast_ref::<NSString>()).map(|s| s.to_string()) else {
                return;
            };
            self.commit(sender);
            let app = self.ivars().app.borrow().clone();
            shared::with(|s| {
                if let Some(mode) = s.mode_for_id(&id) {
                    s.set_mode(mode, app.as_deref());
                }
            });
        }

        #[unsafe(method_id(menu))]
        fn menu(&self) -> Option<Retained<NSMenu>> {
            build_menu()
        }

        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            open_settings();
        }
    }
);

impl Controller {
    fn on_event(&self, event: &NSEvent, client: &AnyObject) -> bool {
        // A keystroke vkey sent itself (classic mode): it is already final.
        if post::is_ours(event) {
            return false;
        }
        let flags = event.modifierFlags();
        let mods = Mods {
            control: flags.contains(NSEventModifierFlags::Control),
            shift: flags.contains(NSEventModifierFlags::Shift),
            option: flags.contains(NSEventModifierFlags::Option),
            command: flags.contains(NSEventModifierFlags::Command),
        };

        let kind = event.r#type();
        if kind == NSEventType::FlagsChanged {
            let fired = self
                .ivars()
                .toggle
                .borrow_mut()
                .flags_changed(mods, event.timestamp());
            if fired && shared::with(|s| s.config.toggle == Toggle::CtrlShift) {
                self.toggle_mode(client);
            }
            return false;
        }
        if kind != NSEventType::KeyDown {
            return false;
        }
        self.ivars().toggle.borrow_mut().key_down();

        // English mode: keys reach the app unchanged. (Password fields need no
        // check here: macOS switches them to an ASCII input source itself.)
        if shared::with(|s| s.mode) == Mode::English {
            self.commit(Some(client));
            return false;
        }

        let chars = event.characters().map(|s| s.to_string());
        let key = match classify(
            event.keyCode(),
            chars.as_deref(),
            mods.control || mods.option || mods.command,
        ) {
            Action::Engine(key) => key,
            Action::CommitAndPass => {
                self.commit(Some(client));
                return false;
            }
        };

        self.check_direct_word(client);
        self.check_unknown_field(client);
        if !self.ivars().engine.borrow().is_composing() {
            self.choose_word_strategy(client);
        }
        let strategy = self.ivars().strategy.get();

        let (outcome, preview) = {
            let mut engine = self.ivars().engine.borrow_mut();
            let outcome = engine.process(key);
            (outcome, engine.preview().to_owned())
        };

        let response = respond(strategy, outcome, key, &preview);
        let logged = self.ivars().keys_logged.get();
        if crate::log::debug() {
            vlog!(
                "debug key {key:?} [{strategy:?} {:?}] -> {:?} handled={}",
                self.ivars().field.get(),
                response.op,
                response.handled
            );
        } else if logged < KEYS_TO_LOG {
            self.ivars().keys_logged.set(logged + 1);
            let op = match &response.op {
                None => "none",
                Some(ClientOp::Mark(_)) => "mark",
                Some(ClientOp::Insert(_)) => "insert",
                Some(ClientOp::ClearMark) => "clear-mark",
                Some(ClientOp::Replace { .. }) => "replace",
                Some(ClientOp::Keys { .. }) => "keys",
            };
            vlog!(
                "key {} -> {op}, handled={}",
                crate::log::key_kind(key),
                response.handled
            );
        }
        match response.op {
            Some(ClientOp::Mark(text)) => set_marked(client, &text),
            Some(ClientOp::Insert(text)) => insert(client, &text),
            Some(ClientOp::ClearMark) => set_marked(client, ""),
            Some(ClientOp::Keys {
                delete,
                text,
                then_key,
            }) => post::send(delete, &text, then_key.then_some(event)),
            Some(ClientOp::Replace { old, new }) => {
                replace(client, &old, &new);
                self.check_first_edit(client);
                let caret = selected_range(client);
                self.ivars().caret_after_edit.set(
                    (caret.location != NSNotFound as usize && caret.length == 0)
                        .then_some(caret.location),
                );
            }
            None => {}
        }
        response.handled
    }

    /// At the first key of a word, from the app's setting and what vkey
    /// knows about the field:
    ///
    /// - reliable field: in place, no underline;
    /// - unreliable field: classic mode (or the underline without permission);
    /// - unknown field: in place if classic mode is available (a field found
    ///   unreliable after the first letter goes on in classic mode, nothing
    ///   lost); otherwise underlined while the field is checked, so a word is
    ///   never split between strategies.
    fn choose_word_strategy(&self, client: &AnyObject) {
        let strategy = match self.ivars().configured.get() {
            Strategy::Classic => self.classic_or_marked(),
            Strategy::Marked => Strategy::Marked,
            Strategy::Direct => match self.ivars().field.get() {
                Field::Reliable => Strategy::Direct,
                Field::Unreliable => self.classic_or_marked(),
                Field::Unknown if can_report_text(client) == Some(false) => {
                    self.set_field(Field::Unreliable, "cannot report its text");
                    self.classic_or_marked()
                }
                Field::Unknown if post::trusted() => Strategy::Direct,
                Field::Unknown => Strategy::Marked,
            },
        };
        self.ivars().strategy.set(strategy);
        self.ivars().caret_after_edit.set(None);
    }

    /// Classic mode needs permission to send keystrokes (macOS asks once);
    /// until it is granted, words are underlined rather than garbled.
    fn classic_or_marked(&self) -> Strategy {
        if post::allowed() {
            Strategy::Classic
        } else {
            Strategy::Marked
        }
    }

    fn set_field(&self, field: Field, why: &str) {
        if self.ivars().field.replace(field) != field {
            vlog!("field: {field:?} ({why})");
        }
    }

    /// The field reports text other than what vkey typed, mid-word, with the
    /// letters already on screen: with classic mode the word goes on (Backspace
    /// can fix what is shown); without it the word starts over.
    fn found_unreliable(&self) {
        self.set_field(Field::Unreliable, "reports text other than what vkey typed");
        let next = self.classic_or_marked();
        if next != Strategy::Classic {
            self.ivars().engine.borrow_mut().reset();
        }
        self.ivars().strategy.set(next);
    }

    /// An unknown field typed in underlined (marked) or classic mode: before
    /// the next key, the text before the caret must be the word vkey shows.
    fn check_unknown_field(&self, client: &AnyObject) {
        if self.ivars().field.get() != Field::Unknown
            || self.ivars().strategy.get() == Strategy::Direct
        {
            return;
        }
        let shown = {
            let engine = self.ivars().engine.borrow();
            if !engine.is_composing() {
                return;
            }
            engine.preview().to_owned()
        };
        if text_before_caret(client, utf16_len(&shown)).as_deref() == Some(shown.as_str()) {
            self.set_field(Field::Reliable, "reports what it shows");
        } else {
            self.set_field(Field::Unreliable, "reports text other than what vkey typed");
        }
    }

    /// After vkey's first edit in place in an unknown field, reads it back,
    /// so a field that misreports is found before any correction goes wrong.
    fn check_first_edit(&self, client: &AnyObject) {
        if self.ivars().field.get() != Field::Unknown {
            return;
        }
        let shown = {
            let engine = self.ivars().engine.borrow();
            if !engine.is_composing() {
                return;
            }
            engine.preview().to_owned()
        };
        if text_before_caret(client, utf16_len(&shown)).as_deref() == Some(shown.as_str()) {
            self.set_field(Field::Reliable, "reports what it shows");
        } else {
            self.found_unreliable();
        }
    }

    /// In place, mid-word: vkey edits a word only while the text before the
    /// caret is exactly what it typed; it never rewrites what it cannot
    /// verify. If the caret is where vkey's last edit left it, the user did
    /// not move it: the field misreports (see `found_unreliable`). Otherwise
    /// the user moved: the key starts a new word.
    fn check_direct_word(&self, client: &AnyObject) {
        if self.ivars().strategy.get() != Strategy::Direct {
            return;
        }
        let shown = {
            let engine = self.ivars().engine.borrow();
            if !engine.is_composing() {
                return;
            }
            engine.preview().to_owned()
        };
        let text = text_before_caret(client, utf16_len(&shown));
        if text.as_deref() == Some(shown.as_str()) {
            return;
        }
        let caret = selected_range(client);
        let unmoved =
            caret.length == 0 && self.ivars().caret_after_edit.get() == Some(caret.location);
        if text.is_none() || unmoved {
            self.found_unreliable();
        } else {
            vlog!("direct: text before caret changed, starting a new word");
            self.ivars().engine.borrow_mut().reset();
        }
    }

    fn on_activate(&self, client: Option<&AnyObject>) {
        let app = client.and_then(bundle_id);
        *self.ivars().app.borrow_mut() = app.clone();

        let (cfg, remembered, current, strategy) = shared::with(|s| {
            s.reload_if_changed();
            let strategy = strategy_for(app.as_deref(), &s.config);
            (
                s.config.engine(),
                app.as_deref().and_then(|a| s.remembered_mode(a)),
                s.mode,
                strategy,
            )
        });
        self.ivars().configured.set(strategy);
        self.ivars().strategy.set(strategy);
        self.ivars().field.set(Field::Unknown);
        self.ivars().keys_logged.set(0);
        self.ivars().caret_after_edit.set(None);
        vlog!(
            "activate app={} strategy={strategy:?} mode={current:?} remembered={remembered:?}",
            app.as_deref().unwrap_or("?")
        );
        {
            let mut engine = self.ivars().engine.borrow_mut();
            if engine.config() != cfg {
                engine.reset();
                engine.set_config(cfg);
            }
        }
        // Follow the mode macOS has selected (it may differ after a restart),
        // unless this app has a remembered mode.
        if remembered.is_none() {
            if let Some(selected) =
                tis::current_id().and_then(|id| shared::with(|s| s.mode_for_id(&id)))
            {
                if selected != current {
                    shared::with(|s| s.set_mode(selected, None));
                }
            }
            return;
        }
        if let Some(mode) = remembered.filter(|&m| m != current) {
            let id = shared::with(|s| {
                s.set_mode(mode, None);
                s.mode_id(mode)
            });
            tis::select(&id);
        }
    }

    fn toggle_mode(&self, client: &AnyObject) {
        self.commit(Some(client));
        let app = self.ivars().app.borrow().clone();
        let id = shared::with(|s| {
            let next = match s.mode {
                Mode::Vietnamese => Mode::English,
                Mode::English => Mode::Vietnamese,
            };
            s.set_mode(next, app.as_deref());
            s.mode_id(next)
        });
        tis::select(&id);
    }

    fn commit(&self, client: Option<&AnyObject>) {
        let (shown, text) = {
            let mut engine = self.ivars().engine.borrow_mut();
            let shown = engine.preview().to_owned();
            (shown, engine.commit())
        };
        let (Some(text), Some(client)) = (text, client) else {
            return;
        };
        match self.ivars().strategy.get() {
            Strategy::Marked => finish(client, &text),
            // Classic: the word is already typed; send the fix as keystrokes.
            Strategy::Classic => {
                if text != shown {
                    let common = shown
                        .chars()
                        .zip(text.chars())
                        .take_while(|(a, b)| a == b)
                        .count();
                    let delete = shown.chars().count() - common;
                    let tail: String = text.chars().skip(common).collect();
                    post::send(delete, &tail, None);
                }
            }
            // The word is already in the document; fix it only if it changed
            // (e.g. restored to English) and is still where vkey left it.
            Strategy::Direct => {
                if text != shown
                    && text_before_caret(client, utf16_len(&shown)).as_deref() == Some(&shown)
                {
                    replace(client, &shown, &text);
                }
            }
        }
    }
}

/// Opens the vkey app; without it, opens `config.toml` in a text editor.
fn open_settings() {
    let app = Command::new("/usr/bin/open")
        .args(["-b", SETTINGS_APP_ID])
        .status();
    if app.is_ok_and(|s| s.success()) {
        return;
    }
    let Some(path) = shared::with(|s| s.config_path()) else {
        return;
    };
    if !path.exists() {
        if let Err(e) = vkey_config::save(&path, &Config::default()) {
            eprintln!("vkey: could not create {}: {e}", path.display());
            return;
        }
    }
    let _ = Command::new("/usr/bin/open").arg("-t").arg(&path).spawn();
}

/// Bundle ID of the vkey settings app.
const SETTINGS_APP_ID: &str = "io.github.thaithienvanid.vkey";

/// The items vkey adds to the input menu.
fn build_menu() -> Option<Retained<NSMenu>> {
    let mtm = MainThreadMarker::new()?;
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("vkey"));
    let settings = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(if super::vietnamese_ui() {
                "Cài đặt vkey…"
            } else {
                "vkey Settings…"
            }),
            Some(sel!(openSettings:)),
            &NSString::from_str(""),
        )
    };
    menu.addItem(&settings);
    let about = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(&format!("vkey {}", vkey_config::BUILD_VERSION)),
            None,
            &NSString::from_str(""),
        )
    };
    about.setEnabled(false);
    menu.addItem(&about);
    Some(menu)
}

fn not_found() -> NSRange {
    NSRange::new(NSNotFound as usize, 0)
}

/// Shows `text` as marked text, asking the app not to underline it (many
/// apps draw their own underline anyway).
fn set_marked(client: &AnyObject, text: &str) {
    let string = NSString::from_str(text);
    let len = text.encode_utf16().count();
    let none = NSNumber::numberWithInteger(0);
    let none: &AnyObject = &none;
    let attributes =
        NSDictionary::from_slices(&[unsafe { NSUnderlineStyleAttributeName }], &[none]);
    let marked = unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &string,
            Some(&attributes),
        )
    };
    unsafe {
        let _: () = msg_send![client, setMarkedText: &*marked, selectionRange: NSRange::new(len, 0), replacementRange: not_found()];
    }
}

/// Inserts `text`, replacing the marked text.
fn insert(client: &AnyObject, text: &str) {
    let string = NSString::from_str(text);
    unsafe {
        let _: () = msg_send![client, insertText: &*string, replacementRange: not_found()];
    }
}

/// Direct mode: replaces `old`, which is right before the caret, with `new`.
/// With nothing to replace, inserts at the caret (replacing any selection).
fn replace(client: &AnyObject, old: &str, new: &str) {
    let string = NSString::from_str(new);
    let range = if old.is_empty() {
        not_found()
    } else {
        let caret = selected_range(client);
        let len = utf16_len(old);
        if caret.location == NSNotFound as usize || caret.length != 0 || caret.location < len {
            vlog!(
                "direct: cannot replace (caret {}+{}, need {len})",
                caret.location,
                caret.length
            );
            return;
        }
        NSRange::new(caret.location - len, len)
    };
    unsafe {
        let _: () = msg_send![client, insertText: &*string, replacementRange: range];
    }
}

fn selected_range(client: &AnyObject) -> NSRange {
    unsafe { msg_send![client, selectedRange] }
}

/// Whether the app can report the text around the caret, which direct mode
/// needs. `None` when it cannot be told yet (an empty field).
fn can_report_text(client: &AnyObject) -> Option<bool> {
    let caret = selected_range(client);
    if caret.location == NSNotFound as usize {
        return Some(false);
    }
    if caret.location == 0 {
        return None;
    }
    let range = NSRange::new(caret.location - 1, 1);
    let text: Option<Retained<NSAttributedString>> =
        unsafe { msg_send![client, attributedSubstringFromRange: range] };
    match text {
        None => Some(false),
        Some(t) if t.length() > 0 => Some(true),
        Some(_) => None,
    }
}

/// The `len` UTF-16 units before an empty selection. `None` if the app cannot
/// report its text; `Some("")` if there is a selection or too little text.
fn text_before_caret(client: &AnyObject, len: usize) -> Option<String> {
    let caret = selected_range(client);
    if caret.location == NSNotFound as usize {
        return None;
    }
    if caret.length != 0 || caret.location < len {
        return Some(String::new());
    }
    let range = NSRange::new(caret.location - len, len);
    let text: Option<Retained<NSAttributedString>> =
        unsafe { msg_send![client, attributedSubstringFromRange: range] };
    text.map(|t| t.string().to_string())
}

/// Ends the composition with `text` (clearing the marked text if it is empty).
fn finish(client: &AnyObject, text: &str) {
    if text.is_empty() {
        set_marked(client, "");
    } else {
        insert(client, text);
    }
}

fn bundle_id(client: &AnyObject) -> Option<String> {
    let id: Option<Retained<NSString>> = unsafe { msg_send![client, bundleIdentifier] };
    id.map(|s| s.to_string())
}
