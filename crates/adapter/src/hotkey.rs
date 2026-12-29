use std::time::{Duration, Instant};
use vkey_config::ToggleHotkey;

/// Generous on macOS, because a press that is a little too slow looks like a broken shortcut. The
/// other systems do not report clicks, so there only the time tells Ctrl+Shift+click from a tap.
const TAP_WINDOW: Duration =
    Duration::from_millis(if cfg!(target_os = "macos") { 1000 } else { 400 });

/// OS-agnostic modifier state shared across macOS, Linux (IBus/Fcitx5), and Windows (TSF/Hook).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub super_key: bool,
}

impl Modifiers {
    pub const NONE: Self = Self {
        ctrl: false,
        shift: false,
        alt: false,
        super_key: false,
    };

    /// True if any app-shortcut modifier (Ctrl, Alt/Option, or Super/Command) is held.
    pub fn has_app_shortcut(self) -> bool {
        self.ctrl || self.alt || self.super_key
    }

    pub fn is_empty(self) -> bool {
        !self.ctrl && !self.shift && !self.alt && !self.super_key
    }
}

/// Tracks the release-only `Ctrl+Shift` tap gesture and shortcut hotkeys
/// (`Option+Z` / `Alt+Z`, `Ctrl+Option+V` / `Ctrl+Alt+V`).
///
/// `Ctrl+Shift` fires only when both keys are pressed and then cleanly released within [`TAP_WINDOW`]
/// with no intermediate keyDown or extra modifier (Alt/Option/Super/Command), so chords like
/// `Ctrl+Shift+P` are never affected.
#[derive(Debug, Default)]
pub struct ModifierTapDetector {
    ctrl_shift_armed_at: Option<Instant>,
    tainted_by_chord: bool,
}

impl ModifierTapDetector {
    pub fn on_modifiers_changed(&mut self, mods: Modifiers, hotkey: ToggleHotkey) -> bool {
        if hotkey != ToggleHotkey::CtrlShiftTap {
            self.reset();
            return false;
        }

        // Alt/Option or Super/Command makes this a chord until every modifier is released.
        if mods.alt || mods.super_key {
            self.tainted_by_chord = true;
            self.ctrl_shift_armed_at = None;
            return false;
        }

        if mods.ctrl && mods.shift {
            // Auto-repeat re-sends the modifier while it is held: keep the first press time, or
            // a long hold would always count as a quick tap.
            if !self.tainted_by_chord && self.ctrl_shift_armed_at.is_none() {
                self.ctrl_shift_armed_at = Some(Instant::now());
            }
            return false;
        }

        // Trigger when both Control and Shift are released within the tap window.
        if mods.is_empty() {
            let fired = self
                .ctrl_shift_armed_at
                .is_some_and(|t| !self.tainted_by_chord && t.elapsed() <= TAP_WINDOW);
            self.reset();
            return fired;
        }

        false
    }

    pub fn on_key_down(
        &mut self,
        mods: Modifiers,
        key_char: Option<char>,
        hotkey: ToggleHotkey,
    ) -> bool {
        // Any keyDown while modifiers are held taints Ctrl+Shift tap so chords
        // (Ctrl+Shift+P, or Ctrl+C followed by Shift) never false-trigger.
        if self.ctrl_shift_armed_at.is_some() || !mods.is_empty() {
            self.tainted_by_chord = true;
            self.ctrl_shift_armed_at = None;
        } else {
            // Nothing is held any more, although the release of a modifier went elsewhere.
            self.tainted_by_chord = false;
        }

        let ch = key_char.map(|c| c.to_ascii_lowercase());

        match hotkey {
            ToggleHotkey::OptionZ => {
                mods.alt && !mods.ctrl && !mods.shift && !mods.super_key && ch == Some('z')
            }
            ToggleHotkey::CtrlOptionV => {
                mods.ctrl && mods.alt && !mods.shift && !mods.super_key && ch == Some('v')
            }
            ToggleHotkey::CtrlShiftTap | ToggleHotkey::Disabled => false,
        }
    }

    /// The keys being held belong to a chord. Without effect unless both are down.
    pub fn interrupt(&mut self) {
        if self.is_armed() {
            self.ctrl_shift_armed_at = None;
            self.tainted_by_chord = true;
        }
    }

    /// Both keys are held and nothing else has been pressed.
    pub fn is_armed(&self) -> bool {
        self.ctrl_shift_armed_at.is_some()
    }

