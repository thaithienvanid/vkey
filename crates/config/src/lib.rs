//! vkey configuration: typed TOML files shared by the IME and the settings app.
//!
//! * `config.toml` — written by the settings app (or by hand), read by the IME.
//! * `state.toml`  — written only by the IME (remembered per-app mode).
//!
//! Every file carries `version`. Missing fields take defaults, so old files
//! keep loading in new builds.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use vkey_engine::{EngineConfig, MethodKind, ToneStyle};

pub const CONFIG_VERSION: u32 = 1;

/// This build's version: the package version, plus the commit when built by
/// `scripts/bundle-macos.sh` (`VKEY_BUILD`), e.g. `0.1.0+a27f08a`. The app
/// and its bundled input source share it, so any new build counts as an
/// update and replaces the installed input source.
pub const BUILD_VERSION: &str = match option_env!("VKEY_BUILD_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};
pub const CONFIG_FILE: &str = "config.toml";
pub const STATE_FILE: &str = "state.toml";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Method {
    #[default]
    Telex,
    SimpleTelex,
    Vni,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Style {
    /// hòa, thúy
    #[default]
    Old,
    /// hoà, thuý
    Modern,
}

/// The Vietnamese/English toggle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Toggle {
    /// Tap Control and Shift together, then release, with no other key.
    #[default]
    CtrlShift,
    /// No hotkey; switch from the input menu only.
    Off,
}

/// Language of vkey's own windows and menus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UiLanguage {
    /// Vietnamese when the system prefers Vietnamese, English otherwise.
    #[default]
    Auto,
    En,
    Vi,
}

/// Settings for one app, overriding the global ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct AppSettings {
    pub no_underline: bool,
    /// Classic mode: corrections are sent as keystrokes (Backspace, then the
    /// new letters), for apps that cannot correct text in place, such as
    /// terminals. Needs the Accessibility permission; only applies without
    /// underline.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub classic: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    #[default]
    Vietnamese,
    English,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Config {
    pub version: u32,
    pub method: Method,
    pub tone_style: Style,
    pub restore_invalid: bool,
    pub toggle: Toggle,
    /// Remember Vietnamese/English per app: switching changes only the
    /// current app, and each app comes back the way it was left. Off by
    /// default, so the V/E in the menu bar always tells the truth.
    pub per_app_mode: bool,
    /// Type straight into the text, with no underline, in every app. vkey
    /// checks each correction against the text before the caret; a text
    /// field that cannot report its text is underlined until focus moves.
    pub no_underline: bool,
    /// Per-app overrides, by bundle ID.
    pub apps: BTreeMap<String, AppSettings>,
    /// Language of the vkey app and menus.
    pub ui_language: UiLanguage,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: CONFIG_VERSION,
            method: Method::Telex,
            tone_style: Style::Old,
            restore_invalid: true,
            toggle: Toggle::CtrlShift,
            per_app_mode: false,
            no_underline: true,
            apps: BTreeMap::new(),
            ui_language: UiLanguage::Auto,
        }
    }
}

impl Config {
    pub fn engine(&self) -> EngineConfig {
        EngineConfig {
            method: match self.method {
                Method::Telex => MethodKind::Telex,
                Method::SimpleTelex => MethodKind::SimpleTelex,
                Method::Vni => MethodKind::Vni,
            },
            tone_style: match self.tone_style {
                Style::Old => ToneStyle::Old,
                Style::Modern => ToneStyle::Modern,
            },
            restore_invalid: self.restore_invalid,
        }
    }

    /// Whether `app` uses classic mode (see [`AppSettings::classic`]).
    pub fn classic_for(&self, app: Option<&str>) -> bool {
        app.and_then(|a| self.apps.get(a))
            .is_some_and(|s| s.classic && s.no_underline)
    }

    /// Whether to type without underline in `app` (None: unknown app).
    pub fn no_underline_for(&self, app: Option<&str>) -> bool {
        match app {
            None => self.no_underline,
            Some(a) => self
                .apps
                .get(a)
                .map_or(self.no_underline, |s| s.no_underline),
        }
    }
}

/// Written only by the IME.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub version: u32,
    /// Bundle ID → last mode used in that app.
    pub apps: BTreeMap<String, Mode>,
}

/// An app the user can pick for per-app settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct AppInfo {
    /// Bundle ID.
    pub id: String,
    /// Name as Finder shows it.
    pub name: String,
    /// vkey has been used in it.
    pub recent: bool,
}

/// What the settings app knows about the installed input source.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct ImeStatus {
    /// Installing is supported on this OS (macOS today).
    pub supported: bool,
    /// The input source is in place (e.g. `~/Library/Input Methods/vkey.app`).
    pub installed: bool,
    /// Version of the installed input source.
    pub version: Option<String>,
    /// Version bundled with this settings app; differs when an update is ready.
    pub bundled_version: Option<String>,
    /// macOS lists vkey's Vietnamese mode as enabled in Input Sources.
    pub enabled: bool,
    /// vkey is the input source in use right now.
    pub selected: bool,
}

impl ImeStatus {
    /// Ready to type: installed and enabled.
    pub fn ready(&self) -> bool {
        self.installed && self.enabled
    }

