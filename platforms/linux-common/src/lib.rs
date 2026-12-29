//! What the IBus and Fcitx5 front ends have in common: X11 keysyms and modifiers, safe in-place
//! editing, and clipboard access.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use vkey_adapter::{KeyInput, Modifiers, TextField};
use vkey_config::{AppsConfig, CompositionStrategy};
use vkey_engine::Key;

pub const SHIFT_MASK: u32 = 1 << 0;
pub const CONTROL_MASK: u32 = 1 << 2;
pub const MOD1_MASK: u32 = 1 << 3;
pub const MOD4_MASK: u32 = 1 << 6;
/// GTK reports a held Super here, sometimes without `MOD4_MASK`.
pub const SUPER_MASK: u32 = 1 << 26;

pub const XK_BACKSPACE: u32 = 0xff08;
const XK_TAB: u32 = 0xff09;
pub const XK_RETURN: u32 = 0xff0d;
pub const XK_ESCAPE: u32 = 0xff1b;
const XK_ISO_LEFT_TAB: u32 = 0xfe20;
const XK_DEAD_FIRST: u32 = 0xfe50;
const XK_DEAD_LAST: u32 = 0xfe93;
const XK_MULTI_KEY: u32 = 0xff20;
const XK_KP_SPACE: u32 = 0xff80;
const XK_KP_TAB: u32 = 0xff89;
const XK_KP_ENTER: u32 = 0xff8d;
const NO_SYMBOL: u32 = 0;
const XK_VOID_SYMBOL: u32 = 0x00ff_ffff;

pub const XK_SHIFT_L: u32 = 0xffe1;
const XK_SHIFT_R: u32 = 0xffe2;
pub const XK_CONTROL_L: u32 = 0xffe3;
const XK_CONTROL_R: u32 = 0xffe4;
const XK_META_L: u32 = 0xffe7;
const XK_META_R: u32 = 0xffe8;
const XK_ALT_L: u32 = 0xffe9;
const XK_ALT_R: u32 = 0xffea;
const XK_SUPER_L: u32 = 0xffeb;
const XK_SUPER_R: u32 = 0xffec;

const CLIPBOARD_TIMEOUT: Duration = Duration::from_millis(400);
/// As much as a macro inserts.
const CLIPBOARD_MAX_BYTES: u64 = 64 * 1024;

/// Convert the X11 modifier bitmask used by both IBus and Fcitx5.
pub fn modifiers(state: u32) -> Modifiers {
    Modifiers {
        ctrl: state & CONTROL_MASK != 0,
        shift: state & SHIFT_MASK != 0,
        alt: state & MOD1_MASK != 0,
        super_key: state & (MOD4_MASK | SUPER_MASK) != 0,
    }
}

/// True for keys that only change modifier, lock or layout-group state. They never end a word.
pub fn is_modifier_keysym(keysym: u32) -> bool {
    matches!(
        keysym,
        0xffe1..=0xffee      // Shift .. Hyper
            | 0xfe01..=0xfe13 // ISO locks, level 3/5 (AltGr) and group shifts
            | 0xff14          // Scroll_Lock
            | 0xff7e | 0xff7f // Mode_switch, Num_Lock
    )
}

/// Modifier state immediately after a modifier press or release (`state` is the state before it).
pub fn modifiers_after(keysym: u32, state: u32, pressed: bool) -> Modifiers {
    let mut mods = modifiers(state);
    match keysym {
        XK_SHIFT_L | XK_SHIFT_R => mods.shift = pressed,
        XK_CONTROL_L | XK_CONTROL_R => mods.ctrl = pressed,
        XK_ALT_L | XK_ALT_R | XK_META_L | XK_META_R => mods.alt = pressed,
        XK_SUPER_L | XK_SUPER_R => mods.super_key = pressed,
        _ => {}
    }
    mods
}

/// Unicode character produced by a keysym, if printable.
pub fn keysym_to_char(keysym: u32) -> Option<char> {
    match keysym {
        0x0020..=0x007e | 0x00a0..=0x00ff => char::from_u32(keysym),
        0x0100_0000..=0x0110_ffff => {
            char::from_u32(keysym - 0x0100_0000).filter(|c| !c.is_control())
        }
        _ => None,
    }
}

