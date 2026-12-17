//! Text Input Sources (Carbon) calls: register, enable, select and inspect
//! input sources. Shared by the input source and the vkey app, so the app can
//! ask macOS about vkey without starting a second copy of the input source
//! (macOS treats that copy quitting as vkey quitting and falls back to ABC).
//! CF types are toll-free bridged with their Foundation counterparts.

#![cfg(target_os = "macos")]

use std::ffi::c_void;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, NSURL};

type OSStatus = i32;
type CFRef = *const c_void;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyInputSourceID: CFRef;
    static kTISPropertyBundleID: CFRef;
    static kTISPropertyInputSourceIsEnabled: CFRef;
    static kTISPropertyInputSourceIsSelected: CFRef;
    static kTISPropertyInputSourceIsSelectCapable: CFRef;
    fn TISCreateInputSourceList(properties: CFRef, include_all_installed: u8) -> CFRef;
    fn TISSelectInputSource(source: CFRef) -> OSStatus;
    fn TISEnableInputSource(source: CFRef) -> OSStatus;
    fn TISDisableInputSource(source: CFRef) -> OSStatus;
    fn TISRegisterInputSource(location: CFRef) -> OSStatus;
    fn TISCopyCurrentKeyboardInputSource() -> CFRef;
    fn TISGetInputSourceProperty(source: CFRef, key: CFRef) -> CFRef;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFPreferencesCopyAppValue(key: CFRef, app: CFRef) -> CFRef;
    fn CFPreferencesAppSynchronize(app: CFRef) -> u8;
}

const HITOOLBOX: &str = "com.apple.HIToolbox";
const ENABLED_KEY: &str = "AppleEnabledInputSources";

/// ID of the currently selected input source (or input mode).
pub fn current_id() -> Option<String> {
    unsafe {
        let source = TISCopyCurrentKeyboardInputSource();
        // Copy rule: we own `source`; wrapping it releases it on drop.
        let source = Retained::from_raw(source as *mut AnyObject)?;
        let id = TISGetInputSourceProperty(
            Retained::as_ptr(&source) as CFRef,
            kTISPropertyInputSourceID,
        );
        // Get rule: `id` is borrowed from `source`, so copy it out while `source` lives.
        (id as *const NSString).as_ref().map(|s| s.to_string())
    }
}

/// Input sources whose `property` equals `value`.
fn sources(property: CFRef, value: &str, include_all: bool) -> Vec<Retained<AnyObject>> {
    unsafe {
        let key: &NSString = &*(property as *const NSString);
        let value = NSString::from_str(value);
        let value: &AnyObject = &value;
        let filter = NSDictionary::<NSString, AnyObject>::from_slices(&[key], &[value]);
        let list = TISCreateInputSourceList(Retained::as_ptr(&filter) as CFRef, include_all as u8);
        let Some(list) = Retained::from_raw(list as *mut NSArray<AnyObject>) else {
            return Vec::new();
        };
        (0..list.count()).map(|i| list.objectAtIndex(i)).collect()
    }
}

/// Selects the input source (or input mode) with this ID.
pub fn select(id: &str) -> bool {
    match sources(unsafe { kTISPropertyInputSourceID }, id, false).first() {
        Some(s) => unsafe { TISSelectInputSource(Retained::as_ptr(s) as CFRef) == 0 },
        None => false,
    }
}

