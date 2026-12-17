//! A small diagnostic log at `~/Library/Logs/vkey.log`.
//!
//! It records events (start-up, which app and mode, what kind of key and what
//! vkey did with it, fallbacks, panics) and never the characters typed. The
//! file is capped: past 256 KB it moves to `vkey.old.log` and starts again.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BYTES: u64 = 256 * 1024;

fn path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Logs/vkey.log"))
}

/// Appends one line. Never fails loudly: logging must not affect typing.
pub fn write(line: &str) {
    let Some(path) = path() else { return };
    if fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = fs::rename(&path, path.with_file_name("vkey.old.log"));
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{secs:.3} [{}] {line}", std::process::id());
    }
}

/// Debug logging, with the text of each edit, only while
/// `~/Library/Logs/vkey.debug` exists (the end-to-end tests create it).
/// Normal use never records text.
pub fn debug() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| path().is_some_and(|p| p.with_file_name("vkey.debug").exists()))
}

/// Logs panics (with `panic = "abort"` the hook still runs first).
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| write(&format!("PANIC {info}"))));
}

/// What kind of key this is, without revealing which character.
pub fn key_kind(key: vkey_engine::Key) -> &'static str {
    use vkey_engine::Key;
    match key {
        Key::Char(c) if c.is_alphabetic() => "letter",
        Key::Char(c) if c.is_ascii_digit() => "digit",
        Key::Char(c) if c.is_whitespace() => "space",
        Key::Char(_) => "symbol",
        Key::Backspace => "backspace",
        Key::Escape => "escape",
        Key::Nav => "nav",
    }
}

#[macro_export]
macro_rules! vlog {
    ($($arg:tt)*) => { $crate::log::write(&format!($($arg)*)) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use vkey_engine::Key;

    #[test]
    fn key_kind_never_reveals_the_character() {
        assert_eq!(key_kind(Key::Char('đ')), "letter");
        assert_eq!(key_kind(Key::Char('7')), "digit");
        assert_eq!(key_kind(Key::Char(' ')), "space");
        assert_eq!(key_kind(Key::Char('.')), "symbol");
        assert_eq!(key_kind(Key::Backspace), "backspace");
    }
}