/// Map a non-modifier keysym to an engine key. `None` means the key has nothing to do with text
/// (volume, brightness, ...) and must leave the current word alone.
///
/// Anything unknown that the application may act on (F-keys, Insert, Menu, dead keys, keypad)
/// maps to `Key::Nav`: the word is finished first, then the key reaches the application. Keypad
/// digits therefore stay digits in VNI.
pub fn keysym_to_engine_key(keysym: u32) -> Option<Key> {
    match keysym {
        XK_BACKSPACE => Some(Key::Backspace),
        XK_ESCAPE => Some(Key::Escape),
        XK_RETURN | XK_KP_ENTER => Some(Key::Boundary('\n')),
        XK_TAB | XK_KP_TAB | XK_ISO_LEFT_TAB => Some(Key::Boundary('\t')),
        XK_KP_SPACE => Some(Key::Boundary(' ')),
        // Keys without a meaning in the layout.
        NO_SYMBOL | XK_VOID_SYMBOL => None,
        // XF86 multimedia and vendor keys.
        0x1000_0000..=0x1fff_ffff => None,
        _ => Some(keysym_to_char(keysym).map_or(Key::Nav, Key::Char)),
    }
}

/// Describe a press of a non-modifier key to the typing session.
pub fn key_input(keysym: u32, mods: Modifiers) -> KeyInput {
    KeyInput {
        sequence_keys: match keysym {
            XK_DEAD_FIRST..=XK_DEAD_LAST => 1,
            // The shortest sequences; longer ones are rare and only lose their last keys.
            XK_MULTI_KEY => 2,
            _ => 0,
        },
        ..KeyInput::new(keysym_to_engine_key(keysym), keysym_to_char(keysym), mods)
    }
}

/// Composition strategy on Linux. The default is always the preedit: replacing text in place
/// needs an application that reports surrounding text correctly, so it is opt-in per app.
pub fn wants_direct_replace(apps: &AppsConfig, app_id: &str) -> bool {
    apps.rule_for(app_id)
        .is_some_and(|rule| rule.strategy == CompositionStrategy::DirectReplace)
}

/// Guards in-place replacement (commit plus "delete surrounding text"), the only way to type with
/// no composition underline in applications that always draw one.
///
/// Deleting text we did not type is unacceptable, so a word is edited in place only if the
/// application reported its text when the word started, and each edit first checks that the text
/// before the caret is still that word and the text after it is unchanged. Reports arrive with a
/// delay while typing fast; any earlier state of the same word is therefore accepted too. A click
/// inside the word looks like one, except for the text after the caret.
#[derive(Debug, Default)]
pub struct InPlaceEditor {
    around: Option<Surroundings>,
    word: Option<InPlaceWord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Surroundings {
    /// The end of the text before the caret or selection.
    before: String,
    /// The start of the text after the caret or selection.
    after: String,
    /// The end of the selected text, or empty.
    selected: String,
    /// The caret is at the end of the selection. Text is deleted relative to the caret, so the
    /// word before the selection is out of reach.
    caret_after_selection: bool,
}

#[derive(Debug)]
struct InPlaceWord {
    context: String,
    after: String,
    states: Vec<String>,
    /// The report when the word began, if that replaces selected text. The application may not have
    /// reported the replacement yet.
    replaces: Option<Surroundings>,
    /// The word before, if the last report still showed it when this one began. Later reports show
    /// it with a separator that had not been reported yet.
    previous: Option<Box<InPlaceWord>>,
}

impl InPlaceEditor {
    const CONTEXT_CHARS: usize = 16;
    /// Enough for two words of the engine's limit, a separator after each, and the context.
    const BEFORE_CHARS: usize = 256;

    /// The application's text around the caret. `caret` and `anchor` count characters.
    pub fn set_surrounding(&mut self, text: &str, caret: u32, anchor: u32) {
        let (start, end) = (caret.min(anchor) as usize, caret.max(anchor) as usize);
        let split = split_at_char(text, start).and_then(|(before, rest)| {
            let (selected, after) = split_at_char(rest, end - start)?;
            Some((before, selected, after))
        });
        self.around = split.map(|(before, selected, after)| Surroundings {
            before: last_chars(before, Self::BEFORE_CHARS).to_string(),
            after: after.chars().take(Self::CONTEXT_CHARS).collect(),
            selected: last_chars(selected, Self::BEFORE_CHARS).to_string(),
            caret_after_selection: caret > anchor,
        });
    }

