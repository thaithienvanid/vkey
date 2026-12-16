//! The Vietnamese/English toggle: tap Control and Shift together, then release.
//!
//! It fires only if no other key was pressed while the modifiers were held,
//! no other modifier joined in, and the tap was short, so chords such as ⌃⇧P
//! never toggle.

/// Modifier keys currently held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub control: bool,
    pub shift: bool,
    pub option: bool,
    pub command: bool,
}

impl Mods {
    fn none(self) -> bool {
        !(self.control || self.shift || self.option || self.command)
    }
}

/// Longest press, in seconds, that still counts as a tap.
pub const MAX_TAP_SECONDS: f64 = 0.5;

#[derive(Debug, Default)]
pub struct TapToggle {
    held: bool,
    armed_at: Option<f64>,
    spoiled: bool,
}

impl TapToggle {
    /// Call on every modifier change. Returns true when the toggle fires.
    pub fn flags_changed(&mut self, m: Mods, now: f64) -> bool {
        if m.none() {
            let fire = !self.spoiled && self.armed_at.is_some_and(|t| now - t <= MAX_TAP_SECONDS);
            *self = TapToggle::default();
            return fire;
        }
        self.held = true;
        if m.option || m.command {
            self.spoiled = true;
        } else if m.control && m.shift && self.armed_at.is_none() {
            self.armed_at = Some(now);
        }
        false
    }

    /// Call on every key press. A key typed while modifiers are held cancels the tap.
    pub fn key_down(&mut self) {
        if self.held {
            self.spoiled = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: Mods = Mods {
        control: true,
        shift: false,
        option: false,
        command: false,
    };
    const SHIFT: Mods = Mods {
        control: false,
        shift: true,
        option: false,
        command: false,
    };
    const BOTH: Mods = Mods {
        control: true,
        shift: true,
        option: false,
        command: false,
    };
    const CMD_BOTH: Mods = Mods {
        control: true,
        shift: true,
        option: false,
        command: true,
    };
    const NONE: Mods = Mods {
        control: false,
        shift: false,
        option: false,
        command: false,
    };

    #[test]
    fn tap_fires() {
        let mut t = TapToggle::default();
        assert!(!t.flags_changed(CTRL, 0.0));
        assert!(!t.flags_changed(BOTH, 0.05));
        assert!(!t.flags_changed(SHIFT, 0.10));
        assert!(t.flags_changed(NONE, 0.15));
    }

    #[test]
    fn chord_does_not_fire() {
        let mut t = TapToggle::default();
        t.flags_changed(BOTH, 0.0);
        t.key_down(); // ⌃⇧P
        assert!(!t.flags_changed(NONE, 0.1));
    }

    #[test]
    fn extra_modifier_does_not_fire() {
        let mut t = TapToggle::default();
        t.flags_changed(BOTH, 0.0);
        t.flags_changed(CMD_BOTH, 0.05);
        t.flags_changed(BOTH, 0.08);
        assert!(!t.flags_changed(NONE, 0.1));
    }

    #[test]
    fn long_hold_does_not_fire() {
        let mut t = TapToggle::default();
        t.flags_changed(BOTH, 0.0);
        assert!(!t.flags_changed(NONE, 2.0));
    }

    #[test]
    fn shift_alone_does_not_fire() {
        let mut t = TapToggle::default();
        t.flags_changed(SHIFT, 0.0);
        assert!(!t.flags_changed(NONE, 0.1));
    }

    #[test]
    fn typing_between_taps_does_not_block_next_tap() {
        let mut t = TapToggle::default();
        t.key_down(); // ordinary typing, no modifiers held
        t.flags_changed(BOTH, 1.0);
        assert!(t.flags_changed(NONE, 1.1));
    }
}
