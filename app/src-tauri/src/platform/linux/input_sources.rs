//! The user's own lists of keyboards: GNOME's input sources, IBus' preloaded engines and the
//! current Fcitx5 group. An input method outside them can be installed but not switched to.
//!
//! `gsettings` and `gdbus` print GVariant text. Values that VKey did not write are passed back
//! exactly as they were printed.

use std::process::Command;

struct GSettingsList {
    schema: &'static str,
    key: &'static str,
    vkey: &'static str,
}

const GNOME: GSettingsList = GSettingsList {
    schema: "org.gnome.desktop.input-sources",
    key: "sources",
    vkey: "('ibus', 'vkey')",
};
const IBUS: GSettingsList = GSettingsList {
    schema: "org.freedesktop.ibus.general",
    key: "preload-engines",
    vkey: "'vkey'",
};

/// Entries of a Fcitx5 group are `(input method, layout)`; an empty layout means the group's own.
const FCITX5_ENTRY: &str = "('vkey', '')";
const FCITX5_ENTRY_START: &str = "('vkey', ";

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The elements of the first array in GVariant text. An empty array carries its type:
/// `@a(ss) []`.
fn elements(text: &str) -> Option<Vec<&str>> {
    let body = &text[text.find('[')? + 1..];
    let (mut elements, mut start, mut depth) = (Vec::new(), 0, 0);
    let mut quote = None;
    let mut chars = body.char_indices();
    while let Some((at, ch)) = chars.next() {
        match (quote, ch) {
            (Some(_), '\\') => drop(chars.next()),
            (Some(open), _) if ch == open => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(ch),
            (None, '(' | '[') => depth += 1,
            (None, ',' | ']') if depth == 0 => {
                elements.push(body[start..at].trim());
                start = at + 1;
                if ch == ']' {
                    elements.retain(|element| !element.is_empty());
                    return Some(elements);
                }
            }
            (None, ')' | ']') => depth -= 1,
            _ => {}
        }
    }
    None
}

/// `text` with `entry` at the end; `None` if there is nothing to change.
fn with_entry(text: &str, entry: &str, is_vkey: impl Fn(&str) -> bool) -> Option<String> {
    let mut list = elements(text)?;
    if list.iter().any(|e| is_vkey(e)) {
        return None;
    }
    list.push(entry);
    Some(format!("[{}]", list.join(", ")))
}

/// `text` without VKey; `None` if there is nothing to change.
fn without_entry(text: &str, is_vkey: impl Fn(&str) -> bool) -> Option<String> {
    let list = elements(text)?;
    let rest: Vec<_> = list.iter().copied().filter(|e| !is_vkey(e)).collect();
    (rest.len() < list.len()).then(|| format!("[{}]", rest.join(", ")))
}

impl GSettingsList {
    fn change(&self, edit: impl FnOnce(&str) -> Option<String>) {
        if let Some(list) = output("gsettings", &["get", self.schema, self.key])
            && let Some(changed) = edit(&list)
        {
            let _ = output("gsettings", &["set", self.schema, self.key, &changed]);
        }
    }

    fn add_vkey(&self) {
        self.change(|list| with_entry(list, self.vkey, |e| e == self.vkey));
    }

    fn remove_vkey(&self) {
        self.change(|list| without_entry(list, |e| e == self.vkey));
    }
}

/// Add VKey to the list that the desktop restores at login.
pub fn add_to_desktop() {
    let is_gnome = std::env::var("XDG_CURRENT_DESKTOP")
        .is_ok_and(|desktops| super::has_desktop(&desktops, "GNOME"));
    if is_gnome { GNOME } else { IBUS }.add_vkey();
}

/// Remove VKey, and nothing else, from the lists of the desktop.
pub fn remove_from_desktop() {
    GNOME.remove_vkey();
    IBUS.remove_vkey();
}

/// Call Fcitx5's controller, the D-Bus interface behind its own configuration tool.
fn fcitx5(method: &str, args: &[&str]) -> Option<String> {
    let method = format!("org.fcitx.Fcitx.Controller1.{method}");
    let mut call = vec![
        "call",
        "--session",
        "--timeout=3",
        "--dest=org.fcitx.Fcitx5",
        "--object-path=/controller",
        "--method",
        &method,
    ];
    call.extend(args);
    output("gdbus", &call)
}