    pub fn reset(&mut self) {
        self.ctrl_shift_armed_at = None;
        self.tainted_by_chord = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_shift_tap_fires_on_clean_release() {
        let mut det = ModifierTapDetector::default();
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };
        let ctrl_shift = Modifiers {
            ctrl: true,
            shift: true,
            ..Modifiers::NONE
        };
        assert!(!det.on_modifiers_changed(ctrl, ToggleHotkey::CtrlShiftTap));
        assert!(!det.on_modifiers_changed(ctrl_shift, ToggleHotkey::CtrlShiftTap));
        assert!(!det.on_modifiers_changed(ctrl, ToggleHotkey::CtrlShiftTap));
        assert!(det.on_modifiers_changed(Modifiers::NONE, ToggleHotkey::CtrlShiftTap));
    }

    #[test]
    fn auto_repeat_does_not_turn_a_long_hold_into_a_tap() {
        let mut det = ModifierTapDetector::default();
        let ctrl_shift = Modifiers {
            ctrl: true,
            shift: true,
            ..Modifiers::NONE
        };
        det.on_modifiers_changed(ctrl_shift, ToggleHotkey::CtrlShiftTap);
        std::thread::sleep(TAP_WINDOW + Duration::from_millis(30));
        det.on_modifiers_changed(ctrl_shift, ToggleHotkey::CtrlShiftTap);
        assert!(!det.on_modifiers_changed(Modifiers::NONE, ToggleHotkey::CtrlShiftTap));
    }

    #[test]
    fn ctrl_shift_p_chord_does_not_toggle() {
        let mut det = ModifierTapDetector::default();
        let ctrl_shift = Modifiers {
            ctrl: true,
            shift: true,
            ..Modifiers::NONE
        };
        assert!(!det.on_modifiers_changed(ctrl_shift, ToggleHotkey::CtrlShiftTap));
        assert!(!det.on_key_down(ctrl_shift, Some('p'), ToggleHotkey::CtrlShiftTap));
        assert!(!det.on_modifiers_changed(Modifiers::NONE, ToggleHotkey::CtrlShiftTap));
    }

    #[test]
    fn alt_disarms_ctrl_shift_tap() {
        let mut det = ModifierTapDetector::default();
        let ctrl_shift = Modifiers {
            ctrl: true,
            shift: true,
            ..Modifiers::NONE
        };
        let ctrl_shift_alt = Modifiers {
            ctrl: true,
            shift: true,
            alt: true,
            super_key: false,
        };
        assert!(!det.on_modifiers_changed(ctrl_shift, ToggleHotkey::CtrlShiftTap));
        assert!(!det.on_modifiers_changed(ctrl_shift_alt, ToggleHotkey::CtrlShiftTap));
        assert!(!det.on_modifiers_changed(Modifiers::NONE, ToggleHotkey::CtrlShiftTap));
    }

    #[test]
    fn shortcut_hotkeys_match_case_insensitively() {
        let mut det = ModifierTapDetector::default();
        let alt = Modifiers {
            alt: true,
            ..Modifiers::NONE
        };
        let ctrl_alt = Modifiers {
            ctrl: true,
            alt: true,
            ..Modifiers::NONE
        };
        assert!(det.on_key_down(alt, Some('Z'), ToggleHotkey::OptionZ));
        assert!(!det.on_key_down(ctrl_alt, Some('z'), ToggleHotkey::OptionZ));
        assert!(det.on_key_down(ctrl_alt, Some('v'), ToggleHotkey::CtrlOptionV));
        assert!(!det.on_key_down(alt, Some('v'), ToggleHotkey::CtrlOptionV));
        assert!(!det.on_key_down(alt, Some('z'), ToggleHotkey::Disabled));
    }

    /// Letting go of Alt or Super first leaves Ctrl and Shift held, which is no new press of them.
    #[test]
    fn a_chord_with_alt_or_super_is_no_tap_in_whatever_order_it_is_released() {
        const TAP: ToggleHotkey = ToggleHotkey::CtrlShiftTap;
        let ctrl_shift = Modifiers {
            ctrl: true,
            shift: true,
            ..Modifiers::NONE
        };
        let with_alt = Modifiers {
            alt: true,
            ..ctrl_shift
        };
        let with_super = Modifiers {
            super_key: true,
            ..ctrl_shift
        };
        for chord in [with_alt, with_super] {
            let mut det = ModifierTapDetector::default();
            for mods in [ctrl_shift, chord, ctrl_shift, Modifiers::NONE] {
                assert!(!det.on_modifiers_changed(mods, TAP));
            }
            // The next clean tap counts.
            assert!(!det.on_modifiers_changed(ctrl_shift, TAP));
            assert!(det.on_modifiers_changed(Modifiers::NONE, TAP));

            // The desktop may take the release, for example when Super opens a menu. A key without
            // modifiers shows that nothing is held any more.
            det.on_modifiers_changed(chord, TAP);
            assert!(!det.on_key_down(Modifiers::NONE, Some('a'), TAP));
            assert!(!det.on_modifiers_changed(ctrl_shift, TAP));
            assert!(det.on_modifiers_changed(Modifiers::NONE, TAP));
        }
    }
}