    pub fn clear_surrounding(&mut self) {
        *self = Self::default();
    }

    /// The word is over and typing goes on somewhere else.
    pub fn forget_word(&mut self) {
        self.word = None;
    }
}

/// `text` before and after its first `chars` characters, or `None` if it is shorter.
fn split_at_char(text: &str, chars: usize) -> Option<(&str, &str)> {
    let mut ends = text.char_indices().map(|(at, _)| at).chain([text.len()]);
    text.split_at_checked(ends.nth(chars)?)
}

fn last_chars(text: &str, chars: usize) -> &str {
    let start = chars
        .checked_sub(1)
        .and_then(|skip| text.char_indices().nth_back(skip));
    start.map_or(text, |(at, _)| &text[at..])
}

impl InPlaceWord {
    /// `word` typed between `before` and `after`.
    fn new(before: &str, word: &str, after: &str) -> Self {
        Self {
            context: last_chars(before, InPlaceEditor::CONTEXT_CHARS).to_string(),
            after: after.to_string(),
            states: vec![word.to_string()],
            replaces: None,
            previous: None,
        }
    }

    /// Whether `before` ends with this word, as it is or was a moment ago.
    fn ends(&self, before: &str) -> bool {
        let at_word = |context_ends: &dyn Fn(&str) -> bool| {
            self.states
                .iter()
                .filter_map(|state| before.strip_suffix(state.as_str()))
                .any(context_ends)
        };
        // A short context is all the text there was, so there may be no more now.
        let is_all = self.context.chars().count() < InPlaceEditor::CONTEXT_CHARS;
        let in_context = |rest: &str| {
            if is_all {
                rest == self.context
            } else {
                rest.ends_with(self.context.as_str())
            }
        };
        at_word(&in_context)
            || self.previous.as_ref().is_some_and(|previous| {
                let after_separator = |rest: &str| {
                    let mut chars = rest.chars();
                    chars.next_back().is_some() && previous.ends(chars.as_str())
                };
                previous.ends(before) || at_word(&after_separator)
            })
    }
}

impl TextField for InPlaceEditor {
    fn begin_word(&mut self) -> bool {
        let previous = self
            .caret_is_at_word()
            .then(|| self.word.take())
            .flatten()
            .map(|word| {
                Box::new(InPlaceWord {
                    previous: None,
                    ..word
                })
            });
        self.word = self.around.as_ref().map(|around| InPlaceWord {
            previous,
            replaces: around.caret_after_selection.then(|| around.clone()),
            ..InPlaceWord::new(&around.before, "", &around.after)
        });
        self.word.is_some()
    }

    fn word_is_now(&mut self, preview: &str) {
        if let Some(word) = &mut self.word {
            word.states.push(preview.to_string());
        }
    }

    fn caret_is_at_word(&self) -> bool {
        let (Some(around), Some(word)) = (&self.around, &self.word) else {
            return false;
        };
        if around.caret_after_selection {
            return word.replaces.as_ref() == Some(around);
        }
        around.after == word.after && word.ends(&around.before)
    }

    fn has_selection(&self) -> bool {
        self.around.as_ref().is_some_and(|a| !a.selected.is_empty())
    }

    fn resume_word(&mut self, word: &str, separator: char) -> bool {
        self.word = self
            .around
            .as_ref()
            .filter(|around| around.selected.is_empty())
            .and_then(|around| {
                let before = around.before.strip_suffix(separator)?.strip_suffix(word)?;
                Some(InPlaceWord::new(before, word, &around.after))
            });
        self.word.is_some()
    }
}

/// The text that `program` prints before `deadline`. Anything that is not text, such as a picture or
/// an unknown encoding, counts as nothing.
fn run_until(deadline: Instant, program: &str, args: &[&str]) -> Option<String> {
    let time_left = deadline.checked_duration_since(Instant::now())?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let (send, output) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(CLIPBOARD_MAX_BYTES).read_to_end(&mut buf);
        let _ = send.send(buf);
    });

    // The clipboard owner may be the very application waiting for this key event, so an
    // unbounded wait here could freeze it.
    let bytes = output.recv_timeout(time_left);
    // It has printed everything, or it is stuck.
    let _ = child.kill();
    let _ = child.wait();
    let bytes = bytes.ok().filter(|bytes| !bytes.is_empty())?;
    let is_cut = bytes.len() as u64 >= CLIPBOARD_MAX_BYTES;
    clipboard_text(bytes, is_cut)
}

