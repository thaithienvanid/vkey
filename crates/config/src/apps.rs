//! Rules for single applications, and what VKey knows about well-known ones.

use crate::schema::{
    CURRENT_SCHEMA_VERSION, CompositionStrategy, ConfigError, InputMode, validate_schema_version,
};
use serde::{Deserialize, Serialize};
use smol_str::SmolStr;
use std::collections::BTreeMap;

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

    /// The rules that name `app_id`, with their patterns.
    fn matching_rules(&self, app_id: &str) -> impl Iterator<Item = (&SmolStr, &AppRule)> {
        self.rules
            .iter()
            .filter(move |(pattern, _)| pattern_matches(pattern, app_id))
    }

    /// The most specific rule for `app_id`: its exact name, then a name that differs in case
    /// (Windows file names), then the longest pattern with a `*` at the start or end
    /// (`com.jetbrains.*` before `com.*`).
    pub fn rule_for(&self, app_id: &str) -> Option<&AppRule> {
        self.matching_rules(app_id)
            .max_by_key(|(pattern, _)| {
                (
                    *pattern == app_id,
                    pattern.eq_ignore_ascii_case(app_id),
                    pattern.len(),
                )
            })
            .map(|(_, rule)| rule)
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
        self.matching_rules(bundle_id)
            .any(|(_, rule)| rule.excluded)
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