/// [`turn_on`], for `--register` in scripts: an error if vkey is still not
/// in the user's input sources after a few seconds.
pub fn register(
    path: &str,
    bundle_id: &str,
    modes: &[&str],
    select_id: &str,
) -> Result<(), String> {
    for _ in 0..10 {
        if turn_on(path, bundle_id, modes, select_id) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    Err(
        "vkey is installed. Add it in System Settings → Keyboard → Input Sources (+, search \
             “vkey”, choose “vkey – Vietnamese”)."
            .into(),
    )
}

/// Registers the bundle at `path`, asks macOS to add each of `modes` to the
/// user's input sources (one approval dialog at a time) and selects
/// `select_id` once it is there. Returns whether every mode is in the input
/// menu. Safe to call repeatedly, ideally from a long-lived process such as
/// the vkey app.
pub fn turn_on(path: &str, bundle_id: &str, modes: &[&str], select_id: &str) -> bool {
    if sources(unsafe { kTISPropertyBundleID }, bundle_id, true).is_empty() {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        unsafe { TISRegisterInputSource(Retained::as_ptr(&url) as CFRef) };
    }
    // Each mode must be in the user's input sources, the saved list the input
    // menu shows; macOS's "enabled" flag for a mode can be on while it is not
    // there, so the list decides. For a third-party input method macOS
    // answers a request with a dialog, “Allow … to enable …?”, and a new
    // request replaces a dialog still open. So ask for one mode at a time, in
    // order (Vietnamese first), each once per run: the next is asked only
    // after the user allowed the one before.
    use std::sync::Mutex;
    static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let saved = saved_modes();
    if let Some(mode) = modes.iter().find(|m| !saved.iter().any(|s| s == *m)) {
        let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
        if !asked.iter().any(|a| a == mode) {
            asked.push(mode.to_string());
            if let Some(s) = sources(unsafe { kTISPropertyInputSourceID }, mode, true).first() {
                unsafe { TISEnableInputSource(Retained::as_ptr(s) as CFRef) };
            }
        }
    }
    let saved = saved_modes();
    let has = |id: &str| saved.iter().any(|s| s == id);
    if has(select_id) && !current_id().is_some_and(|id| id.starts_with(bundle_id)) {
        select(select_id);
    }
    modes.iter().all(|m| has(m))
}

/// Whether the input method itself is on (see [`turn_on`]).
pub fn parent_enabled(bundle_id: &str) -> bool {
    sources(unsafe { kTISPropertyInputSourceID }, bundle_id, true)
        .first()
        .is_some_and(|s| {
            flag(Retained::as_ptr(s) as CFRef, unsafe {
                kTISPropertyInputSourceIsEnabled
            })
        })
}

/// The saved list of input sources, as plist entries.
fn saved_entries() -> Vec<Retained<AnyObject>> {
    let app = NSString::from_str(HITOOLBOX);
    let key = NSString::from_str(ENABLED_KEY);
    unsafe {
        // Another process (System Settings) writes it: re-read it.
        CFPreferencesAppSynchronize(Retained::as_ptr(&app) as CFRef);
        let value = CFPreferencesCopyAppValue(
            Retained::as_ptr(&key) as CFRef,
            Retained::as_ptr(&app) as CFRef,
        );
        // Owned (the Copy rule): released when `list` drops.
        let Some(list) = Retained::from_raw(value as *mut AnyObject) else {
            return Vec::new();
        };
        let Some(list) = list.downcast_ref::<NSArray>() else {
            return Vec::new();
        };
        (0..list.count()).map(|i| list.objectAtIndex(i)).collect()
    }
}

fn entry_value(entry: &AnyObject, key: &str) -> Option<String> {
    let dict = entry.downcast_ref::<NSDictionary>()?;
    let value = dict.objectForKey(&NSString::from_str(key))?;
    Some(value.downcast_ref::<NSString>()?.to_string())
}

/// The input modes in the user's input sources, from macOS's saved list,
/// which is what the input menu shows.
pub fn saved_modes() -> Vec<String> {
    saved_entries()
        .iter()
        .filter_map(|e| entry_value(e, "Input Mode"))
        .collect()
}

/// For `--diagnose`: what macOS reports for each of `bundle_id`'s input
/// sources, and whether each is in the saved list. Changes nothing.
pub fn diagnose(bundle_id: &str) -> Vec<String> {
    let saved = saved_modes();
    let mut out = vec![format!("saved input modes: {saved:?}")];
    for s in status(bundle_id) {
        out.push(format!(
            "{}: saved={} reported-enabled={} selectable={} selected={}",
            s.id,
            saved.contains(&s.id),
            s.reported_enabled,
            s.selectable,
            s.selected
        ));
    }
    out
}

fn flag(src: CFRef, key: CFRef) -> bool {
    // CFBoolean is toll-free bridged with NSNumber.
    unsafe {
        (TISGetInputSourceProperty(src, key) as *const NSNumber)
            .as_ref()
            .is_some_and(|n| n.boolValue())
    }
}

/// Turns off all of `bundle_id`'s input sources, so deleting the bundle
/// afterwards leaves macOS with nothing stale to remember.
pub fn unregister(bundle_id: &str) {
    for s in sources(unsafe { kTISPropertyBundleID }, bundle_id, true) {
        unsafe { TISDisableInputSource(Retained::as_ptr(&s) as CFRef) };
    }
}

/// What macOS knows about one of vkey's input sources.
pub struct SourceStatus {
    pub id: String,
    /// In the user's input sources (macOS's saved list).
    pub enabled: bool,
    /// What macOS's own flag says (can be on when the mode is not).
    pub reported_enabled: bool,
    pub selectable: bool,
    pub selected: bool,
}

/// All input sources macOS has registered for `bundle_id`.
pub fn status(bundle_id: &str) -> Vec<SourceStatus> {
    let saved = saved_modes();
    sources(unsafe { kTISPropertyBundleID }, bundle_id, true)
        .iter()
        .map(|s| {
            let src = Retained::as_ptr(s) as CFRef;
            let flag = |key: CFRef| flag(src, key);
            let id = unsafe {
                (TISGetInputSourceProperty(src, kTISPropertyInputSourceID) as *const NSString)
                    .as_ref()
                    .map(|s| s.to_string())
                    .unwrap_or_default()
            };
            let selectable = flag(unsafe { kTISPropertyInputSourceIsSelectCapable });
            let reported_enabled = flag(unsafe { kTISPropertyInputSourceIsEnabled });
            SourceStatus {
                // A mode is on when it is in the saved list the input menu
                // shows; macOS's own flag can say on when it is not.
                enabled: if selectable {
                    saved.contains(&id)
                } else {
                    reported_enabled
                },
                reported_enabled,
                id,
                selectable,
                selected: flag(unsafe { kTISPropertyInputSourceIsSelected }),
            }
        })
        .collect()
}
