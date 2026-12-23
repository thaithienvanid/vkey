use serde::{Deserialize, Serialize};
use smol_str::SmolStr;
use std::collections::BTreeMap;
use vkey_engine::{EngineConfig, MacroRule};
use vkey_methods::MethodSpec;

pub const CURRENT_SCHEMA_VERSION: u32 = 1;
pub const MAX_CONFIG_FILE_BYTES: u64 = 1_048_576; // 1 MiB safety cap
pub const BUNDLE_ID_APP: &str = "dev.vkey.app";
pub const BUNDLE_ID_IME: &str = "dev.vkey.inputmethod.vkey";
pub const INPUT_MODE_VI: &str = "dev.vkey.inputmethod.vkey.vi";
pub const INPUT_MODE_EN: &str = "dev.vkey.inputmethod.vkey.en";

pub const REPO_URL: &str = "https://github.com/thaithienvanid/vkey";
pub const RELEASES_LATEST_URL: &str = "https://github.com/thaithienvanid/vkey/releases/latest";
pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/thaithienvanid/vkey/releases/latest";
pub const ISSUES_NEW_URL: &str = "https://github.com/thaithienvanid/vkey/issues/new";
pub const DONATE_URL: &str = "https://ko-fi.com/thaithienvanid";

/// Validate that a method ID is a safe identifier (`1..=64` ASCII `[a-zA-Z0-9_-]`)
/// with zero path-separator or traversal characters.
pub fn is_valid_method_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn validate_schema_version(version: u32, kind: &str) -> Result<(), ConfigError> {
    if version == 0 || version > CURRENT_SCHEMA_VERSION {
        return Err(ConfigError::Validation(format!(
            "unsupported {kind} schema version {version} (supported: 1..={CURRENT_SCHEMA_VERSION})"
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ToneStyle {
    /// Classic / old orthography: hòa, thúy, khỏe (default)
    #[default]
    Old,
    /// Modern / new orthography: hoà, thuý, khoẻ
    Modern,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ToggleHotkey {
    /// Tap Control + Shift and release both quickly, with no other key in between
    #[default]
    CtrlShiftTap,
    /// Option + Z
    OptionZ,
    /// Control + Option + V
    CtrlOptionV,
    /// No shortcut: switch from the input menu
    Disabled,
}

impl ToggleHotkey {
    pub fn label(self) -> &'static str {
        match self {
            ToggleHotkey::CtrlShiftTap => "Control + Shift (⌃⇧)",
            ToggleHotkey::OptionZ => "Option + Z (⌥Z)",
            ToggleHotkey::CtrlOptionV => "Control + Option + V (⌃⌥V)",
            ToggleHotkey::Disabled => "Disabled",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum InputMode {
    #[default]
    Vietnamese,
    English,
}

impl InputMode {
    pub fn toggled(self) -> Self {
        match self {
            InputMode::Vietnamese => InputMode::English,
            InputMode::English => InputMode::Vietnamese,
        }
    }

    pub fn mode_id(self) -> &'static str {
        match self {
            InputMode::Vietnamese => INPUT_MODE_VI,
            InputMode::English => INPUT_MODE_EN,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CompositionStrategy {
    /// Let each platform choose the best supported way for the app
    #[default]
    Auto,
    /// Compose the word (marked text, preedit), without an underline where the app allows it
    HiddenPreedit,
    /// Insert text at once and replace it in place, so there is nothing to underline
    DirectReplace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UiLanguage {
    #[default]
    Vietnamese,
    English,
    System,
}

/// Primary user settings (`config.toml`), written by the Settings app and the input menu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub version: u32,
    /// Input method ID: "telex", "simple_telex", "vni", or custom method ID
    pub method: SmolStr,
    pub tone_style: ToneStyle,
    pub toggle_hotkey: ToggleHotkey,
    pub free_tone_placement: bool,
    pub bracket_shortcuts: bool,
    pub restore_non_vietnamese: bool,
    /// Words that are always left as typed, such as `test`, which is also Telex for `tét`
    pub keep_words: Vec<SmolStr>,
    pub auto_capitalise: bool,
    pub quick_telex: bool,
    pub per_app_memory: bool,
    pub context_hints: bool,
    pub show_caret_badge: bool,
    pub show_underline: bool,
    pub check_updates_opt_in: bool,
    pub ui_language: UiLanguage,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: CURRENT_SCHEMA_VERSION,
            method: SmolStr::new_static("telex"),
            tone_style: ToneStyle::Old,
            toggle_hotkey: ToggleHotkey::CtrlShiftTap,
            free_tone_placement: true,
            bracket_shortcuts: false,
            restore_non_vietnamese: true,
            keep_words: Vec::new(),
            auto_capitalise: false,
            quick_telex: false,
            per_app_memory: false,
            context_hints: false,
            show_caret_badge: true,
            show_underline: false,
            check_updates_opt_in: false,
            ui_language: UiLanguage::Vietnamese,
        }
    }
}

const MAX_KEEP_WORD_LEN: usize = 64;

/// Whether `word` can be typed as one word, so that it can be kept as typed.
pub fn is_valid_keep_word(word: &str) -> bool {
    (1..=MAX_KEEP_WORD_LEN).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl AppConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        validate_schema_version(self.version, "config")?;
        if !is_valid_method_id(&self.method) {
            return Err(ConfigError::Validation(format!(
                "invalid method id {:?} (must be 1..=64 ASCII [a-zA-Z0-9_-])",
                self.method
            )));
        }
        if let Some(word) = self.keep_words.iter().find(|w| !is_valid_keep_word(w)) {
            return Err(ConfigError::Validation(format!(
                "invalid word to keep {word:?} (must be 1..={MAX_KEEP_WORD_LEN} ASCII letters or digits)"
            )));
        }
        Ok(())
    }
}

/// A new typing problem report (`.github/ISSUE_TEMPLATE/typing-bug.yml`) with what VKey knows about
/// itself already filled in. It never contains anything the user typed.
pub fn typing_issue_url(snapshot: &ConfigSnapshot, system: &str, app_id: Option<&str>) -> String {
    let config = &snapshot.config;
    let mut settings = format!(
        "VKey {}, method {}, tone style {:?}",
        env!("CARGO_PKG_VERSION"),
        config.method,
        config.tone_style,
    );
    let mut url = format!("{ISSUES_NEW_URL}?template=typing-bug.yml");
    if let Some(app_id) = app_id {
        let strategy = snapshot.apps.effective_strategy(app_id);
        settings.push_str(&format!(", strategy {strategy:?}"));
        url.push_str(&format!("&app={}", percent_encode(app_id)));
    }
    url.push_str(&format!(
        "&system={}&settings={}",
        percent_encode(system),
        percent_encode(&settings)
    ));
    url
}

fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Per-application rule (`apps.toml`), written by the Settings app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AppRule {
    pub display_name: Option<SmolStr>,
    pub pinned_mode: Option<InputMode>,
    pub strategy: CompositionStrategy,
    pub excluded: bool,
}

/// Compare an application name with the pattern of a rule, ignoring ASCII case.
fn pattern_matches(pattern: &str, app_id: &str) -> bool {
    let (pattern, app_id) = (pattern.as_bytes(), app_id.as_bytes());
    if app_id.is_empty() {
        return false;
    }
    match pattern {
        [prefix @ .., b'*'] if !prefix.is_empty() => app_id
            .get(..prefix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix)),
        [b'*', suffix @ ..] if !suffix.is_empty() => app_id
            .len()
            .checked_sub(suffix.len())
            .is_some_and(|at| app_id[at..].eq_ignore_ascii_case(suffix)),
        _ => pattern.eq_ignore_ascii_case(app_id),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppsConfig {
    pub version: u32,
    pub rules: BTreeMap<SmolStr, AppRule>,
}

impl Default for AppsConfig {
    fn default() -> Self {
        Self {
            version: CURRENT_SCHEMA_VERSION,
            rules: BTreeMap::new(),
        }
    }
}

impl AppsConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        validate_schema_version(self.version, "apps")
    }

    /// The rules that name `app_id`, the most specific one first: its exact name, then names that
    /// differ in case (Windows file names) and patterns with a `*` at the start or end
    /// (`com.jetbrains.*`, `steam_app_*`).
    fn matching_rules<'s>(&'s self, app_id: &str) -> impl Iterator<Item = &'s AppRule> {
        let others = self
            .rules
            .iter()
            .filter(move |(pattern, _)| *pattern != app_id && pattern_matches(pattern, app_id))
            .map(|(_, rule)| rule);
        self.rules.get(app_id).into_iter().chain(others)
    }

    /// The most specific rule for `app_id`.
    pub fn rule_for(&self, app_id: &str) -> Option<&AppRule> {
        self.matching_rules(app_id).next()
    }

    /// Resolve effective composition strategy for an app / bundle ID.
    pub fn effective_strategy(&self, bundle_id: &str) -> CompositionStrategy {
        if let Some(rule) = self.rule_for(bundle_id)
            && rule.strategy != CompositionStrategy::Auto
        {
            return rule.strategy;
        }
        builtin_app_strategy(bundle_id)
    }

    /// Any matching rule can exclude an application, so that a more specific rule of the user
    /// never lifts an exclusion that the administrator set with a pattern.
    pub fn is_excluded(&self, bundle_id: &str) -> bool {
        self.matching_rules(bundle_id).any(|rule| rule.excluded)
    }

    pub fn pinned_mode(&self, bundle_id: &str) -> Option<InputMode> {
        self.rule_for(bundle_id).and_then(|r| r.pinned_mode)
    }
}

/// Built-in cross-platform check for terminals, code editors, IDEs, and games (`WASD` protection)
/// that should start in English passthrough when `context_hints` is enabled.
/// Users can override any app in `apps.toml` (`Apps` tab).
pub fn builtin_prefers_english(app_id_or_path: &str) -> bool {
    if is_terminal_bundle(app_id_or_path) {
        return true;
    }

    // macOS bundle IDs that lack `public.app-category.developer-tools` / `*games*`
    for prefix in [
        "com.jetbrains.",
        "com.valvesoftware.",
        "com.epicgames.",
        "com.blizzard.",
        "com.riotgames.",
        "com.mojang.",
        "com.roblox.",
        "com.codeweavers.",
        "org.winehq.",
    ] {
        if app_id_or_path.starts_with(prefix) {
            return true;
        }
    }

    let lower = app_id_or_path.to_ascii_lowercase();
    if lower.contains("\\steamapps\\common\\")
        || lower.contains("/steamapps/common/")
        || lower.contains("\\epic games\\")
        || lower.contains("\\riot games\\")
    {
        return true;
    }

    let base = lower.rsplit(['\\', '/']).next().unwrap_or(&lower);
    let stem = base.strip_suffix(".exe").unwrap_or(base);

    stem.starts_with("steam_app_")
        || matches!(
            stem,
            "code"
                | "cursor"
                | "windsurf"
                | "zed"
                | "devenv"
                | "idea"
                | "idea64"
                | "clion"
                | "clion64"
                | "pycharm"
                | "pycharm64"
                | "rider"
                | "rider64"
                | "goland"
                | "goland64"
                | "rustrover"
                | "rustrover64"
                | "nvim"
                | "nvim-qt"
                | "neovide"
                | "gamescope"
                | "wine"
                | "wine64"
                | "wine-preloader"
                | "wine64-preloader"
                | "proton"
                | "retroarch"
                | "lutris"
                | "prismlauncher"
                | "minecraft"
                | "javaw"
                | "robloxplayerbeta"
                | "unity"
                | "unrealeditor"
        )
}

/// Return true for terminal emulators whose shell/readline buffers do not expose
/// a reliable `selectedRange` for in-place `DirectReplace` edits.
pub fn is_terminal_bundle(app_id: &str) -> bool {
    if app_id.is_empty() {
        return false;
    }
    for prefix in [
        "com.apple.Terminal",
        "com.googlecode.iterm2",
        "com.mitchellh.ghostty",
        "dev.warp.Warp",
        "net.kovidgoyal.kitty",
        "org.alacritty",
        "com.github.wez.wezterm",
        "co.zeit.hyper",
        "org.tabby",
        "com.stablyai.orca",
        "com.raphaelamorim.rio",
    ] {
        if app_id.starts_with(prefix) {
            return true;
        }
    }
    let lower = app_id.to_ascii_lowercase();
    let base = lower.rsplit(['\\', '/']).next().unwrap_or(&lower);
    let stem = base.strip_suffix(".exe").unwrap_or(base);
    matches!(
        stem,
        "cmd"
            | "powershell"
            | "pwsh"
            | "windowsterminal"
            | "conhost"
            | "terminal"
            | "gnome-terminal"
            | "gnome-terminal-server"
            | "konsole"
            | "xfce4-terminal"
            | "tilix"
            | "foot"
            | "alacritty"
            | "kitty"
            | "wezterm"
            | "wezterm-gui"
            | "ghostty"
            | "mintty"
            | "warp"
            | "hyper"
            | "tabby"
            | "rio"
    )
}

/// What `CompositionStrategy::Auto` means on macOS and Windows. Terminals do not expose the text
/// before the caret, so the word is composed there; everything else is edited in place. The Linux
/// front ends always compose unless a rule says otherwise.
pub fn builtin_app_strategy(bundle_id: &str) -> CompositionStrategy {
    if is_terminal_bundle(bundle_id) {
        CompositionStrategy::HiddenPreedit
    } else {
        CompositionStrategy::DirectReplace
    }
}

fn default_platform() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        "macos".to_string()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::consts::OS.to_string()
    }
}

/// Shared IPC types exchanged between the Settings Tauri backend and the WASM UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImeStatus {
    pub installed: bool,
    pub registered: bool,
    pub enabled: bool,
    pub selected: bool,
    #[serde(default)]
    pub outdated: bool,
    pub conflicting_apps: Vec<String>,
    pub install_path: String,
    pub version: String,
    pub system_lang_vi: bool,
    /// KDE Plasma on Wayland starts only the input method chosen under System Settings →
    /// Virtual Keyboard, and the user's framework is not chosen there.
    #[serde(default)]
    pub needs_kwin_setup: bool,
    #[serde(default = "default_platform")]
    pub platform: String,
}

impl Default for ImeStatus {
    fn default() -> Self {
        Self {
            installed: false,
            registered: false,
            enabled: false,
            selected: false,
            outdated: false,
            conflicting_apps: Vec::new(),
            install_path: String::new(),
            version: String::new(),
            system_lang_vi: false,
            needs_kwin_setup: false,
            platform: default_platform(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningApp {
    pub bundle_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateStatus {
    pub current_version: String,
    pub latest_version: String,
    pub up_to_date: bool,
    pub message: String,
}

/// Macro definition (`macros.toml`), written by the Settings app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroEntry {
    pub trigger: SmolStr,
    pub expansion: SmolStr,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MacrosConfig {
    pub version: u32,
    pub enabled: bool,
    pub entries: Vec<MacroEntry>,
}

impl Default for MacrosConfig {
    fn default() -> Self {
        Self {
            version: CURRENT_SCHEMA_VERSION,
            enabled: true,
            entries: vec![
                MacroEntry {
                    trigger: SmolStr::new_static("vn"),
                    expansion: SmolStr::new_static("Việt Nam"),
                    enabled: false,
                },
                MacroEntry {
                    trigger: SmolStr::new_static("today"),
                    expansion: SmolStr::new_static("{date:%Y-%m-%d}"),
                    enabled: false,
                },
            ],
        }
    }
}

impl MacrosConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        validate_schema_version(self.version, "macros")?;
        for entry in &self.entries {
            if entry.trigger.trim().is_empty() {
                return Err(ConfigError::Validation(
                    "macro trigger cannot be empty".into(),
                ));
            }
            if entry.trigger.chars().any(char::is_whitespace) {
                return Err(ConfigError::Validation(format!(
                    "macro trigger {:?} cannot contain whitespace",
                    entry.trigger
                )));
            }
        }
        Ok(())
    }
}

/// Runtime state (`state.toml`), written ONLY by the IME process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RuntimeState {
    pub version: u32,
    /// Oldest choice first, so that the least recently used app is forgotten first.
    app_modes: Vec<AppMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct AppMode {
    app: SmolStr,
    mode: InputMode,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            version: CURRENT_SCHEMA_VERSION,
            app_modes: Vec::new(),
        }
    }
}

impl RuntimeState {
    pub const MAX_REMEMBERED_APPS: usize = 512;

    pub fn mode_of(&self, app: &str) -> Option<InputMode> {
        self.app_modes
            .iter()
            .find(|entry| entry.app == app)
            .map(|entry| entry.mode)
    }

    /// Remember the mode chosen in `app`. Returns whether anything changed.
    pub fn remember(&mut self, app: &str, mode: InputMode) -> bool {
        if self.mode_of(app) == Some(mode) {
            return false;
        }
        self.app_modes.retain(|entry| entry.app != app);
        if self.app_modes.len() >= Self::MAX_REMEMBERED_APPS {
            self.app_modes.remove(0);
        }
        self.app_modes.push(AppMode {
            app: app.into(),
            mode,
        });
        true
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        validate_schema_version(self.version, "state")
    }
}

/// Complete snapshot sent between Settings UI and backend / IME.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ConfigSnapshot {
    pub config: AppConfig,
    pub apps: AppsConfig,
    pub macros: MacrosConfig,
}

impl ConfigSnapshot {
    /// What the typing engine needs to know. `method` is the method these settings name, which
    /// the caller loads because it may be the user's own file.
    pub fn engine_config(&self, method: MethodSpec) -> EngineConfig {
        let config = &self.config;
        EngineConfig {
            method,
            tone_style: match config.tone_style {
                ToneStyle::Modern => vkey_engine::ToneStyle::Modern,
                ToneStyle::Old => vkey_engine::ToneStyle::Old,
            },
            free_tone_placement: config.free_tone_placement,
            bracket_shortcuts: config.bracket_shortcuts,
            restore_non_vietnamese: config.restore_non_vietnamese,
            auto_capitalise: config.auto_capitalise,
            quick_telex: config.quick_telex,
            keep_words: config.keep_words.clone(),
            macros_enabled: self.macros.enabled,
            macros: self
                .macros
                .entries
                .iter()
                .filter(|m| m.enabled)
                .map(|m| MacroRule {
                    trigger: m.trigger.clone(),
                    expansion: m.expansion.clone(),
                })
                .collect(),
        }
    }
}

/// Settings that an administrator forces on every user of a computer.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MdmPolicy {
    pub locked_method: Option<SmolStr>,
    pub disable_update_check: bool,
    pub excluded_apps: Vec<SmolStr>,
}

