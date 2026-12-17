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
    fn IsSecureEventInputEnabled() -> u8;
}

/// True while a password field (or Terminal's Secure Keyboard Entry) has
/// turned on secure input. vkey must not change what is typed then: a
/// password typed with VNI could otherwise gain tone marks.
pub fn secure_input() -> bool {
    unsafe { IsSecureEventInputEnabled() != 0 }
}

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

/// [`turn_on`] once, for `--register` in scripts: an error if macOS has not
/// listed the input source yet.
pub fn register(path: &str, bundle_id: &str, select_id: &str) -> Result<(), String> {
    if turn_on(path, bundle_id, select_id, true) {
        Ok(())
    } else {
        Err(
            "vkey is installed, but macOS has not turned it on yet. Open the vkey app, or add it \
             in System Settings → Keyboard → Input Sources."
                .into(),
        )
    }
}

/// Makes sure the bundle at `path` is registered and every one of its input
/// modes is turned on, then selects `select_id` if this call turned anything
/// on (or `select` is set). Returns whether `select_id` is on afterwards.
///
/// Safe to call repeatedly: macOS lists a newly registered input source a
/// moment after registration, so the app calls this until it reports true.
/// Call it from a long-lived process such as the vkey app, never from a copy
/// of the input source that exits right after: macOS treats that copy
/// quitting as the input source quitting and drops what it just turned on.
pub fn turn_on(path: &str, bundle_id: &str, select_id: &str, select_now: bool) -> bool {
    let mut found = sources(unsafe { kTISPropertyBundleID }, bundle_id, true);
    if found.is_empty() {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        unsafe { TISRegisterInputSource(Retained::as_ptr(&url) as CFRef) };
        found = sources(unsafe { kTISPropertyBundleID }, bundle_id, true);
    }
    let mut changed = false;
    for s in &found {
        let src = Retained::as_ptr(s) as CFRef;
        if !flag(src, unsafe { kTISPropertyInputSourceIsEnabled }) {
            unsafe { TISEnableInputSource(src) };
            changed = true;
        }
    }
    let on = status(bundle_id)
        .iter()
        .any(|s| s.id == select_id && s.enabled);
    if on && (changed || select_now) {
        select(select_id);
    }
    on
}

/// For `--diagnose`: tries to turn on and select each of `bundle_id`'s
/// input sources one at a time, reporting what macOS answered.
pub fn diagnose(bundle_id: &str) -> Vec<String> {
    let mut out = Vec::new();
    for s in sources(unsafe { kTISPropertyBundleID }, bundle_id, true) {
        let src = Retained::as_ptr(&s) as CFRef;
        let id = unsafe {
            (TISGetInputSourceProperty(src, kTISPropertyInputSourceID) as *const NSString)
                .as_ref()
                .map(|s| s.to_string())
                .unwrap_or_default()
        };
        let enabled = || flag(src, unsafe { kTISPropertyInputSourceIsEnabled });
        let before = enabled();
        let code = unsafe { TISEnableInputSource(src) };
        let after = enabled();
        let selectable = flag(src, unsafe { kTISPropertyInputSourceIsSelectCapable });
        let select = if selectable {
            unsafe { TISSelectInputSource(src) }.to_string()
        } else {
            "-".into()
        };
        out.push(format!(
            "{id}: enabled before={before} enable()={code} enabled after={after} select()={select}"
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
    pub enabled: bool,
    pub selectable: bool,
    pub selected: bool,
}

/// All input sources macOS has registered for `bundle_id`.
pub fn status(bundle_id: &str) -> Vec<SourceStatus> {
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
            SourceStatus {
                id,
                enabled: flag(unsafe { kTISPropertyInputSourceIsEnabled }),
                selectable: flag(unsafe { kTISPropertyInputSourceIsSelectCapable }),
                selected: flag(unsafe { kTISPropertyInputSourceIsSelected }),
            }
        })
        .collect()
}
