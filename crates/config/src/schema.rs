//! What the settings files hold, and which values are valid. The app rules are in `apps.rs`.

use crate::apps::AppsConfig;
use serde::{Deserialize, Serialize};
use smol_str::SmolStr;
use vkey_engine::{EngineConfig, MacroRule};
use vkey_methods::MethodSpec;

pub const CURRENT_SCHEMA_VERSION: u32 = 1;
pub const MAX_CONFIG_FILE_BYTES: u64 = 1_048_576; // 1 MiB safety cap

/// Validate that a method ID is a safe identifier (`1..=64` ASCII `[a-zA-Z0-9_-]`)
/// with zero path-separator or traversal characters.
pub fn is_valid_method_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub(crate) fn validate_schema_version(version: u32, kind: &str) -> Result<(), ConfigError> {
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
    pub(crate) app_modes: Vec<AppMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AppMode {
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
        self.app_modes.push(AppMode {
            app: app.into(),
            mode,
        });
        self.tidy();
        true
    }

    /// Keep the newest entry of each app, and no more than [`Self::MAX_REMEMBERED_APPS`].
    pub(crate) fn tidy(&mut self) {
        let mut seen = std::collections::BTreeSet::new();
        let mut newest: Vec<AppMode> = std::mem::take(&mut self.app_modes)
            .into_iter()
            .rev()
            .filter(|entry| seen.insert(entry.app.clone()))
            .take(Self::MAX_REMEMBERED_APPS)
            .collect();
        newest.reverse();
        self.app_modes = newest;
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