impl MdmPolicy {
    pub fn apply(&self, snap: &mut ConfigSnapshot) {
        if let Some(method) = &self.locked_method {
            let trimmed = method.trim();
            if is_valid_method_id(trimmed) {
                snap.config.method = SmolStr::new(trimmed);
            }
        }
        if self.disable_update_check {
            snap.config.check_updates_opt_in = false;
        }
        for bid in &self.excluded_apps {
            let trimmed = bid.trim();
            if !trimmed.is_empty() {
                let rule = snap.apps.rules.entry(SmolStr::new(trimmed)).or_default();
                rule.excluded = true;
                rule.pinned_mode = None;
            }
        }
    }
}

/// A settings file that could not be used. The other files still load normally.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigIssue {
    /// File name relative to the config directory (`macros.toml`), or the policy location.
    pub file: String,
    pub message: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("validation error: {0}")]
    Validation(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[cfg(feature = "fs")]
    #[error("toml parse error: {0}")]
    TomlDe(#[from] toml::de::Error),
    #[cfg(feature = "fs")]
    #[error("toml serialize error: {0}")]
    TomlSer(#[from] toml::ser::Error),
}

#[cfg(feature = "fs")]
pub mod store {
    use super::*;
    use std::fs;
    use std::io::{self, Write};
    use std::path::{Path, PathBuf};

    pub const DEFAULT_MDM_PLIST_PATH: &str = "/Library/Managed Preferences/dev.vkey.app.plist";
    pub const DEFAULT_LINUX_POLICY_PATH: &str = "/etc/vkey/policy.toml";
    /// 32-bit and 64-bit applications share `Software\Policies`.
    #[cfg(windows)]
    const REGISTRY_POLICY_KEY: &str = r"Software\Policies\VKey";

    /// Return the platform config directory (`~/Library/Application Support/vkey` on macOS,
    /// `$XDG_CONFIG_HOME/vkey` on Linux, `%APPDATA%\vkey` on Windows).
    pub fn config_dir() -> PathBuf {
        if let Ok(override_dir) = std::env::var("VKEY_CONFIG_DIR") {
            return PathBuf::from(override_dir);
        }
        if let Some(base) = dirs::config_dir() {
            return base.join("vkey");
        }
        PathBuf::from(".vkey")
    }

    pub fn config_path(dir: &Path) -> PathBuf {
        dir.join("config.toml")
    }

    pub fn apps_path(dir: &Path) -> PathBuf {
        dir.join("apps.toml")
    }

    pub fn macros_path(dir: &Path) -> PathBuf {
        dir.join("macros.toml")
    }

    pub fn state_path(dir: &Path) -> PathBuf {
        dir.join("state.toml")
    }

    pub fn methods_dir(dir: &Path) -> PathBuf {
        dir.join("methods")
    }

    /// Where administrators put the managed policy.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum PolicySource {
        /// TOML, or a property list if the name ends in `.plist`.
        File(PathBuf),
        /// `HKEY_LOCAL_MACHINE\Software\Policies\VKey`, which Group Policy and MDM write.
        #[cfg(windows)]
        Registry,
    }

    impl PolicySource {
        /// The policy of this computer. Users cannot redirect it, or it would not be a policy.
        pub fn system() -> Self {
            #[cfg(windows)]
            {
                Self::Registry
            }
            #[cfg(not(windows))]
            {
                Self::File(PathBuf::from(if cfg!(target_os = "macos") {
                    DEFAULT_MDM_PLIST_PATH
                } else {
                    DEFAULT_LINUX_POLICY_PATH
                }))
            }
        }

        /// The file to watch for changes, if the policy is one.
        pub fn file(&self) -> Option<&Path> {
            match self {
                Self::File(path) => Some(path),
                #[cfg(windows)]
                Self::Registry => None,
            }
        }

        /// Read the policy. A missing one is empty; an unreadable one is an error, because an
        /// administrator needs to know that it is not in force.
        pub fn read(&self) -> Result<MdmPolicy, ConfigError> {
            match self {
                Self::File(path) => read_policy_file(path),
                #[cfg(windows)]
                Self::Registry => {
                    read_policy_key(windows_registry::LOCAL_MACHINE, REGISTRY_POLICY_KEY)
                }
            }
        }
    }

    impl From<PathBuf> for PolicySource {
        fn from(path: PathBuf) -> Self {
            Self::File(path)
        }
    }

    impl std::fmt::Display for PolicySource {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Self::File(path) => write!(f, "{}", path.display()),
                #[cfg(windows)]
                Self::Registry => write!(f, r"HKEY_LOCAL_MACHINE\{REGISTRY_POLICY_KEY}"),
            }
        }
    }

    /// Create a directory and restrict it to owner-only (`0700`) on Unix.
    pub fn ensure_private_dir(dir: &Path) -> Result<(), ConfigError> {
        fs::create_dir_all(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    /// The user's own input methods, by ID, and what is wrong with the files left out. The names of
    /// the files do not matter; if two have the same ID, the first name counts.
    pub fn read_custom_methods(dir: &Path) -> (Vec<MethodSpec>, Vec<ConfigIssue>) {
        let mut files: Vec<PathBuf> = fs::read_dir(methods_dir(dir))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
            .collect();
        files.sort();
        let mut methods: Vec<MethodSpec> = Vec::new();
        let mut issues = Vec::new();
        for path in files {
            let method = read_method(&path).and_then(|method| {
                if methods.iter().any(|known| known.id == method.id) {
                    return Err(format!("another file already has the id {:?}", method.id));
                }
                Ok(method)
            });
            match method {
                Ok(method) => methods.push(method),
                Err(message) => issues.push(ConfigIssue {
                    file: format!(
                        "methods/{}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ),
                    message,
                }),
            }
        }
        methods.sort_by(|a, b| a.id.cmp(&b.id));
        (methods, issues)
    }

    fn read_method(path: &Path) -> Result<MethodSpec, String> {
        let meta = fs::metadata(path).map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.len() > MAX_CONFIG_FILE_BYTES {
            return Err("not a file, or too large".into());
        }
        let src = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let method = MethodSpec::from_toml(&src)?;
        if !is_valid_method_id(&method.id) || MethodSpec::builtin(&method.id).is_some() {
            return Err(format!("the id {:?} is not allowed", method.id));
        }
        Ok(method)
    }

    /// Atomically write a TOML file with `0600` permissions and `fsync` before rename. If `path` is
    /// a link, for example into a folder of dotfiles, the file behind it is written.
    pub fn write_toml_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), ConfigError> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

        if let Some(parent) = path.parent() {
            ensure_private_dir(parent)?;
        }
        let content = toml::to_string_pretty(value)?;
        // The next start would refuse to read it.
        if content.len() as u64 > MAX_CONFIG_FILE_BYTES {
            return Err(ConfigError::Validation(format!(
                "{} would be larger than {} MiB",
                path.display(),
                MAX_CONFIG_FILE_BYTES >> 20
            )));
        }
        let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let path = target.as_path();
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("file.toml");
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path =
            path.with_file_name(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));

        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }

        let write_result = (|| -> Result<(), ConfigError> {
            let mut file = opts.open(&tmp_path)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o600))?;
            }
            file.write_all(content.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }

        if let Err(err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(ConfigError::Io(err));
        }
        Ok(())
    }

    pub fn read_toml_or_default<T>(path: &Path) -> Result<T, ConfigError>
    where
        T: for<'de> Deserialize<'de> + Default,
    {
        match fs::metadata(path) {
            Ok(meta) if meta.len() > MAX_CONFIG_FILE_BYTES => {
                return Err(ConfigError::Validation(format!(
                    "{} exceeds 1 MiB safety limit",
                    path.display()
                )));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
            Err(e) => return Err(ConfigError::Io(e)),
        }
        match fs::read_to_string(path) {
            Ok(text) => Ok(toml::from_str(&text)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
            Err(e) => Err(ConfigError::Io(e)),
        }
    }

    /// Read a managed policy: TOML (Linux) or an XML or binary plist (macOS).
    fn read_policy_file(path: &Path) -> Result<MdmPolicy, ConfigError> {
        let meta = match fs::metadata(path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(MdmPolicy::default()),
            Err(e) => return Err(e.into()),
        };
        if !meta.is_file() || meta.len() > MAX_CONFIG_FILE_BYTES {
            return Err(ConfigError::Validation(format!(
                "managed policy must be a regular file of at most {MAX_CONFIG_FILE_BYTES} bytes"
            )));
        }
        let mut bytes = fs::read(path)?;
        if bytes.starts_with(b"bplist") {
            let output = std::process::Command::new("/usr/bin/plutil")
                .args(["-convert", "xml1", "-o", "-"])
                .arg(path)
                .output()?;
            if !output.status.success() {
                return Err(ConfigError::Validation(
                    "managed policy is not a valid property list".into(),
                ));
            }
            bytes = output.stdout;
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| ConfigError::Validation("managed policy is not UTF-8".into()))?;
        let is_plist = path.extension().is_some_and(|ext| ext == "plist");
        if !is_plist {
            return Ok(toml::from_str(&text)?);
        }
        if !text.contains("<plist") || !text.contains("</plist>") {
            return Err(ConfigError::Validation(
                "managed policy is not a valid property list".into(),
            ));
        }
        Ok(parse_mdm_plist_xml(&text))
    }

    /// The managed policy of this computer; empty if there is none or it cannot be read.
    pub fn load_mdm_policy() -> MdmPolicy {
        PolicySource::system().read().unwrap_or_default()
    }

    /// Read `LockedMethod` (REG_SZ), `DisableUpdateCheck` (REG_DWORD) and `ExcludedApps`
    /// (REG_MULTI_SZ), the names that the macOS property list uses.
    #[cfg(windows)]
    pub(crate) fn read_policy_key(
        root: &windows_registry::Key,
        path: &str,
    ) -> Result<MdmPolicy, ConfigError> {
        use windows_registry::Type;

        /// `None` if the key or value does not exist.
        fn existing<T>(result: windows_registry::Result<T>) -> Result<Option<T>, ConfigError> {
            /// `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)`
            const NOT_FOUND: i32 = 0x8007_0002_u32 as i32;
            match result {
                Ok(value) => Ok(Some(value)),
                Err(e) if e.code().0 == NOT_FOUND => Ok(None),
                Err(e) => Err(io::Error::from(e).into()),
            }
        }

        fn read_value<T>(
            key: &windows_registry::Key,
            name: &str,
            (expected, type_name): (Type, &str),
            get: impl FnOnce() -> windows_registry::Result<T>,
        ) -> Result<Option<T>, ConfigError> {
            match existing(key.get_type(name))? {
                None => Ok(None),
                Some(ty) if ty == expected => existing(get()),
                Some(_) => Err(ConfigError::Validation(format!(
                    "{name} must be a {type_name} value"
                ))),
            }
        }

        let Some(key) = existing(root.open(path))? else {
            return Ok(MdmPolicy::default());
        };
        let (string, dword, multi_string) = (
            (Type::String, "REG_SZ"),
            (Type::U32, "REG_DWORD"),
            (Type::MultiString, "REG_MULTI_SZ"),
        );
        let locked_method = read_value(&key, "LockedMethod", string, || {
            key.get_string("LockedMethod")
        })?;
        let disable_update_check = read_value(&key, "DisableUpdateCheck", dword, || {
            key.get_u32("DisableUpdateCheck")
        })?;
        let excluded_apps = read_value(&key, "ExcludedApps", multi_string, || {
            key.get_multi_string("ExcludedApps")
        })?;
        Ok(MdmPolicy {
            locked_method: locked_method.map(SmolStr::from),
            disable_update_check: disable_update_check.is_some_and(|v| v != 0),
            excluded_apps: excluded_apps
                .unwrap_or_default()
                .into_iter()
                .filter(|app| !app.is_empty())
                .map(SmolStr::from)
                .collect(),
        })
    }

    /// The policy last read from `source`. It stays in force while the source is unreadable: a typo
    /// by the administrator must not lift it.
    pub struct ManagedPolicy {
        source: PolicySource,
        current: MdmPolicy,
    }

    impl From<PolicySource> for ManagedPolicy {
        fn from(source: PolicySource) -> Self {
            Self {
                source,
                current: MdmPolicy::default(),
            }
        }
    }

    impl ManagedPolicy {
        pub fn source(&self) -> &PolicySource {
            &self.source
        }

        /// Whether the policy in force fixes the typing method. An invalid ID has no effect.
        pub fn locks_method(&self) -> bool {
            let method = self.current.locked_method.as_deref();
            method.map(str::trim).is_some_and(is_valid_method_id)
        }

        fn refresh(&mut self) -> Option<ConfigIssue> {
            match self.source.read() {
                Ok(policy) => {
                    self.current = policy;
                    None
                }
                Err(err) => Some(ConfigIssue {
                    file: self.source.to_string(),
                    message: err.to_string(),
                }),
            }
        }
    }

    fn read_part<T>(
        path: &Path,
        fallback: &T,
        validate: impl Fn(&T) -> Result<(), ConfigError>,
        issues: &mut Vec<ConfigIssue>,
    ) -> T
    where
        T: for<'de> Deserialize<'de> + Default + Clone,
    {
        match read_toml_or_default::<T>(path).and_then(|v| validate(&v).map(|()| v)) {
            Ok(value) => value,
            Err(err) => {
                issues.push(ConfigIssue {
                    file: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    message: err.to_string(),
                });
                fallback.clone()
            }
        }
    }

    /// Load every settings file independently. A file that cannot be read or parsed keeps the
    /// value from `last_good` and is reported, so a typo in `macros.toml` never resets the
    /// typing method or the per-app rules. The same goes for the managed policy.
    pub fn load_snapshot_keeping(
        dir: &Path,
        policy: Option<&mut ManagedPolicy>,
        last_good: &ConfigSnapshot,
    ) -> (ConfigSnapshot, Vec<ConfigIssue>) {
        let mut issues = Vec::new();
        let mut snap = ConfigSnapshot {
            config: read_part(
                &config_path(dir),
                &last_good.config,
                AppConfig::validate,
                &mut issues,
            ),
            apps: read_part(
                &apps_path(dir),
                &last_good.apps,
                AppsConfig::validate,
                &mut issues,
            ),
            macros: read_part(
                &macros_path(dir),
                &last_good.macros,
                MacrosConfig::validate,
                &mut issues,
            ),
        };
        if let Some(policy) = policy {
            issues.extend(policy.refresh());
            policy.current.apply(&mut snap);
        }
        (snap, issues)
    }

    /// `load_snapshot_keeping` with defaults for unreadable files and the system policy applied.
    pub fn load_snapshot_lenient(dir: &Path) -> (ConfigSnapshot, Vec<ConfigIssue>) {
        load_snapshot_keeping(
            dir,
            Some(&mut PolicySource::system().into()),
            &ConfigSnapshot::default(),
        )
    }

    /// Move a file that was not used, because it does not parse or is not valid, to `<name>.bak`,
    /// so that saving never destroys the user's hand-written content.
    fn back_up_if_unusable<T>(
        path: &Path,
        validate: impl Fn(&T) -> Result<(), ConfigError>,
    ) -> Result<(), ConfigError>
    where
        T: for<'de> Deserialize<'de> + Default,
    {
        let usable = read_toml_or_default::<T>(path).and_then(|value| validate(&value));
        if path.exists() && usable.is_err() {
            let mut bak = path.as_os_str().to_owned();
            bak.push(".bak");
            fs::rename(path, bak)?;
        }
        Ok(())
    }

    /// `disk` with everything that was changed from `base` to `edited`.
    fn merge_table(disk: &mut toml::Table, base: &toml::Table, edited: &toml::Table) {
        for key in base.keys().filter(|key| !edited.contains_key(*key)) {
            disk.remove(key);
        }
        for (key, value) in edited {
            let before = base.get(key);
            if before == Some(value) {
                continue;
            }
            if let (Some(toml::Value::Table(before)), toml::Value::Table(value)) = (before, value) {
                let own = disk
                    .entry(key.clone())
                    .or_insert_with(|| toml::Table::new().into());
                if let toml::Value::Table(own) = own {
                    merge_table(own, before, value);
                    continue;
                }
            }
            if let (Some(toml::Value::Array(before)), toml::Value::Array(value)) = (before, value)
                && let Some(toml::Value::Array(own)) = disk.get_mut(key)
            {
                *own = merge_list(own, before, value);
                continue;
            }
            disk.insert(key.clone(), value.clone());
        }
    }

    /// The same for a list, whose entries are recognised by their trigger if they have one.
    fn merge_list(
        disk: &[toml::Value],
        base: &[toml::Value],
        edited: &[toml::Value],
    ) -> Vec<toml::Value> {
        fn id(value: &toml::Value) -> &toml::Value {
            value.get("trigger").unwrap_or(value)
        }
        let find = |list: &[toml::Value], value: &toml::Value| {
            list.iter().find(|other| id(other) == id(value)).cloned()
        };
        let kept = edited.iter().filter_map(|value| {
            if base.contains(value) {
                find(disk, value) // Changed or removed elsewhere, or still the same.
            } else {
                Some(value.clone())
            }
        });
        let added_elsewhere = disk
            .iter()
            .filter(|value| find(base, value).is_none() && find(edited, value).is_none())
            .cloned();
        kept.chain(added_elsewhere).collect()
    }

    /// Save the changes that the Settings app made to `base`, the effective settings as it last
    /// knew them. Everything else stays as it is on disk now, where the input menu or a text editor
    /// may have changed it. Values forced by the managed policy are no changes, so they are never
    /// written into the user's own files.
    pub fn save_user_changes(
        dir: &Path,
        base: &ConfigSnapshot,
        edited: &ConfigSnapshot,
    ) -> Result<(), ConfigError> {
        let merge = |disk: &ConfigSnapshot| -> Result<ConfigSnapshot, ConfigError> {
            let mut merged = toml::Table::try_from(disk)?;
            merge_table(
                &mut merged,
                &toml::Table::try_from(base)?,
                &toml::Table::try_from(edited)?,
            );
            Ok(merged.try_into()?)
        };
        // A file that cannot be used counts as the defaults, which the Settings app showed.
        let (own, _) = load_snapshot_keeping(dir, None, &ConfigSnapshot::default());
        let snap = merge(&own)?;
        validate_snapshot(&snap)?;

        back_up_if_unusable(&config_path(dir), AppConfig::validate)?;
        back_up_if_unusable(&apps_path(dir), AppsConfig::validate)?;
        back_up_if_unusable(&macros_path(dir), MacrosConfig::validate)?;
        save_snapshot(dir, &snap)
    }

    fn validate_snapshot(snap: &ConfigSnapshot) -> Result<(), ConfigError> {
        snap.config.validate()?;
        snap.apps.validate()?;
        snap.macros.validate()
    }

    /// Write `value`, unless the file already says the same: the user may have commented it.
    fn write_if_changed<T>(path: &Path, value: &T) -> Result<(), ConfigError>
    where
        T: for<'de> Deserialize<'de> + Default + Serialize + PartialEq,
    {
        if path.exists() && read_toml_or_default::<T>(path).is_ok_and(|now| now == *value) {
            return Ok(());
        }
        write_toml_atomic(path, value)
    }

    pub fn save_snapshot(dir: &Path, snap: &ConfigSnapshot) -> Result<(), ConfigError> {
        validate_snapshot(snap)?;
        ensure_private_dir(dir)?;
        let methods = methods_dir(dir);
        if methods.exists() {
            ensure_private_dir(&methods)?;
        }
        write_if_changed(&config_path(dir), &snap.config)?;
        write_if_changed(&apps_path(dir), &snap.apps)?;
        write_if_changed(&macros_path(dir), &snap.macros)
    }

    /// Change only the typing method in the user's `config.toml`. A file that cannot be used is
    /// left as it is and reported, because only the Settings app can show what is wrong with it.
    pub fn save_method(dir: &Path, method: &str) -> Result<(), ConfigError> {
        let path = config_path(dir);
        let mut config: AppConfig = read_toml_or_default(&path)?;
        config.validate()?;
        config.method = SmolStr::new(method);
        config.validate()?;
        write_toml_atomic(&path, &config)
    }

    pub fn load_state(dir: &Path) -> Result<RuntimeState, ConfigError> {
        let st: RuntimeState = read_toml_or_default(&state_path(dir))?;
        st.validate()?;
        Ok(st)
    }

    pub fn save_state(dir: &Path, state: &RuntimeState) -> Result<(), ConfigError> {
        state.validate()?;
        write_toml_atomic(&state_path(dir), state)
    }

    fn unescape_xml(s: &str) -> String {
        s.replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&")
    }

    /// Lightweight zero-dependency XML plist parser extracting top-level MDM policy keys:
    /// `LockedMethod` (string), `DisableUpdateCheck` (bool), `ExcludedApps` (array of strings).
    pub(crate) fn parse_mdm_plist_xml(xml: &str) -> MdmPolicy {
        let mut policy = MdmPolicy::default();
        let mut rest = xml;
        let mut dict_depth: usize = 0;
        let mut array_depth: usize = 0;
        let mut current_key: Option<String> = None;
        let mut in_excluded_apps = false;

        while let Some(lt) = rest.find('<') {
            rest = &rest[lt + 1..];
            // Skip XML comments <!-- ... -->
            if let Some(after_comment_start) = rest.strip_prefix("!--") {
                if let Some(end) = after_comment_start.find("-->") {
                    rest = &after_comment_start[end + 3..];
                    continue;
                } else {
                    break;
                }
            }
            let Some(gt) = rest.find('>') else {
                break;
            };
            let raw_tag = rest[..gt].trim();
            rest = &rest[gt + 1..];

            if raw_tag.starts_with('?') || raw_tag.starts_with('!') {
                continue;
            }

            let is_closing = raw_tag.starts_with('/');
            let is_self_closing = !is_closing && raw_tag.ends_with('/');
            let tag_name = raw_tag
                .trim_start_matches('/')
                .trim_end_matches('/')
                .split_whitespace()
                .next()
                .unwrap_or("");

            match (tag_name, is_closing, is_self_closing) {
                ("dict", false, false) => {
                    if dict_depth == 1 && array_depth == 0 {
                        current_key = None;
                    }
                    dict_depth += 1;
                }
                ("dict", false, true) => {
                    if dict_depth == 1 && array_depth == 0 {
                        current_key = None;
                    }
                }
                ("dict", true, false) => {
                    dict_depth = dict_depth.saturating_sub(1);
                }
                ("array", false, false) => {
                    if dict_depth == 1 && array_depth == 0 {
                        in_excluded_apps = current_key.as_deref() == Some("ExcludedApps");
                        current_key = None;
                    }
                    array_depth += 1;
                }
                ("array", false, true) => {
                    if dict_depth == 1 && array_depth == 0 {
                        current_key = None;
                    }
                }
                ("array", true, false) => {
                    array_depth = array_depth.saturating_sub(1);
                    if array_depth == 0 {
                        in_excluded_apps = false;
                    }
                }
                ("key", false, false) => {
                    if let Some(end_idx) = rest.find("</key>") {
                        let key_text = unescape_xml(rest[..end_idx].trim());
                        rest = &rest[end_idx + "</key>".len()..];
                        if dict_depth == 1 && array_depth == 0 {
                            current_key = Some(key_text);
                        }
                    }
                }
                ("string", false, false) => {
                    if let Some(end_idx) = rest.find("</string>") {
                        let val = unescape_xml(rest[..end_idx].trim());
                        rest = &rest[end_idx + "</string>".len()..];
                        if dict_depth == 1 && array_depth == 0 {
                            if current_key.as_deref() == Some("LockedMethod") && !val.is_empty() {
                                policy.locked_method = Some(SmolStr::new(val));
                            }
                            current_key = None;
                        } else if dict_depth == 1
                            && array_depth == 1
                            && in_excluded_apps
                            && !val.is_empty()
                        {
                            policy.excluded_apps.push(SmolStr::new(val));
                        }
                    }
                }
                ("string", false, true) => {
                    if dict_depth == 1 && array_depth == 0 {
                        current_key = None;
                    }
                }
                ("true", false, _) => {
                    if dict_depth == 1 && array_depth == 0 {
                        if current_key.as_deref() == Some("DisableUpdateCheck") {
                            policy.disable_update_check = true;
                        }
                        current_key = None;
                    }
                }
                ("false", false, _) => {
                    if dict_depth == 1 && array_depth == 0 {
                        if current_key.as_deref() == Some("DisableUpdateCheck") {
                            policy.disable_update_check = false;
                        }
                        current_key = None;
                    }
                }
                ("integer" | "real" | "date" | "data", false, false) => {
                    let close_tag = format!("</{tag_name}>");
                    if let Some(end_idx) = rest.find(&close_tag) {
                        rest = &rest[end_idx + close_tag.len()..];
                    }
                    if dict_depth == 1 && array_depth == 0 {
                        current_key = None;
                    }
                }
                _ => {}
            }
        }

        policy
    }
}

#[cfg(all(test, feature = "fs"))]
mod tests {
    use super::store::PolicySource;
    use super::*;

    fn unique_tmp_dir(name: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("vkey-config-{name}-{}-{id}", std::process::id()))
    }

    /// Load settings, requiring every file to be readable.
    fn load_clean(dir: &std::path::Path, policy: Option<&std::path::Path>) -> ConfigSnapshot {
        let mut policy = policy.map(|path| PolicySource::File(path.to_path_buf()).into());
        let (snap, issues) =
            store::load_snapshot_keeping(dir, policy.as_mut(), &ConfigSnapshot::default());
        assert_eq!(issues, []);
        snap
    }

    #[test]
    fn a_broken_policy_is_reported_and_a_missing_one_is_not() {
        let dir = unique_tmp_dir("policy");
        std::fs::create_dir_all(&dir).unwrap();
        load_clean(&dir, Some(&dir.join("missing.toml")));
        for (name, content) in [
            ("policy.toml", "locked_method = "),
            ("policy.plist", "<plist><dict>"),
            ("other.plist", "not a plist"),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, content).unwrap();
            let mut policy = PolicySource::File(path.clone()).into();
            let (_, issues) =
                store::load_snapshot_keeping(&dir, Some(&mut policy), &ConfigSnapshot::default());
            assert_eq!(issues.len(), 1, "{name}");
            assert_eq!(issues[0].file, path.display().to_string());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_policy_that_becomes_unreadable_stays_in_force() {
        let dir = unique_tmp_dir("policy-typo");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("policy.toml");
        let mut policy = PolicySource::File(path.clone()).into();
        let mut method = |content: &str| {
            std::fs::write(&path, content).unwrap();
            let (snap, issues) =
                store::load_snapshot_keeping(&dir, Some(&mut policy), &ConfigSnapshot::default());
            (snap.config.method, issues.len())
        };
        assert_eq!(method("locked_method = \"vni\""), ("vni".into(), 0));
        assert_eq!(method("locked_method = "), ("vni".into(), 1));
        assert_eq!(method(""), ("telex".into(), 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_invalid_file_is_backed_up_before_saving() {
        let dir = unique_tmp_dir("invalid-backup");
        std::fs::create_dir_all(&dir).unwrap();
        let content = "version = 999\n";
        std::fs::write(dir.join("macros.toml"), content).unwrap();
        store::save_user_changes(&dir, &ConfigSnapshot::default(), &ConfigSnapshot::default())
            .unwrap();
        let backup = std::fs::read_to_string(dir.join("macros.toml.bak")).unwrap();
        assert_eq!(backup, content);
        assert!(!dir.join("config.toml.bak").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_rule_of_the_user_lifts_an_exclusion_of_the_administrator() {
        let mut snap = ConfigSnapshot::default();
        for name in ["citrix-viewer", "keepass.exe"] {
            snap.apps.rules.insert(name.into(), AppRule::default());
        }
        let policy = MdmPolicy {
            excluded_apps: vec!["Citrix-*".into(), "KeePass.exe".into()],
            ..MdmPolicy::default()
        };
        policy.apply(&mut snap);
        for name in ["citrix-viewer", "keepass.exe", "KeePass.exe"] {
            assert!(snap.apps.is_excluded(name), "{name}");
        }
        assert!(!snap.apps.is_excluded("citrix"));
        assert!(!snap.apps.is_excluded(""));
    }

    #[test]
    fn roundtrip_snapshot_atomic_write() {
        let tmp = unique_tmp_dir("roundtrip");
        let _ = std::fs::remove_dir_all(&tmp);

        let mut snap = ConfigSnapshot::default();
        snap.config.method = SmolStr::new_static("vni");
        snap.config.tone_style = ToneStyle::Old;
        snap.apps.rules.insert(
            SmolStr::new_static("com.apple.Terminal"),
            AppRule {
                display_name: Some(SmolStr::new_static("Terminal")),
                pinned_mode: Some(InputMode::English),
                strategy: CompositionStrategy::HiddenPreedit,
                excluded: false,
            },
        );

        store::save_snapshot(&tmp, &snap).unwrap();
        let loaded = load_clean(&tmp, None);
        assert_eq!(loaded, snap);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rejects_empty_macro_trigger() {
        let mut macros = MacrosConfig::default();
        macros.entries.push(MacroEntry {
            trigger: SmolStr::new_static("   "),
            expansion: SmolStr::new_static("test"),
            enabled: true,
        });
        assert!(macros.validate().is_err());
    }

    #[cfg(unix)]
    #[test]
    fn enforces_0700_dir_and_0600_file_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = unique_tmp_dir("perms");
        let _ = std::fs::remove_dir_all(&tmp);

        let methods = store::methods_dir(&tmp);
        store::ensure_private_dir(&methods).unwrap();

        let snap = ConfigSnapshot::default();
        store::save_snapshot(&tmp, &snap).unwrap();
        store::save_state(&tmp, &RuntimeState::default()).unwrap();

        let dir_mode = std::fs::metadata(&tmp).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700, "config dir must be 0700");

        let methods_mode = std::fs::metadata(&methods).unwrap().permissions().mode() & 0o777;
        assert_eq!(methods_mode, 0o700, "methods dir must be 0700");

        for file in [
            store::config_path(&tmp),
            store::apps_path(&tmp),
            store::macros_path(&tmp),
            store::state_path(&tmp),
        ] {
            let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{} must be 0600", file.display());
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn mdm_xml_plist_overlay_enforces_corporate_policy() {
        let tmp = unique_tmp_dir("mdm-xml");
        let _ = std::fs::remove_dir_all(&tmp);

        let mut user_snap = ConfigSnapshot::default();
        user_snap.config.method = SmolStr::new_static("vni");
        user_snap.config.check_updates_opt_in = true;
        user_snap.apps.rules.insert(
            SmolStr::new_static("com.1password.1password"),
            AppRule {
                display_name: Some(SmolStr::new_static("1Password")),
                pinned_mode: Some(InputMode::Vietnamese),
                strategy: CompositionStrategy::Auto,
                excluded: false,
            },
        );
        store::save_snapshot(&tmp, &user_snap).unwrap();

        let plist_path = tmp.join("dev.vkey.app.plist");
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>NestedIgnored</key>
    <dict>
        <key>LockedMethod</key>
        <string>should_not_override</string>
    </dict>
    <key>LockedMethod</key>
    <string>telex</string>
    <key>DisableUpdateCheck</key>
    <true/>
    <key>ExcludedApps</key>
    <array>
        <string>com.1password.1password</string>
        <string>com.apple.Terminal</string>
    </array>
</dict>
</plist>
"#;
        std::fs::write(&plist_path, xml).unwrap();

        let effective = load_clean(&tmp, Some(&plist_path));
        assert_eq!(effective.config.method.as_str(), "telex");
        assert!(!effective.config.check_updates_opt_in);
        assert!(effective.apps.is_excluded("com.1password.1password"));
        assert_eq!(effective.apps.pinned_mode("com.1password.1password"), None);
        assert!(effective.apps.is_excluded("com.apple.Terminal"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mdm_binary_plist_is_parsed_via_plutil() {
        let tmp = unique_tmp_dir("mdm-bplist");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let plist_path = tmp.join("dev.vkey.app.plist");
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>LockedMethod</key>
    <string>simple_telex</string>
    <key>DisableUpdateCheck</key>
    <true/>
    <key>ExcludedApps</key>
    <array>
        <string>com.bitwarden.desktop</string>
    </array>
</dict>
</plist>
"#;
        std::fs::write(&plist_path, xml).unwrap();
        let status = std::process::Command::new("/usr/bin/plutil")
            .args(["-convert", "binary1"])
            .arg(&plist_path)
            .status()
            .unwrap();
        assert!(status.success());

        let bytes = std::fs::read(&plist_path).unwrap();
        assert!(bytes.starts_with(b"bplist"));

        let policy = PolicySource::File(plist_path).read().unwrap();
        assert_eq!(policy.locked_method.as_deref(), Some("simple_telex"));
        assert!(policy.disable_update_check);
        assert_eq!(
            policy.excluded_apps,
            vec![SmolStr::new_static("com.bitwarden.desktop")]
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[cfg(windows)]
    #[test]
    fn a_policy_in_the_registry_is_read_and_wrong_types_are_reported() {
        let root = windows_registry::CURRENT_USER;
        let path = format!(r"Software\VKeyPolicyTest-{}", std::process::id());
        assert_eq!(
            store::read_policy_key(root, &path).unwrap(),
            MdmPolicy::default()
        );

        let key = root.create(&path).unwrap();
        assert_eq!(
            store::read_policy_key(root, &path).unwrap(),
            MdmPolicy::default()
        );
        key.set_string("LockedMethod", "vni").unwrap();
        key.set_u32("DisableUpdateCheck", 1).unwrap();
        key.set_multi_string("ExcludedApps", &["mstsc.exe", "putty.exe"])
            .unwrap();
        assert_eq!(
            store::read_policy_key(root, &path).unwrap(),
            MdmPolicy {
                locked_method: Some("vni".into()),
                disable_update_check: true,
                excluded_apps: vec!["mstsc.exe".into(), "putty.exe".into()],
            }
        );

        key.set_string("DisableUpdateCheck", "1").unwrap();
        let error = store::read_policy_key(root, &path).unwrap_err();
        assert!(error.to_string().contains("must be a REG_DWORD value"));
        root.remove_tree(&path).unwrap();
    }

    #[test]
    fn mdm_toml_policy_overlay_works_cross_platform() {
        let tmp = unique_tmp_dir("mdm-toml");
        let _ = std::fs::remove_dir_all(&tmp);

        let mut user_snap = ConfigSnapshot::default();
        user_snap.config.method = SmolStr::new_static("vni");
        user_snap.config.check_updates_opt_in = true;
        store::save_snapshot(&tmp, &user_snap).unwrap();

        let policy_path = tmp.join("policy.toml");
        let toml_src = r#"
locked_method = "telex"
disable_update_check = true
excluded_apps = ["keepassxc", "1password.exe"]
"#;
        std::fs::write(&policy_path, toml_src).unwrap();

        let effective = load_clean(&tmp, Some(&policy_path));
        assert_eq!(effective.config.method.as_str(), "telex");
        assert!(!effective.config.check_updates_opt_in);
        assert!(effective.apps.is_excluded("keepassxc"));
        assert!(effective.apps.is_excluded("1password.exe"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rejects_path_traversal_method_ids_and_future_schema_versions() {
        for bad_id in ["", "   ", "../evil", "foo/bar", "foo\\bar", "telex.toml"] {
            let cfg = AppConfig {
                method: SmolStr::new(bad_id),
                ..AppConfig::default()
            };
            assert!(
                cfg.validate().is_err(),
                "expected invalid method id {bad_id:?}"
            );
        }
        assert!(is_valid_method_id("custom_telex-2"));

        let future_cfg = AppConfig {
            version: CURRENT_SCHEMA_VERSION + 1,
            ..AppConfig::default()
        };
        assert!(future_cfg.validate().is_err());

        // MDM locked_method ignores invalid traversal strings
        let mut snap = ConfigSnapshot::default();
        let mdm = MdmPolicy {
            locked_method: Some(SmolStr::new_static("../../etc/passwd")),
            ..MdmPolicy::default()
        };
        mdm.apply(&mut snap);
        assert_eq!(snap.config.method.as_str(), "telex");
    }

    #[test]
    fn xml_plist_unescape_does_not_double_unescape_entities() {
        let xml = r#"<plist><dict>
            <key>ExcludedApps</key>
            <array><string>app&amp;lt;1&amp;gt;</string></array>
        </dict></plist>"#;
        let policy = store::parse_mdm_plist_xml(xml);
        assert_eq!(
            policy.excluded_apps,
            vec![SmolStr::new_static("app&lt;1&gt;")]
        );
    }

    #[test]
    fn wildcard_app_rules_and_builtin_english_classification_work() {
        let mut apps = AppsConfig::default();
        apps.rules.insert(
            SmolStr::new_static("com.jetbrains.*"),
            AppRule {
                display_name: None,
                pinned_mode: Some(InputMode::English),
                strategy: CompositionStrategy::HiddenPreedit,
                excluded: false,
            },
        );
        apps.rules.insert(
            SmolStr::new_static("steam_app_*"),
            AppRule {
                display_name: None,
                pinned_mode: None,
                strategy: CompositionStrategy::Auto,
                excluded: true,
            },
        );

        assert_eq!(
            apps.pinned_mode("com.jetbrains.rustrover"),
            Some(InputMode::English)
        );
        assert!(apps.is_excluded("steam_app_730"));
        assert!(!apps.is_excluded("org.gnome.TextEditor"));

        assert!(builtin_prefers_english("com.apple.Terminal"));
        assert!(builtin_prefers_english("com.valvesoftware.steam"));
        assert!(builtin_prefers_english("alacritty"));
        assert!(builtin_prefers_english("co.zeit.hyper"), "every terminal");
        assert!(builtin_prefers_english("steam_app_570"));
        assert!(builtin_prefers_english("Code.exe"));
        assert!(builtin_prefers_english(
            r"C:\Program Files (x86)\Steam\steamapps\common\CS2\cs2.exe"
        ));
        assert!(!builtin_prefers_english("com.apple.Notes"));
        assert!(!builtin_prefers_english("notepad.exe"));

        // Smart DirectReplace default: terminals stay HiddenPreedit, browsers/apps use DirectReplace.
        assert_eq!(
            builtin_app_strategy("com.apple.Terminal"),
            CompositionStrategy::HiddenPreedit
        );
        assert_eq!(
            builtin_app_strategy("com.mitchellh.ghostty"),
            CompositionStrategy::HiddenPreedit
        );
        assert_eq!(
            builtin_app_strategy("com.google.Chrome"),
            CompositionStrategy::DirectReplace
        );
        assert_eq!(
            builtin_app_strategy("com.microsoft.teams2"),
            CompositionStrategy::DirectReplace
        );
        assert_eq!(
            builtin_app_strategy("com.apple.Notes"),
            CompositionStrategy::DirectReplace
        );
    }

    #[test]
    fn the_least_recently_chosen_app_is_forgotten_first() {
        let mut state = RuntimeState::default();
        for i in 0..RuntimeState::MAX_REMEMBERED_APPS {
            assert!(state.remember(&format!("app.{i}"), InputMode::English));
        }
        assert!(!state.remember("app.0", InputMode::English), "unchanged");
        assert!(state.remember("app.0", InputMode::Vietnamese));
        assert!(state.remember("one.more", InputMode::English));
        assert_eq!(state.mode_of("app.0"), Some(InputMode::Vietnamese));
        assert_eq!(state.mode_of("app.1"), None);
        assert_eq!(state.app_modes.len(), RuntimeState::MAX_REMEMBERED_APPS);
    }

    #[test]
    fn issue_link_encodes_its_parts() {
        let url = typing_issue_url(
            &ConfigSnapshot::default(),
            "Linux & \"KDE\"",
            Some("com.example.App & Co#1"),
        );
        let query = url.strip_prefix(ISSUES_NEW_URL).unwrap();
        assert!(
            query.starts_with(
                "?template=typing-bug.yml&app=com.example.App%20%26%20Co%231\
                 &system=Linux%20%26%20%22KDE%22&settings=VKey%20"
            ),
            "{url}"
        );
        assert!(query.contains("method%20telex"), "{url}");
    }

    #[test]
    fn words_to_keep_must_be_typeable_as_one_word() {
        let mut config = AppConfig {
            keep_words: vec!["test".into(), "h2".into()],
            ..AppConfig::default()
        };
        assert!(config.validate().is_ok());
        for bad in ["", "two words", "tét"] {
            config.keep_words = vec![bad.into()];
            assert!(config.validate().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn one_broken_file_does_not_reset_the_others_and_is_backed_up() {
        let dir = unique_tmp_dir("lenient");
        let mut snap = ConfigSnapshot::default();
        snap.config.method = SmolStr::new_static("vni");
        store::save_snapshot(&dir, &snap).unwrap();
        std::fs::write(store::macros_path(&dir), "entries = [[[ my macros").unwrap();

        let (loaded, issues) = store::load_snapshot_keeping(&dir, None, &ConfigSnapshot::default());
        assert_eq!(loaded.config.method, "vni");
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].file, "macros.toml");

        store::save_user_changes(&dir, &loaded, &loaded).unwrap();
        let kept = std::fs::read_to_string(dir.join("macros.toml.bak")).unwrap();
        assert!(kept.contains("my macros"));
        load_clean(&dir, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_keeps_what_was_changed_elsewhere_in_the_meantime() {
        let dir = unique_tmp_dir("merge");
        let shown = ConfigSnapshot::default();
        store::save_snapshot(&dir, &shown).unwrap();

        // Meanwhile: another method from the input menu, and macros from a text editor.
        store::save_method(&dir, "vni").unwrap();
        let macros = "# mine\n[[entries]]\ntrigger = \"hn\"\nexpansion = \"Hà Nội\"\n";
        std::fs::write(store::macros_path(&dir), macros).unwrap();

        let mut edited = shown.clone();
        edited.config.quick_telex = true;
        edited.apps.rules.insert("notes".into(), AppRule::default());
        store::save_user_changes(&dir, &shown, &edited).unwrap();
        let saved = load_clean(&dir, None);
        assert_eq!(saved.config.method, "vni");
        assert!(saved.config.quick_telex);
        assert!(saved.apps.rules.contains_key("notes"));
        let kept = std::fs::read_to_string(store::macros_path(&dir)).unwrap();
        assert_eq!(kept, macros);

        // Taking the rule away again is a change too.
        store::save_user_changes(&dir, &edited, &shown).unwrap();
        assert!(load_clean(&dir, None).apps.rules.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn macros_added_in_two_places_are_all_kept() {
        let dir = unique_tmp_dir("merge-list");
        let entry = |trigger: &str, expansion: &str| MacroEntry {
            trigger: trigger.into(),
            expansion: expansion.into(),
            enabled: true,
        };
        let with = |entries: &[MacroEntry]| {
            let mut snap = ConfigSnapshot::default();
            snap.macros.entries = entries.to_vec();
            snap
        };
        let (a, b, c) = (entry("a", "1"), entry("b", "1"), entry("c", "1"));
        let shown = with(&[a.clone(), b.clone(), c.clone()]);
        // Elsewhere: `a` changed, `b` removed, `d` added. In the window: `c` changed, `e` added.
        let (a2, c2) = (entry("a", "2"), entry("c", "2"));
        let (d, e) = (entry("d", "1"), entry("e", "1"));
        store::save_snapshot(&dir, &with(&[a2.clone(), c.clone(), d.clone()])).unwrap();
        store::save_user_changes(&dir, &shown, &with(&[a, b, c2.clone(), e.clone()])).unwrap();
        assert_eq!(load_clean(&dir, None).macros.entries, [a2, c2, e, d]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_too_large_to_be_read_again_are_not_saved() {
        let dir = unique_tmp_dir("too-large");
        let mut snap = ConfigSnapshot::default();
        store::save_snapshot(&dir, &snap).unwrap();
        snap.macros.entries = (0..300)
            .map(|i| MacroEntry {
                trigger: format!("m{i}").into(),
                expansion: "x".repeat(4000).into(),
                enabled: true,
            })
            .collect();
        assert!(store::save_snapshot(&dir, &snap).is_err());
        assert_eq!(load_clean(&dir, None), ConfigSnapshot::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn saving_through_a_link_keeps_the_link() {
        let root = unique_tmp_dir("linked-file");
        let (dir, real) = (root.join("config"), root.join("dotfiles/config.toml"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(real.parent().unwrap()).unwrap();
        std::fs::write(&real, "version = 1\n").unwrap();
        std::os::unix::fs::symlink(&real, store::config_path(&dir)).unwrap();
        store::save_method(&dir, "vni").unwrap();
        assert!(store::config_path(&dir).is_symlink());
        assert!(std::fs::read_to_string(&real).unwrap().contains("vni"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn managed_policy_is_never_written_into_user_files() {
        let dir = unique_tmp_dir("policy-save");
        let mut own = ConfigSnapshot::default();
        own.config.method = SmolStr::new_static("vni");
        store::save_snapshot(&dir, &own).unwrap();

        let policy = MdmPolicy {
            locked_method: Some(SmolStr::new_static("telex")),
            disable_update_check: true,
            excluded_apps: vec![SmolStr::new_static("corp.vault")],
        };
        let mut effective = own.clone();
        policy.apply(&mut effective);
        let shown = effective.clone();
        effective.config.quick_telex = true;
        store::save_user_changes(&dir, &shown, &effective).unwrap();

        let saved = load_clean(&dir, None);
        assert_eq!(saved.config.method, "vni");
        assert!(saved.config.quick_telex);
        assert!(!saved.apps.rules.contains_key("corp.vault"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
