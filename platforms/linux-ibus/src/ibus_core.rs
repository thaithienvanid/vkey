use std::sync::Arc;
use vkey_adapter::{GlobalState, SessionAction, TextEdit, TypingSession};
use vkey_linux_common as linux;

const IBUS_RELEASE_MASK: u32 = 1 << 30;
const IBUS_CAP_SURROUNDING_TEXT: u32 = 1 << 5;
const IBUS_INPUT_PURPOSE_PASSWORD: u32 = 8;
const IBUS_INPUT_PURPOSE_PIN: u32 = 9;

/// GNOME Shell and the IBus panel show the symbol of the property with exactly this key.
pub const PROP_MODE_KEY: &str = "InputMode";

/// Protocol-agnostic IBus engine actions emitted by `IbusEngineCore` and dispatched over D-Bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IbusAction {
    UpdatePreedit {
        text: String,
        cursor_pos: u32,
        visible: bool,
        underline: bool,
    },
    HidePreedit,
    CommitText(String),
    DeleteSurrounding {
        offset: i32,
        nchars: u32,
    },
    UpdateModeProperty {
        is_vi: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IbusResponse {
    pub handled: bool,
    pub actions: Vec<IbusAction>,
}

/// Application id from an IBus client name, which has the form `toolkit:program`
/// (`gtk3-im:firefox`). Clients that do not name a program (GNOME Shell on Wayland, Qt, XIM) have
/// no application id, and per-app rules do not apply to them.
pub fn app_id_from_client(client: &str) -> &str {
    client.split_once(':').map_or("", |(_, program)| program)
}

/// Protocol-agnostic IBus engine session compiled and unit-tested on all platforms.
pub struct IbusEngineCore {
    session: TypingSession<linux::InPlaceEditor>,
    /// The client can report the text around the caret.
    reports_text: bool,
    /// Password and PIN fields: every key goes straight to the application.
    secret_field: bool,
}

impl IbusEngineCore {
    pub fn new(global: Arc<GlobalState>) -> Self {
        Self {
            session: TypingSession::new(
                global,
                linux::InPlaceEditor::default(),
                linux::wants_direct_replace,
            ),
            reports_text: false,
            secret_field: false,
        }
    }

    pub fn is_vi(&self) -> bool {
        self.session.is_vi()
    }

    pub fn set_capabilities(&mut self, caps: u32) {
        self.reports_text = caps & IBUS_CAP_SURROUNDING_TEXT != 0;
        if !self.reports_text {
            self.session.field.clear_surrounding();
        }
    }

    pub fn set_surrounding_text(&mut self, text: &str, caret: u32, anchor: u32) {
        if self.reports_text {
            self.session.field.set_surrounding(text, caret, anchor);
        }
    }

    /// In-place replacement needs the client to keep reporting its surrounding text.
    pub fn needs_surrounding_text(&self) -> bool {
        self.session.wants_in_place()
    }

    pub fn set_content_type(&mut self, purpose: u32) -> Vec<IbusAction> {
        let secret = matches!(
            purpose,
            IBUS_INPUT_PURPOSE_PASSWORD | IBUS_INPUT_PURPOSE_PIN
        );
        let pending = (secret && !self.secret_field)
            .then(|| self.session.flush())
            .flatten();
        self.secret_field = secret;
        self.session.set_blocked(secret);
        pending.map(edit_actions).unwrap_or_default()
    }

    fn mode_property(&self) -> IbusAction {
        IbusAction::UpdateModeProperty {
            is_vi: self.is_vi(),
        }
    }

    /// `client` is the IBus client name when the daemon supports `FocusInId`.
    pub fn focus_in(&mut self, client: Option<&str>) {
        let app_id = client
            .map_or(self.session.app_id(), app_id_from_client)
            .to_string();
        self.session.activate(&app_id, false);
        // The client may have described the field before giving it focus.
        self.session.set_blocked(self.secret_field);
        self.session.field.clear_surrounding();
    }

    /// Focus is leaving or the client reset the context (for example after a mouse click).
    ///
    /// The preedit is sent in `IBUS_ENGINE_PREEDIT_COMMIT` mode, so the daemon or the client
    /// commits what is on screen exactly once. Committing here as well would duplicate the word.
    pub fn reset(&mut self) {
        self.session.reset();
        self.session.field.forget_word();
    }

    pub fn property_activate(&mut self, prop_name: &str) -> Vec<IbusAction> {
        if prop_name == PROP_MODE_KEY {
            let action = self.session.toggle();
            return self.respond(action).actions;
        }
        Vec::new()
    }

    pub fn process_key_event<F>(
        &mut self,
        keyval: u32,
        _keycode: u32,
        state: u32,
        clipboard_fn: F,
    ) -> IbusResponse
    where
        F: FnOnce() -> Option<String>,
    {
        let is_release = (state & IBUS_RELEASE_MASK) != 0;

        if linux::is_modifier_keysym(keyval) {
            let mods = linux::modifiers_after(keyval, state, !is_release);
            let action = self.session.modifiers_changed(mods);
            return IbusResponse {
                // The application must still see the modifier being released.
                handled: false,
                ..self.respond(action)
            };
        }
        if is_release {
            return IbusResponse::default();
        }
        let input = linux::key_input(keyval, linux::modifiers(state));
        let action = self.session.process_key(input, clipboard_fn);
        self.respond(action)
    }

    fn respond(&self, action: SessionAction) -> IbusResponse {
        match action {
            SessionAction::PassThrough => IbusResponse::default(),
            SessionAction::Consume => IbusResponse {
                handled: true,
                actions: Vec::new(),
            },
            SessionAction::Compose { text, .. } if text.is_empty() => IbusResponse {
                handled: true,
                actions: vec![IbusAction::HidePreedit],
            },
            SessionAction::Compose { text, underline } => IbusResponse {
                handled: true,
                actions: vec![IbusAction::UpdatePreedit {
                    cursor_pos: text.chars().count() as u32,
                    text,
                    visible: true,
                    underline,
                }],
            },
            SessionAction::Edit { edit, pass_key } => IbusResponse {
                handled: !pass_key,
                actions: edit_actions(edit),
            },
            SessionAction::Toggled { pending, .. } => {
                let mut actions = pending.map(edit_actions).unwrap_or_default();
                actions.push(self.mode_property());
                IbusResponse {
                    handled: true,
                    actions,
                }
            }
        }
    }
}

fn edit_actions(edit: TextEdit) -> Vec<IbusAction> {
    let mut actions = Vec::new();
    let text = match edit {
        TextEdit::Commit(text) => {
            actions.push(IbusAction::HidePreedit);
            text
        }
        TextEdit::Replace { old, new } => {
            let nchars = old.chars().count() as u32;
            if nchars > 0 {
                actions.push(IbusAction::DeleteSurrounding {
                    offset: -(nchars as i32),
                    nchars,
                });
            }
            new
        }
    };
    if !text.is_empty() {
        actions.push(IbusAction::CommitText(text));
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use vkey_config::{AppRule, CompositionStrategy, ConfigSnapshot, ToggleHotkey};
    use vkey_linux_common::{
        CONTROL_MASK as IBUS_CONTROL_MASK, MOD1_MASK as IBUS_MOD1_MASK,
        SHIFT_MASK as IBUS_SHIFT_MASK, XK_CONTROL_L, XK_RETURN, XK_SHIFT_L,
    };

    fn test_state(snap: ConfigSnapshot) -> Arc<GlobalState> {
        GlobalState::from_snapshot(PathBuf::from("/tmp/vkey-ibus-test"), snap)
    }

    #[test]
    fn hidden_preedit_telex_word_and_boundary_commit() {
        let mut core = IbusEngineCore::new(test_state(ConfigSnapshot::default()));
        for ch in "tieengs".chars() {
            let resp = core.process_key_event(ch as u32, 0, 0, || None);
            assert!(resp.handled);
        }
        let last = core.process_key_event(' ' as u32, 0, 0, || None);
        assert!(last.handled, "the commit includes the space");
        assert_eq!(
            last.actions,
            vec![
                IbusAction::HidePreedit,
                IbusAction::CommitText("tiếng ".into()),
            ]
        );
    }

    #[test]
    fn backspace_after_a_word_continues_it_in_place() {
        let mut snap = ConfigSnapshot::default();
        snap.apps.rules.insert(
            "gedit".into(),
            AppRule {
                strategy: CompositionStrategy::DirectReplace,
                ..AppRule::default()
            },
        );
        let mut core = IbusEngineCore::new(test_state(snap));
        core.set_capabilities(IBUS_CAP_SURROUNDING_TEXT);
        core.focus_in(Some("gtk3-im:gedit"));
        core.set_surrounding_text("", 0, 0);
        for ch in "viet ".chars() {
            core.process_key_event(ch as u32, 0, 0, || None);
        }
        core.set_surrounding_text("viet ", 5, 5);
        assert!(
            !core
                .process_key_event(linux::XK_BACKSPACE, 0, 0, || None)
                .handled
        );
        core.set_surrounding_text("viet", 4, 4);
        assert_eq!(
            core.process_key_event('j' as u32, 0, 0, || None).actions,
            vec![
                IbusAction::DeleteSurrounding {
                    offset: -2,
                    nchars: 2
                },
                IbusAction::CommitText("ẹt".into()),
            ]
        );
    }

    #[test]
    fn direct_replace_uses_delete_surrounding_and_commit() {
        let mut snap = ConfigSnapshot::default();
        snap.apps.rules.insert(
            "org.gnome.TextEditor".into(),
            AppRule {
                display_name: None,
                pinned_mode: None,
                strategy: CompositionStrategy::DirectReplace,
                excluded: false,
            },
        );
        let mut core = IbusEngineCore::new(test_state(snap));
        core.set_capabilities(IBUS_CAP_SURROUNDING_TEXT);
        core.focus_in(Some("gtk4-im:org.gnome.TextEditor"));
        core.set_surrounding_text("", 0, 0);

        let r1 = core.process_key_event('a' as u32, 0, 0, || None);
        assert_eq!(r1.actions, vec![IbusAction::CommitText("a".into())]);

        let r2 = core.process_key_event('a' as u32, 0, 0, || None);
        assert_eq!(
            r2.actions,
            vec![
                IbusAction::DeleteSurrounding {
                    offset: -1,
                    nchars: 1
                },
                IbusAction::CommitText("â".into()),
            ]
        );
    }

    #[test]
    fn ctrl_shift_tap_toggles_vi_en_and_chords_do_not() {
        let mut core = IbusEngineCore::new(test_state(ConfigSnapshot::default()));
        assert!(core.is_vi());

        // Press Ctrl, press Shift, release Shift, release Ctrl -> toggles to English
        assert!(
            core.process_key_event(XK_CONTROL_L, 0, 0, || None)
                .actions
                .is_empty()
        );
        assert!(
            core.process_key_event(XK_SHIFT_L, 0, IBUS_CONTROL_MASK, || None)
                .actions
                .is_empty()
        );
        assert!(
            core.process_key_event(
                XK_SHIFT_L,
                0,
                IBUS_CONTROL_MASK | IBUS_SHIFT_MASK | IBUS_RELEASE_MASK,
                || None,
            )
            .actions
            .is_empty()
        );
        let toggle = core.process_key_event(
            XK_CONTROL_L,
            0,
            IBUS_CONTROL_MASK | IBUS_RELEASE_MASK,
            || None,
        );
        assert_eq!(
            toggle.actions,
            vec![IbusAction::UpdateModeProperty { is_vi: false }]
        );
        assert!(!core.is_vi());

        // Ctrl+Shift+P chord must NOT toggle back
        core.process_key_event(XK_CONTROL_L, 0, 0, || None);
        core.process_key_event(XK_SHIFT_L, 0, IBUS_CONTROL_MASK, || None);
        core.process_key_event('P' as u32, 0, IBUS_CONTROL_MASK | IBUS_SHIFT_MASK, || None);
        core.process_key_event(
            XK_SHIFT_L,
            0,
            IBUS_CONTROL_MASK | IBUS_SHIFT_MASK | IBUS_RELEASE_MASK,
            || None,
        );
        let no_toggle = core.process_key_event(
            XK_CONTROL_L,
            0,
            IBUS_CONTROL_MASK | IBUS_RELEASE_MASK,
            || None,
        );
        assert!(no_toggle.actions.is_empty());
        assert!(!core.is_vi());
    }

    #[test]
    fn a_held_super_key_rules_out_the_tap() {
        let mut core = IbusEngineCore::new(test_state(ConfigSnapshot::default()));
        let held = linux::SUPER_MASK | IBUS_CONTROL_MASK | IBUS_SHIFT_MASK;
        core.process_key_event(linux::XK_SHIFT_L, 0, held & !IBUS_SHIFT_MASK, || None);
        core.process_key_event(XK_SHIFT_L, 0, held | IBUS_RELEASE_MASK, || None);
        let last = linux::SUPER_MASK | IBUS_CONTROL_MASK | IBUS_RELEASE_MASK;
        assert!(
            core.process_key_event(XK_CONTROL_L, 0, last, || None)
                .actions
                .is_empty()
        );
        assert!(core.is_vi());
    }

    #[test]
    fn alt_z_hotkey_and_property_activate_toggle() {
        let mut snap = ConfigSnapshot::default();
        snap.config.toggle_hotkey = ToggleHotkey::OptionZ;
        let mut core = IbusEngineCore::new(test_state(snap));

        let resp = core.process_key_event('z' as u32, 0, IBUS_MOD1_MASK, || None);
        assert!(resp.handled);
        assert!(!core.is_vi());

        let actions = core.property_activate(PROP_MODE_KEY);
        assert_eq!(
            actions,
            vec![IbusAction::UpdateModeProperty { is_vi: true }]
        );
        assert!(core.is_vi());
    }

    #[test]
    fn password_fields_finish_the_word_and_pass_everything_through() {
        let mut core = IbusEngineCore::new(test_state(ConfigSnapshot::default()));
        core.process_key_event('a' as u32, 0, 0, || None);
        assert_eq!(
            core.set_content_type(IBUS_INPUT_PURPOSE_PASSWORD),
            vec![IbusAction::HidePreedit, IbusAction::CommitText("a".into())]
        );
        for ch in "aas".chars() {
            assert_eq!(
                core.process_key_event(ch as u32, 0, 0, || None),
                IbusResponse::default()
            );
        }
        core.set_content_type(0);
        assert!(core.process_key_event('a' as u32, 0, 0, || None).handled);
    }

    #[test]
    fn client_names_resolve_to_app_ids() {
        for (client, app) in [
            ("gtk3-im:firefox", "firefox"),
            ("gtk4-im:org.gnome.TextEditor", "org.gnome.TextEditor"),
            ("gnome-shell", ""),
            ("QIBusInputContext", ""),
        ] {
            assert_eq!(app_id_from_client(client), app);
        }
    }

    #[test]
    fn incomplete_english_restores_on_shortcut_and_toggle() {
        // 1. HiddenPreedit
        let mut snap_hp = ConfigSnapshot::default();
        snap_hp.config.toggle_hotkey = ToggleHotkey::OptionZ;
        let mut core_hp = IbusEngineCore::new(test_state(snap_hp));

        for ch in "keep".chars() {
            core_hp.process_key_event(ch as u32, 0, 0, || None);
        }
        let sc_hp = core_hp.process_key_event(XK_RETURN, 0, IBUS_CONTROL_MASK, || None);
        assert!(!sc_hp.handled);
        assert_eq!(
            sc_hp.actions,
            vec![
                IbusAction::HidePreedit,
                IbusAction::CommitText("keep".into()),
            ]
        );

        for ch in "keep".chars() {
            core_hp.process_key_event(ch as u32, 0, 0, || None);
        }
        let tog_hp = core_hp.process_key_event('z' as u32, 0, IBUS_MOD1_MASK, || None);
        assert!(tog_hp.handled);
        assert_eq!(
            tog_hp.actions,
            vec![
                IbusAction::HidePreedit,
                IbusAction::CommitText("keep".into()),
                IbusAction::UpdateModeProperty { is_vi: false },
            ]
        );

        // 2. DirectReplace
        let mut snap_dr = ConfigSnapshot::default();
        snap_dr.config.toggle_hotkey = ToggleHotkey::OptionZ;
        snap_dr.apps.rules.insert(
            "org.gnome.TextEditor".into(),
            AppRule {
                display_name: None,
                pinned_mode: None,
                strategy: CompositionStrategy::DirectReplace,
                excluded: false,
            },
        );
        let mut core_dr = IbusEngineCore::new(test_state(snap_dr));
        core_dr.set_capabilities(IBUS_CAP_SURROUNDING_TEXT);
        core_dr.focus_in(Some("gtk4-im:org.gnome.TextEditor"));
        core_dr.set_surrounding_text("", 0, 0);

        let expected_dr = vec![
            IbusAction::DeleteSurrounding {
                offset: -3,
                nchars: 3,
            },
            IbusAction::CommitText("keep".into()),
        ];

        for ch in "keep".chars() {
            core_dr.process_key_event(ch as u32, 0, 0, || None);
        }
        let sc_dr = core_dr.process_key_event(XK_RETURN, 0, IBUS_CONTROL_MASK, || None);
        assert!(!sc_dr.handled);
        assert_eq!(sc_dr.actions, expected_dr);

        for ch in "keep".chars() {
            core_dr.process_key_event(ch as u32, 0, 0, || None);
        }
        let tog_dr = core_dr.process_key_event('z' as u32, 0, IBUS_MOD1_MASK, || None);
        assert!(tog_dr.handled);
        assert_eq!(
            tog_dr.actions,
            vec![
                IbusAction::DeleteSurrounding {
                    offset: -3,
                    nchars: 3,
                },
                IbusAction::CommitText("keep".into()),
                IbusAction::UpdateModeProperty { is_vi: false },
            ]
        );
    }
}
