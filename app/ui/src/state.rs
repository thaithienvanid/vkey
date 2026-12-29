//! Application state shared by every page, provided through Leptos context.

use crate::dom;
use crate::i18n::{self, Lang, fill, t};
use crate::tauri_bridge::{
    self as backend, ConfigIssue, ConfigSnapshot, ImeError, ImeErrorCode, ImeStatus, MdmPolicy,
    RunningApp,
};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::future::Future;
use std::time::Duration;
use vkey_config::ToggleHotkey;
use vkey_methods::MethodSpec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Typing,
    Smart,
    Apps,
    Macros,
    Tools,
    About,
}

impl Section {
    pub const ALL: [Section; 6] = [
        Section::Typing,
        Section::Smart,
        Section::Apps,
        Section::Macros,
        Section::Tools,
        Section::About,
    ];

    pub fn title_key(self) -> &'static str {
        match self {
            Section::Typing => "nav.typing",
            Section::Smart => "nav.smart",
            Section::Apps => "nav.apps",
            Section::Macros => "nav.macros",
            Section::Tools => "nav.tools",
            Section::About => "nav.about",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Load {
    Loading,
    Ready,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveState {
    Idle,
    Saving,
    Saved,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppError {
    pub title: &'static str,
    /// What to do about it, when the cause is known.
    pub hint: Option<&'static str>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    pub text: String,
    pub undo: Option<Box<ConfigSnapshot>>,
}

#[derive(Clone, Copy)]
pub struct Ctx {
    pub section: RwSignal<Section>,
    pub load: RwSignal<Load>,
    pub snapshot: RwSignal<ConfigSnapshot>,
    pub policy: RwSignal<MdmPolicy>,
    pub issues: RwSignal<Vec<ConfigIssue>>,
    /// `None` until the backend has answered for the first time.
    pub status: RwSignal<Option<ImeStatus>>,
    pub custom_methods: RwSignal<Vec<MethodSpec>>,
    pub running_apps: RwSignal<Vec<RunningApp>>,
    pub busy: RwSignal<bool>,
    pub error: RwSignal<Option<AppError>>,
    pub toast: RwSignal<Option<Toast>>,
    pub save_state: RwSignal<SaveState>,
    /// The pointer or keyboard focus is on the toast.
    pub toast_held: RwSignal<bool>,
    /// Setup was finished or put off, also in an earlier session. See [`SETUP_DONE`].
    pub setup_done: RwSignal<bool>,
    // Remembered, so that a changed setting does not draw every text and choice again.
    lang: Memo<Lang>,
    platform: Memo<&'static str>,
    toast_serial: StoredValue<u32>,
    /// Bumped by every local edit, so a slow reload never overwrites newer changes.
    revision: StoredValue<u32>,
    unsaved: StoredValue<Option<ConfigSnapshot>>,
    /// The settings that this window last read or wrote. A save only writes what differs from it.
    base: StoredValue<ConfigSnapshot>,
    writer_running: StoredValue<bool>,
}

pub fn use_ctx() -> Ctx {
    expect_context()
}

impl Ctx {
    pub fn new() -> Self {
        let snapshot = RwSignal::new(ConfigSnapshot::default());
        let status = RwSignal::new(None::<ImeStatus>);
        let lang = Memo::new(move |_| {
            let preferred = snapshot.with(|s| s.config.ui_language);
            let is_system_vi = status.with(|s| s.as_ref().is_some_and(|s| s.system_lang_vi));
            Lang::resolve(preferred, is_system_vi)
        });
        let platform = Memo::new(move |_| {
            status.with(|s| match s.as_ref().map(|s| s.platform.as_str()) {
                Some("macos") => "macos",
                Some("windows") => "windows",
                Some("linux") => "linux",
                _ => dom::guess_platform(),
            })
        });
        Self {
            section: RwSignal::new(Section::Typing),
            load: RwSignal::new(Load::Loading),
            snapshot,
            policy: RwSignal::new(MdmPolicy::default()),
            issues: RwSignal::new(Vec::new()),
            status,
            lang,
            platform,
            custom_methods: RwSignal::new(Vec::new()),
            running_apps: RwSignal::new(Vec::new()),
            busy: RwSignal::new(false),
            error: RwSignal::new(None),
            toast: RwSignal::new(None),
            save_state: RwSignal::new(SaveState::Idle),
            toast_held: RwSignal::new(false),
            setup_done: RwSignal::new(dom::flag(SETUP_DONE)),
            toast_serial: StoredValue::new(0),
            revision: StoredValue::new(0),
            unsaved: StoredValue::new(None),
            base: StoredValue::new(ConfigSnapshot::default()),
            writer_running: StoredValue::new(false),
        }
    }

    // --- Language -----------------------------------------------------------------------------

    pub fn lang(self) -> Lang {
        self.lang.get()
    }

    pub fn t(self, key: &'static str) -> &'static str {
        t(self.lang(), key)
    }

    pub fn tf(self, key: &'static str, args: &[(&str, &str)]) -> String {
        fill(self.t(key), args)
    }

    /// Reactive translated string for component props.
    pub fn s(self, key: &'static str) -> Signal<String> {
        Signal::derive(move || self.t(key).to_string())
    }

    // --- Platform -----------------------------------------------------------------------------

    pub fn platform(self) -> &'static str {
        self.platform.get()
    }

    pub fn hotkey_label(self, hotkey: ToggleHotkey) -> &'static str {
        let mac = self.platform() == "macos";
        match (hotkey, mac) {
            (ToggleHotkey::CtrlShiftTap, true) => "Control + Shift (⌃⇧)",
            (ToggleHotkey::CtrlShiftTap, false) => "Ctrl + Shift",
            (ToggleHotkey::OptionZ, true) => "Option + Z (⌥Z)",
            (ToggleHotkey::OptionZ, false) => "Alt + Z",
            (ToggleHotkey::CtrlOptionV, true) => "Control + Option + V (⌃⌥V)",
            (ToggleHotkey::CtrlOptionV, false) => "Ctrl + Alt + V",
            (ToggleHotkey::Disabled, _) => self.t("typing.hotkey_disabled"),
        }
    }

    // --- Loading ------------------------------------------------------------------------------

    pub fn load_all(self) {
        self.load.set(Load::Loading);
        spawn_local(async move {
            match backend::get_config().await {
                Ok(snapshot) => {
                    // First, or a locked setting could be changed for a moment.
                    self.refresh_policy().await;
                    self.base.set_value(snapshot.clone());
                    self.snapshot.set(snapshot);
                    self.load.set(Load::Ready);
                }
                // Editing stays blocked: saving now would replace the user's settings with
                // defaults they never chose.
                Err(detail) => self.load.set(Load::Failed(detail)),
            }
            self.issues.set(backend::config_issues().await);
        });
        self.refresh_environment();
    }

    async fn refresh_policy(self) {
        let policy = backend::managed_policy().await;
        if self.policy.with_untracked(|p| *p != policy) {
            self.policy.set(policy);
        }
    }

    /// Pick up changes made outside this window (System Settings, a text editor, the IME menu).
    pub fn refresh_after_focus(self) {
        self.refresh_environment();
        spawn_local(self.refresh_policy());
        // A change that could not be saved is still in the window, for *Retry*.
        if self.load.get_untracked() != Load::Ready
            || self.writer_running.get_value()
            || self.save_state.get_untracked() == SaveState::Failed
        {
            return;
        }
        let revision = self.revision.get_value();
        spawn_local(async move {
            if let Ok(fresh) = backend::get_config().await
                && self.revision.get_value() == revision
            {
                self.adopt(fresh);
            }
            let issues = backend::config_issues().await;
            if self.revision.get_value() == revision {
                self.issues.set(issues);
            }
        });
    }

    /// Show the settings as they are on disk now. Only while there is nothing left to save.
    fn adopt(self, fresh: ConfigSnapshot) {
        self.base.set_value(fresh.clone());
        if self.snapshot.with_untracked(|s| *s != fresh) {
            self.snapshot.set(fresh);
            // Undo would put back everything as it was, and so revert this change as well.
            if self
                .toast
                .with_untracked(|t| t.as_ref().is_some_and(|t| t.undo.is_some()))
            {
                self.toast.set(None);
            }
        }
    }

    fn refresh_environment(self) {
        self.refresh_status();
        spawn_local(async move {
            let methods = backend::list_custom_methods().await;
            if self.custom_methods.with_untracked(|m| *m != methods) {
                self.custom_methods.set(methods);
            }
        });
    }

    pub fn refresh_status(self) {
        if self.busy.get_untracked() {
            return;
        }
        spawn_local(async move {
            if let Ok(status) = backend::ime_status().await
                && !self.busy.get_untracked()
            {
                self.set_status(status);
            }
        });
    }

    pub fn refresh_apps(self) {
        spawn_local(async move {
            self.running_apps.set(backend::list_running_apps().await);
        });
    }

    fn set_status(self, status: ImeStatus) {
        let was_active = self
            .status
            .with_untracked(|s| s.as_ref().is_none_or(|s| s.selected));
        let is_installed = status.installed;
        let now_active = status.installed && status.enabled && status.selected;
        if self.status.with_untracked(|s| s.as_ref() != Some(&status)) {
            self.status.set(Some(status));
        }
        if now_active {
            if !was_active && !self.setup_done.get_untracked() {
                self.notify(t(self.lang_untracked(), "toast.ready"));
            }
            self.set_setup_done(true);
        } else if !is_installed {
            // Whoever installs VKey again goes through the setup again.
            self.set_setup_done(false);
        }
    }

    pub fn set_setup_done(self, done: bool) {
        if self.setup_done.get_untracked() != done {
            self.setup_done.set(done);
            dom::set_flag(SETUP_DONE, done);
        }
    }

    /// A text with a number in `{x}`, such as `1 macro` and `2 macros`.
    pub fn count(self, key: &'static str, n: usize) -> String {
        i18n::count(self.lang(), key, n)
    }

    fn lang_untracked(self) -> Lang {
        untrack(|| self.lang())
    }

    // --- Editing ------------------------------------------------------------------------------

    /// Apply an edit and save it. There is no Apply button.
    pub fn update(self, edit: impl FnOnce(&mut ConfigSnapshot)) {
        if self.replace(edit).is_some() {
            self.toast.set(None);
        }
    }

    /// Apply an edit that removes something, offering to put it back.
    pub fn update_undoable(self, message: String, edit: impl FnOnce(&mut ConfigSnapshot)) {
        if let Some(previous) = self.replace(edit) {
            self.show_toast(message, Some(previous));
        }
    }

    pub fn undo(self) {
        let previous = self.toast.with_untracked(|t| t.as_ref()?.undo.clone());
        if let Some(previous) = previous {
            self.replace(|s| *s = *previous);
            self.notify(t(self.lang_untracked(), "toast.undone"));
        }
    }

    fn replace(self, edit: impl FnOnce(&mut ConfigSnapshot)) -> Option<ConfigSnapshot> {
        if self.load.get_untracked() != Load::Ready {
            return None;
        }
        let previous = self.snapshot.get_untracked();
        let mut next = previous.clone();
        edit(&mut next);
        if next == previous {
            return None;
        }
        self.revision.update_value(|r| *r = r.wrapping_add(1));
        self.snapshot.set(next.clone());
        self.unsaved.set_value(Some(next));
        self.flush();
        Some(previous)
    }

    /// Write the newest snapshot. Saves run one at a time, so a slow write can never land after
    /// a newer one.
    fn flush(self) {
        if self.writer_running.get_value() {
            return;
        }
        self.writer_running.set_value(true);
        self.save_state.set(SaveState::Saving);
        spawn_local(async move {
            let mut result = Ok(());
            while let Some(next) = self.unsaved.try_update_value(Option::take).flatten() {
                let base = self.base.get_value();
                result = backend::set_config(&base, &next).await.map(|fresh| {
                    if self.unsaved.with_value(Option::is_none) {
                        self.adopt(fresh);
                    } else {
                        // The next edit was made to `next`, without what changed elsewhere.
                        self.base.set_value(next);
                    }
                });
            }
            self.writer_running.set_value(false);
            match result {
                Ok(()) => {
                    self.save_state.set(SaveState::Saved);
                    // The settings files were just rewritten; the others were not.
                    self.issues.update(|issues| {
                        issues.retain(|i| is_policy_issue(i) || is_method_issue(i))
                    });
                    if self
                        .error
                        .with_untracked(|e| e.as_ref().is_some_and(|e| e.title == "err.save"))
                    {
                        self.error.set(None);
                    }
                }
                Err(detail) => {
                    self.save_state.set(SaveState::Failed);
                    self.fail("err.save", detail);
                }
            }
        });
    }

    pub fn retry_save(self) {
        self.unsaved.set_value(Some(self.snapshot.get_untracked()));
        self.flush();
    }

    // --- Feedback -----------------------------------------------------------------------------

    pub fn fail(self, title: &'static str, detail: String) {
        self.error.set(Some(AppError {
            title,
            hint: None,
            detail,
        }));
    }

    pub fn notify(self, message: impl Into<String>) {
        self.show_toast(message.into(), None);
    }

    fn show_toast(self, text: String, undo: Option<ConfigSnapshot>) {
        let delay = Duration::from_secs(if undo.is_some() { 10 } else { 5 });
        self.toast_serial.update_value(|n| *n = n.wrapping_add(1));
        self.toast_held.set(false);
        self.toast.set(Some(Toast {
            text,
            undo: undo.map(Box::new),
        }));
        self.expire_toast(self.toast_serial.get_value(), delay);
    }

    fn expire_toast(self, serial: u32, delay: Duration) {
        set_timeout(
            move || {
                if self.toast_serial.get_value() != serial {
                    return;
                }
                // Never take the message away while someone is reading or reaching for it.
                if self.toast_held.get_untracked() {
                    self.expire_toast(serial, Duration::from_secs(2));
                } else {
                    self.toast.set(None);
                }
            },
            delay,
        );
    }

    // --- Input method actions -----------------------------------------------------------------

    pub fn install(self) {
        self.ime_action("err.install", backend::install_ime());
    }

    pub fn select(self) {
        self.ime_action("err.select", backend::select_ime());
    }

    pub fn uninstall(self) {
        self.ime_action("err.uninstall", backend::uninstall_ime());
    }

    pub fn quit_conflicts(self) {
        self.ime_action("err.install", backend::quit_conflicting_imes());
    }

    fn ime_action(
        self,
        title: &'static str,
        action: impl Future<Output = Result<ImeStatus, ImeError>> + 'static,
    ) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        self.error.set(None);
        spawn_local(async move {
            let result = action.await;
            self.busy.set(false);
            match result {
                Ok(status) => self.set_status(status),
                // Dismissing the administrator prompt is a choice, not a failure.
                Err(e) if e.code == ImeErrorCode::Cancelled => {
                    self.notify(t(self.lang_untracked(), "toast.canceled"));
                    self.refresh_status();
                }
                Err(e) => {
                    self.error.set(Some(AppError {
                        title: if e.code == ImeErrorCode::LogoutRequired {
                            "ime.logout_title"
                        } else {
                            title
                        },
                        hint: ime_error_hint(e.code),
                        detail: e.detail,
                    }));
                    // Part of the work may be done.
                    self.refresh_status();
                }
            }
        });
    }
}

/// The managed policy is reported by its full path, the user's own files by name.
pub fn is_policy_issue(issue: &ConfigIssue) -> bool {
    issue.file.contains(['/', '\\']) && !is_method_issue(issue)
}

pub fn is_method_issue(issue: &ConfigIssue) -> bool {
    issue.file.starts_with("methods/")
}

fn ime_error_hint(code: ImeErrorCode) -> Option<&'static str> {
    Some(match code {
        ImeErrorCode::LogoutRequired => "ime.logout",
        ImeErrorCode::EngineMissing => "ime.engine_missing",
        ImeErrorCode::NoAdminRights => "ime.no_admin",
        ImeErrorCode::IbusMissing => "ime.ibus_missing",
        ImeErrorCode::Fcitx5Running => "ime.fcitx5",
        ImeErrorCode::Packaged => "ime.packaged",
        ImeErrorCode::Cancelled | ImeErrorCode::Other => return None,
    })
}

/// Set once VKey has been the active input source, so the last setup step stops showing for
/// people who switch between several keyboards.
const SETUP_DONE: &str = "vkey.setup_done";
