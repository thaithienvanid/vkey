//! Classic mode: corrections sent as keystrokes. vkey is the selected input
//! source, so it already receives every key typed into the focused app; here
//! it only *sends* Backspaces and letters, which needs the Accessibility
//! permission. Nothing watches keys system-wide.
//!
//! Every keystroke vkey sends carries a tag, so when it comes back through
//! the input source vkey lets it pass instead of processing it again.

use std::ffi::c_void;

use objc2::msg_send;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSEvent;
use objc2_foundation::{NSDictionary, NSNumber, NSString};

type CFRef = *const c_void;

/// `kCGEventSourceUserData`.
const USER_DATA_FIELD: u32 = 42;
/// Tag on keystrokes vkey sends ("vkey" in ASCII).
const TAG: i64 = 0x766B_6579;
/// `kCGSessionEventTap`.
const SESSION_TAP: u32 = 1;
/// `kVK_Delete`: the Backspace key.
const BACKSPACE: u16 = 51;
/// Apps read at most about 20 UTF-16 units from one keystroke's text.
const CHUNK: usize = 16;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreateKeyboardEvent(source: CFRef, key: u16, down: bool) -> CFRef;
    fn CGEventCreateCopy(event: CFRef) -> CFRef;
    fn CGEventKeyboardSetUnicodeString(event: CFRef, len: usize, chars: *const u16);
    fn CGEventSetIntegerValueField(event: CFRef, field: u32, value: i64);
    fn CGEventGetIntegerValueField(event: CFRef, field: u32) -> i64;
    fn CGEventSetFlags(event: CFRef, flags: u64);
    fn CGEventPost(tap: u32, event: CFRef);
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: CFRef) -> u8;
    static kAXTrustedCheckOptionPrompt: CFRef;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: CFRef);
}

fn cg_event(event: &NSEvent) -> CFRef {
    unsafe { msg_send![event, CGEvent] }
}

/// A keystroke vkey sent itself.
pub fn is_ours(event: &NSEvent) -> bool {
    let cg = cg_event(event);
    !cg.is_null() && unsafe { CGEventGetIntegerValueField(cg, USER_DATA_FIELD) } == TAG
}

/// Whether macOS lets vkey send keystrokes, without asking.
pub fn trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Whether macOS lets vkey send keystrokes. The first time it does not,
/// macOS is asked to show its Accessibility prompt (once per run).
pub fn allowed() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ASKED: AtomicBool = AtomicBool::new(false);
    if unsafe { AXIsProcessTrusted() } != 0 {
        return true;
    }
    if !ASKED.swap(true, Ordering::Relaxed) {
        let key: &NSString = unsafe { &*(kAXTrustedCheckOptionPrompt as *const NSString) };
        let yes = NSNumber::numberWithBool(true);
        let yes: &AnyObject = &yes;
        let options = NSDictionary::<NSString, AnyObject>::from_slices(&[key], &[yes]);
        let options: *const NSDictionary<NSString, AnyObject> = &*options;
        return unsafe { AXIsProcessTrustedWithOptions(options.cast()) } != 0;
    }
    false
}

/// Sends `delete` Backspaces, then `text`, then (if given) a copy of
/// `then_key`, as one ordered sequence of tagged keystrokes.
pub fn send(delete: usize, text: &str, then_key: Option<&NSEvent>) {
    for _ in 0..delete {
        key(BACKSPACE, &[]);
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut start = 0;
    while start < units.len() {
        // Never split a surrogate pair across two keystrokes.
        let mut end = (start + CHUNK).min(units.len());
        if end < units.len() && (0xDC00..0xE000).contains(&units[end]) {
            end -= 1;
        }
        key(0, &units[start..end]);
        start = end;
    }
    if let Some(event) = then_key {
        let cg = cg_event(event);
        if !cg.is_null() {
            unsafe {
                let copy = CGEventCreateCopy(cg);
                if !copy.is_null() {
                    CGEventSetIntegerValueField(copy, USER_DATA_FIELD, TAG);
                    CGEventPost(SESSION_TAP, copy);
                    CFRelease(copy);
                }
            }
        }
    }
}

/// One tagged key press and release; with `text`, the keystroke types it.
fn key(code: u16, text: &[u16]) {
    for down in [true, false] {
        unsafe {
            let event = CGEventCreateKeyboardEvent(std::ptr::null(), code, down);
            if event.is_null() {
                return;
            }
            // No modifiers: a held Shift must not turn Backspace into
            // something else, or change the letters.
            CGEventSetFlags(event, 0);
            if !text.is_empty() {
                CGEventKeyboardSetUnicodeString(event, text.len(), text.as_ptr());
            }
            CGEventSetIntegerValueField(event, USER_DATA_FIELD, TAG);
            CGEventPost(SESSION_TAP, event);
            CFRelease(event);
        }
    }
}