/// `is_cut`: the last character may be incomplete.
fn clipboard_text(mut bytes: Vec<u8>, is_cut: bool) -> Option<String> {
    if is_cut
        && let Err(error) = std::str::from_utf8(&bytes)
        && error.error_len().is_none()
    {
        bytes.truncate(error.valid_up_to());
    }
    // Neither D-Bus nor C strings can carry a NUL, which would cost the whole text.
    bytes.retain(|byte| *byte != 0);
    String::from_utf8(bytes).ok()
}

/// Read the desktop clipboard (Wayland `wl-paste`, or X11 `xclip`/`xsel`), only when a macro asks.
///
/// Wayland desktops share their clipboard with X11. That way comes first, because `wl-paste` may have
/// to open a window on GNOME, which takes the focus from the application that is being typed in.
pub fn read_clipboard() -> Option<String> {
    let deadline = Instant::now() + CLIPBOARD_TIMEOUT;
    let is_set = |name| std::env::var_os(name).is_some();
    let x11 = is_set("DISPLAY")
        .then(|| {
            let xclip = ["-o", "-selection", "clipboard", "-t", "UTF8_STRING"];
            run_until(deadline, "xclip", &xclip)
                .or_else(|| run_until(deadline, "xsel", &["--clipboard", "--output"]))
        })
        .flatten();
    x11.or_else(|| {
        is_set("WAYLAND_DISPLAY")
            // Without a type, it would print a picture if there is no text, and with just `text`
            // the HTML that browsers add to a picture.
            .then(|| {
                ["text/plain;charset=utf-8", "text/plain"]
                    .iter()
                    .find_map(|kind| {
                        run_until(deadline, "wl-paste", &["--no-newline", "--type", kind])
                    })
            })
            .flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use vkey_adapter::{GlobalState, SessionAction, TypingSession};

    #[test]
    fn keysyms_map_to_the_right_engine_keys() {
        assert_eq!(keysym_to_engine_key(u32::from('a')), Some(Key::Char('a')));
        assert_eq!(
            keysym_to_engine_key(0x0100_1ebf),
            Some(Key::Char('ế')),
            "Unicode keysyms"
        );
        for finishes_word in [
            0xffbe, 0xff63, 0xff67, 0xffb1, 0xffab, 0xff96, 0xfe51, 0xffff,
        ] {
            assert_eq!(keysym_to_engine_key(finishes_word), Some(Key::Nav));
        }
        for no_text in [0x1008_ff13, NO_SYMBOL, XK_VOID_SYMBOL] {
            assert_eq!(keysym_to_engine_key(no_text), None);
        }
        for modifier in [0xffe5, 0xff7f, 0xfe03, 0xffe7] {
            assert!(is_modifier_keysym(modifier));
        }
        assert!(!is_modifier_keysym(XK_ISO_LEFT_TAB));
    }

    #[test]
    fn a_word_begun_in_an_empty_field_is_not_found_in_other_text() {
        let mut editor = InPlaceEditor::default();
        editor.set_surrounding("", 0, 0);
        assert!(editor.begin_word());
        editor.word_is_now("vi");
        editor.set_surrounding("vi", 2, 2);
        assert!(editor.caret_is_at_word());
        for second_word in [false, true] {
            if second_word {
                editor.set_surrounding("vi", 2, 2);
                assert!(editor.begin_word());
                editor.word_is_now("n");
                editor.set_surrounding("vi n", 4, 4);
                assert!(editor.caret_is_at_word());
            }
            for other in ["Hello world", "Hello vi"] {
                let caret = other.len() as u32;
                editor.set_surrounding(other, caret, caret);
                assert!(!editor.caret_is_at_word(), "{other:?} {second_word}");
            }
        }
    }

    #[test]
    fn a_report_that_lags_behind_does_not_end_the_next_word() {
        let mut editor = InPlaceEditor::default();
        editor.set_surrounding("xin ", 4, 4);
        assert!(editor.begin_word());
        for state in ["t", "ti", "tiếng"] {
            editor.word_is_now(state);
        }
        // The space is typed, but the application has only reported the word.
        editor.set_surrounding("xin tiếng", 9, 9);
        assert!(editor.begin_word());
        editor.word_is_now("v");
        editor.word_is_now("vi");
        for (text, ok) in [
            ("xin tiếng", true),
            ("xin tiếng ", true),
            ("xin tiếng v", true),
            ("xin tiếng vi", true),
            ("xin tiếng x", false),
            ("xin khác vi", false),
        ] {
            let caret = text.chars().count() as u32;
            editor.set_surrounding(text, caret, caret);
            assert_eq!(editor.caret_is_at_word(), ok, "{text:?}");
        }
        editor.set_surrounding("xin tiếng vi", 9, 9);
        assert!(!editor.caret_is_at_word(), "clicked behind the word before");
    }

    #[test]
    fn dead_keys_and_compose_are_left_to_the_system() {
        for (start, following) in [(0xfe51, 1), (XK_MULTI_KEY, 2)] {
            let global = GlobalState::from_snapshot(
                "/nonexistent".into(),
                vkey_config::ConfigSnapshot::default(),
            );
            let field = InPlaceEditor::default();
            let mut session = TypingSession::new(global, field, wants_direct_replace);
            session.activate("app", false);
            let mut press =
                |keysym| session.process_key(key_input(keysym, Modifiers::NONE), || None);
            press(start);
            for _ in 0..following {
                assert_eq!(press(u32::from('e')), SessionAction::PassThrough);
            }
            assert_ne!(press(u32::from('e')), SessionAction::PassThrough);
        }
    }

    #[test]
    fn in_place_edits_require_the_caret_to_stay_at_the_word() {
        let mut editor = InPlaceEditor::default();
        assert!(!editor.begin_word(), "no surrounding text reported");
        editor.set_surrounding("xin ", 4, 4);
        assert!(editor.begin_word());
        editor.word_is_now("c");
        editor.word_is_now("ch");
        for (text, caret, ok) in [
            ("xin ", 4, true), // report still in flight
            ("xin c", 5, true),
            ("xin ch", 6, true),
            ("xin ch", 3, false), // clicked elsewhere
            ("xin chch", 8, false),
            ("ch", 2, false), // another field
        ] {
            editor.set_surrounding(text, caret, caret);
            assert_eq!(editor.caret_is_at_word(), ok, "{text:?} at {caret}");
        }
        editor.set_surrounding("short", 9, 9);
        assert!(!editor.begin_word(), "caret outside the text");
    }

    #[test]
    fn a_click_inside_the_word_and_a_selection_stop_the_edit() {
        let mut editor = InPlaceEditor::default();
        editor.set_surrounding("xin  chào", 4, 4);
        assert!(editor.begin_word());
        for state in ["t", "ti", "tie", "tien", "tieng"] {
            editor.word_is_now(state);
        }
        for (text, caret, anchor, ok, why) in [
            ("xin tieng chào", 9, 9, true, "at the end"),
            ("xin ti chào", 6, 6, true, "a late report"),
            ("xin tieng chào", 6, 6, false, "a click inside the word"),
            (
                "xin tieng123 chào",
                9,
                12,
                true,
                "completion after the caret",
            ),
            (
                "xin tieng123 chào",
                12,
                9,
                false,
                "completion before the caret",
            ),
        ] {
            editor.set_surrounding(text, caret, anchor);
            assert_eq!(editor.caret_is_at_word(), ok, "{why}");
            assert_eq!(editor.has_selection(), caret != anchor, "{why}");
        }
    }

    #[test]
    fn a_word_typed_over_a_selection_goes_on() {
        let mut editor = InPlaceEditor::default();
        // Selected from left to right, so the caret is behind it.
        editor.set_surrounding("xin chào bạn", 8, 4);
        assert!(editor.begin_word());
        editor.word_is_now("t");
        // The application has not reported the new text yet.
        editor.set_surrounding("xin chào bạn", 8, 4);
        assert!(editor.caret_is_at_word());
        editor.set_surrounding("xin t bạn", 5, 5);
        assert!(editor.caret_is_at_word());
        editor.set_surrounding("xin t bạn", 5, 4);
        assert!(!editor.caret_is_at_word(), "selected something else");
    }

    #[test]
    fn a_word_from_before_a_reset_proves_nothing() {
        let mut editor = InPlaceEditor::default();
        editor.set_surrounding("xin ", 4, 4);
        assert!(editor.begin_word());
        editor.word_is_now("t");
        editor.word_is_now("ti");
        editor.set_surrounding("xin ti", 6, 6);
        editor.forget_word();
        assert!(editor.begin_word());
        editor.word_is_now("s");
        editor.set_surrounding("xin t", 5, 5);
        assert!(!editor.caret_is_at_word());
    }

    #[test]
    fn only_the_text_near_the_caret_is_kept() {
        let mut editor = InPlaceEditor::default();
        let page = "chữ ".repeat(5_000);
        let caret = page.chars().count() as u32;
        let text = format!("{page}sau");
        editor.set_surrounding(&text, caret, caret);
        let around = editor.around.as_ref().unwrap();
        assert!(page.ends_with(&around.before) && around.before.len() < 1_000);
        assert_eq!(around.after, "sau");
        assert!(editor.begin_word());
        editor.word_is_now("tiếng");
        editor.set_surrounding(&format!("{page}tiếngsau"), caret + 5, caret + 5);
        assert!(editor.caret_is_at_word());
        editor.set_surrounding("chữ", 3, 4);
        assert!(!editor.caret_is_at_word(), "anchor outside the text");
    }

    #[test]
    fn a_held_super_key_is_seen_in_either_mask() {
        for mask in [MOD4_MASK, SUPER_MASK] {
            assert!(modifiers(mask).super_key);
            assert!(modifiers_after(XK_SHIFT_L, mask | SHIFT_MASK, false).super_key);
            assert!(!modifiers_after(XK_SUPER_L, mask, false).super_key);
        }
    }

    #[test]
    fn the_clipboard_gives_text_or_nothing() {
        let text = |bytes: &[u8], is_cut| clipboard_text(bytes.to_vec(), is_cut);
        assert_eq!(text("Việt".as_bytes(), false).as_deref(), Some("Việt"));
        assert_eq!(text(b"a\0b\0", false).as_deref(), Some("ab"));
        assert_eq!(text(b"\x89PNG\0\xff", false), None);
        assert_eq!(text(b"caf\xe9", false), None, "Latin-1");
        let cut = &"Việ".as_bytes()[..4];
        assert_eq!(text(cut, true).as_deref(), Some("Vi"));
        assert_eq!(text(cut, false), None);
    }

    #[test]
    fn a_word_is_resumed_only_where_it_stands() {
        let mut editor = InPlaceEditor::default();
        editor.set_surrounding("xin việt ", 9, 9);
        assert!(editor.resume_word("việt", ' '));
        editor.set_surrounding("xin việt", 8, 8);
        assert!(editor.caret_is_at_word());
        editor.set_surrounding("xin việt chào", 9, 13);
        assert!(
            !editor.resume_word("việt", ' '),
            "Backspace deletes a selection"
        );
        editor.set_surrounding("somewhere else ", 15, 15);
        assert!(!editor.resume_word("việt", ' '));
    }

    #[cfg(unix)]
    #[test]
    fn a_stuck_clipboard_tool_is_abandoned() {
        let start = Instant::now();
        let soon = || Instant::now() + CLIPBOARD_TIMEOUT;
        assert_eq!(run_until(soon(), "sleep", &["5"]), None);
        assert!(start.elapsed() < Duration::from_secs(2));
        assert_eq!(run_until(soon(), "printf", &["ok"]).as_deref(), Some("ok"));
        assert_eq!(run_until(soon(), "no-such-clipboard-tool", &[]), None);
        let start = Instant::now();
        let closes_early = ["-c", "printf ok; exec sleep 5 >&-"];
        assert_eq!(
            run_until(soon(), "sh", &closes_early).as_deref(),
            Some("ok")
        );
        assert_eq!(run_until(soon(), "true", &[]), None, "no text");
        assert_eq!(run_until(start, "printf", &["late"]), None);
        assert!(start.elapsed() < Duration::from_secs(2));
        let long = run_until(soon(), "sh", &["-c", "yes chữ"]).unwrap();
        assert!(long.len() as u64 <= CLIPBOARD_MAX_BYTES && long.starts_with("chữ\n"));
    }
}