    pub fn update_available(&self) -> bool {
        self.installed && self.bundled_version.is_some() && self.version != self.bundled_version
    }
}

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Parse(toml::de::Error),
    /// Written by a newer vkey than this one understands.
    TooNew(u32),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Parse(e) => write!(f, "{e}"),
            Error::TooNew(v) => write!(f, "file version {v} is newer than {CONFIG_VERSION}"),
        }
    }
}

impl std::error::Error for Error {}

/// Loads a file; a missing file gives the default. Invalid files are errors,
/// so the caller can keep its last good value.
pub fn load<T: DeserializeOwned + Default + Versioned>(path: &Path) -> Result<T, Error> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(T::default()),
        Err(e) => return Err(Error::Io(e)),
    };
    let value: T = toml::from_str(&text).map_err(Error::Parse)?;
    if value.version() > CONFIG_VERSION {
        return Err(Error::TooNew(value.version()));
    }
    Ok(value)
}

/// Writes a file atomically: a temp file in the same folder, then a rename.
pub fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let text = toml::to_string_pretty(value).map_err(io::Error::other)?;
    let tmp = dir.join(format!(
        ".{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("vkey")
    ));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}

pub trait Versioned {
    fn version(&self) -> u32;
}

impl Versioned for Config {
    fn version(&self) -> u32 {
        self.version
    }
}

impl Versioned for State {
    fn version(&self) -> u32 {
        self.version
    }
}

/// The folder holding vkey's files for this user.
pub fn config_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return home.map(|h| h.join("Library/Application Support/vkey"));
    }
    if cfg!(windows) {
        return std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("vkey"));
    }
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".config")))
        .map(|d| d.join("vkey"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let c: Config = load(&dir.path().join(CONFIG_FILE)).unwrap();
        assert_eq!(c, Config::default());
    }

    #[test]
    fn partial_file_fills_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join(CONFIG_FILE);
        fs::write(
            &p,
            "version = 1\nmethod = \"vni\"\ntone-style = \"modern\"\n",
        )
        .unwrap();
        let c: Config = load(&p).unwrap();
        assert_eq!(c.method, Method::Vni);
        assert_eq!(c.tone_style, Style::Modern);
        assert!(c.restore_invalid);
        assert_eq!(c.engine().method, MethodKind::Vni);
    }

    #[test]
    fn per_app_overrides_parse() {
        let c: Config = toml::from_str(
            "no-underline = false\n[apps]\n\"com.apple.Notes\" = { no-underline = true }\n",
        )
        .unwrap();
        assert!(!c.no_underline);
        assert!(c.no_underline_for(Some("com.apple.Notes")));
        assert!(!c.no_underline_for(Some("com.google.Chrome")));
    }

    #[test]
    fn per_app_overrides_the_global_switch() {
        let mut c = Config::default();
        // No app is underlined by default, terminals included.
        assert!(c.no_underline_for(Some("com.google.Chrome")));
        assert!(c.no_underline_for(Some("com.apple.Terminal")));
        assert!(c.no_underline_for(None));

        let set = |c: &mut Config, id: &str, on: bool| {
            c.apps.insert(
                id.into(),
                AppSettings {
                    no_underline: on,
                    classic: false,
                },
            );
        };
        set(&mut c, "com.google.Chrome", false);
        assert!(!c.no_underline_for(Some("com.google.Chrome")));
        assert!(c.no_underline_for(Some("com.apple.Terminal")));

        // Global off: everything underlines unless overridden.
        c.no_underline = false;
        assert!(!c.no_underline_for(Some("com.apple.Notes")));
        set(&mut c, "com.apple.Notes", true);
        assert!(c.no_underline_for(Some("com.apple.Notes")));
    }

    #[test]
    fn classic_mode_is_per_app_and_needs_no_underline() {
        let mut c: Config = toml::from_str(
            "[apps]\n\"com.superlogical.rex\" = { no-underline = true, classic = true }\n\"a\" = { no-underline = false, classic = true }\n\"b\" = { no-underline = true }\n",
        )
        .unwrap();
        assert!(c.classic_for(Some("com.superlogical.rex")));
        assert!(!c.classic_for(Some("a")), "classic needs no underline");
        assert!(!c.classic_for(Some("b")));
        assert!(!c.classic_for(None));
        // Off is not written, so files stay short.
        c.apps.remove("a");
        c.apps.remove("com.superlogical.rex");
        assert!(!toml::to_string(&c).unwrap().contains("classic"));
    }

    #[test]
    fn invalid_and_newer_files_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join(CONFIG_FILE);
        fs::write(&p, "method = 42").unwrap();
        assert!(matches!(load::<Config>(&p), Err(Error::Parse(_))));
        fs::write(&p, "version = 99").unwrap();
        assert!(matches!(load::<Config>(&p), Err(Error::TooNew(99))));
    }

    #[test]
    fn save_round_trips_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub").join(STATE_FILE);
        let mut s = State {
            version: CONFIG_VERSION,
            ..State::default()
        };
        s.apps.insert("com.apple.Terminal".into(), Mode::English);
        save(&p, &s).unwrap();
        assert_eq!(load::<State>(&p).unwrap(), s);
        assert_eq!(
            fs::read_dir(p.parent().unwrap()).unwrap().count(),
            1,
            "temp file left behind"
        );
    }
}
