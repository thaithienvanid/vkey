//! What the settings app's backend and its interface tell each other, and the addresses they open.

use crate::schema::ConfigSnapshot;
use serde::{Deserialize, Serialize};

pub const REPO_URL: &str = "https://github.com/thaithienvanid/vkey";
pub const RELEASES_LATEST_URL: &str = "https://github.com/thaithienvanid/vkey/releases/latest";
pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/thaithienvanid/vkey/releases/latest";
pub const ISSUES_NEW_URL: &str = "https://github.com/thaithienvanid/vkey/issues/new";
pub const DONATE_URL: &str = "https://ko-fi.com/thaithienvanid";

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

/// Why installing or removing the input method stopped, so the UI can explain it in the user's
/// language. `detail` is technical text for support.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImeError {
    pub code: ImeErrorCode,
    pub detail: String,
}

/// Each platform reports the subset that can happen there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImeErrorCode {
    /// The user dismissed the administrator prompt. Nothing was changed.
    Cancelled,
    /// Everything is in place, but the system loads it at the next login.
    LogoutRequired,
    /// The input method engine is missing from this copy of the app.
    EngineMissing,
    /// Administrator rights could not be requested at all.
    NoAdminRights,
    IbusMissing,
    Fcitx5Running,
    /// A package manager owns the files, so it has to remove them.
    Packaged,
    /// Also one that this version of the interface does not know.
    #[default]
    #[serde(other)]
    Other,
}

impl From<ImeErrorCode> for ImeError {
    fn from(code: ImeErrorCode) -> Self {
        Self {
            code,
            detail: String::new(),
        }
    }
}

impl From<String> for ImeError {
    fn from(detail: String) -> Self {
        Self {
            code: ImeErrorCode::Other,
            detail,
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