/// Whether the running Fcitx5 has loaded VKey.
pub fn fcitx5_knows_vkey() -> bool {
    fcitx5("AvailableInputMethods", &[])
        .as_deref()
        .and_then(elements)
        .is_some_and(|all| all.iter().any(|e| e.starts_with(FCITX5_ENTRY_START)))
}

/// The input methods the user switches between in Fcitx5.
pub struct Fcitx5Group {
    name: String,
    /// `('keyboard layout', [entries])`
    info: String,
}

impl Fcitx5Group {
    pub fn current() -> Option<Self> {
        // `('Default',)`
        let reply = fcitx5("CurrentInputMethodGroup", &[])?;
        let name = reply.strip_prefix('(')?.strip_suffix(",)")?.to_string();
        let info = fcitx5("InputMethodGroupInfo", &[&name])?;
        Some(Self { name, info })
    }

    fn is_vkey(entry: &str) -> bool {
        entry.starts_with(FCITX5_ENTRY_START)
    }

    pub fn has_vkey(&self) -> bool {
        elements(&self.info).is_some_and(|list| list.iter().any(|e| Self::is_vkey(e)))
    }

    fn layout(&self) -> Option<&str> {
        let (layout, _) = self.info.strip_prefix('(')?.split_once(", ")?;
        Some(layout)
    }

    fn set(&self, entries: Option<String>) {
        if let (Some(entries), Some(layout)) = (entries, self.layout()) {
            fcitx5("SetInputMethodGroupInfo", &[&self.name, layout, &entries]);
        }
    }

    pub fn add_vkey(&self) {
        self.set(with_entry(&self.info, FCITX5_ENTRY, Self::is_vkey));
    }

    pub fn remove_vkey(&self) {
        self.set(without_entry(&self.info, Self::is_vkey));
    }
}

pub fn switch_fcitx5_to_vkey() {
    fcitx5("SetCurrentIM", &["vkey"]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_split_into_their_elements() {
        for (text, wanted) in [
            ("@a(ss) []\n", Some(vec![])),
            (
                "['a, b', \"it's]\", 'c\\']']",
                Some(vec!["'a, b'", "\"it's]\"", "'c\\']'"]),
            ),
            (
                "('us', [('keyboard-us', ''), ('unikey', 'us')])",
                Some(vec!["('keyboard-us', '')", "('unikey', 'us')"]),
            ),
            ("garbage", None),
            ("['unfinished", None),
        ] {
            assert_eq!(elements(text), wanted, "{text}");
        }
    }

    #[test]
    fn vkey_is_added_once_and_removed_alone() {
        let vkey = GNOME.vkey;
        let is_vkey = |e: &str| e == vkey;
        let before = "[('xkb', 'us'), ('ibus', 'vkey-other')]";
        let after = "[('xkb', 'us'), ('ibus', 'vkey-other'), ('ibus', 'vkey')]";
        assert_eq!(with_entry(before, vkey, is_vkey).as_deref(), Some(after));
        assert_eq!(with_entry(after, vkey, is_vkey), None);
        assert_eq!(without_entry(after, is_vkey).as_deref(), Some(before));
        assert_eq!(without_entry(before, is_vkey), None);
        assert_eq!(
            with_entry("@a(ss) []", vkey, is_vkey),
            Some(format!("[{vkey}]"))
        );
        assert_eq!(with_entry("garbage", vkey, is_vkey), None);
    }

    #[test]
    fn a_fcitx5_group_keeps_its_layout_and_entry_layouts() {
        let group = Fcitx5Group {
            name: "'Default'".into(),
            info: "('us', [('keyboard-us', ''), ('vkey', 'us')])".into(),
        };
        assert!(group.has_vkey());
        assert_eq!(group.layout(), Some("'us'"));
        assert_eq!(
            without_entry(&group.info, Fcitx5Group::is_vkey).as_deref(),
            Some("[('keyboard-us', '')]")
        );
    }

    /// Needs a session whose Fcitx5 has VKey's addon loaded and VKey outside the group.
    #[test]
    #[ignore = "changes the current group of the running Fcitx5"]
    fn a_running_fcitx5_group_gains_and_loses_vkey() {
        let has_vkey = || Fcitx5Group::current().unwrap().has_vkey();
        assert!(fcitx5_knows_vkey());
        assert!(!has_vkey());
        Fcitx5Group::current().unwrap().add_vkey();
        assert!(has_vkey());
        Fcitx5Group::current().unwrap().remove_vkey();
        assert!(!has_vkey());
    }
}
