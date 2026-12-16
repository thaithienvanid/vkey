//! Translating a macOS key-down into what the engine should see.

use vkey_engine::Key;

/// What to do with a key press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Hand the key to the engine.
    Engine(Key),
    /// End the word as it is and let the app have the key.
    CommitAndPass,
}

// Virtual key codes from HIToolbox/Events.h.
const RETURN: u16 = 36;
const TAB: u16 = 48;
const DELETE: u16 = 51;
const ESCAPE: u16 = 53;
const KEYPAD_ENTER: u16 = 76;
const HOME: u16 = 115;
const PAGE_UP: u16 = 116;
const FORWARD_DELETE: u16 = 117;
const END: u16 = 119;
const PAGE_DOWN: u16 = 121;
const LEFT: u16 = 123;
const RIGHT: u16 = 124;
const DOWN: u16 = 125;
const UP: u16 = 126;

/// `command_like` is true when Command, Control or Option is held.
pub fn classify(key_code: u16, chars: Option<&str>, command_like: bool) -> Action {
    if command_like {
        return Action::CommitAndPass;
    }
    match key_code {
        DELETE => return Action::Engine(Key::Backspace),
        ESCAPE => return Action::Engine(Key::Escape),
        RETURN | KEYPAD_ENTER | TAB | HOME | END | PAGE_UP | PAGE_DOWN | FORWARD_DELETE | LEFT
        | RIGHT | UP | DOWN => return Action::Engine(Key::Nav),
        _ => {}
    }
    let mut it = chars.unwrap_or("").chars();
    match (it.next(), it.next()) {
        (Some(c), None) if !c.is_control() && !is_function_key(c) => Action::Engine(Key::Char(c)),
        _ => Action::CommitAndPass,
    }
}

/// AppKit reports function keys as characters in U+F700–U+F8FF.
fn is_function_key(c: char) -> bool {
    ('\u{F700}'..='\u{F8FF}').contains(&c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_go_to_the_engine() {
        assert_eq!(
            classify(0, Some("a"), false),
            Action::Engine(Key::Char('a'))
        );
        assert_eq!(
            classify(0, Some("A"), false),
            Action::Engine(Key::Char('A'))
        );
        assert_eq!(
            classify(49, Some(" "), false),
            Action::Engine(Key::Char(' '))
        );
    }

    #[test]
    fn editing_keys_map_to_engine_keys() {
        assert_eq!(
            classify(DELETE, Some("\u{7f}"), false),
            Action::Engine(Key::Backspace)
        );
        assert_eq!(
            classify(ESCAPE, Some("\u{1b}"), false),
            Action::Engine(Key::Escape)
        );
        assert_eq!(
            classify(RETURN, Some("\r"), false),
            Action::Engine(Key::Nav)
        );
        assert_eq!(
            classify(LEFT, Some("\u{F702}"), false),
            Action::Engine(Key::Nav)
        );
    }

    #[test]
    fn shortcuts_and_function_keys_pass_through() {
        assert_eq!(classify(0, Some("a"), true), Action::CommitAndPass);
        assert_eq!(
            classify(122, Some("\u{F704}"), false),
            Action::CommitAndPass
        );
        assert_eq!(classify(0, None, false), Action::CommitAndPass);
    }
}
