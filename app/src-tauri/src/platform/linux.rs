mod input_sources;

use input_sources::Fcitx5Group;
use std::collections::{BTreeMap, HashMap};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::Manager;
use vkey_config::{ImeStatus, RunningApp};

use crate::{ImeError, ImeErrorCode};

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

// IBus loads engine components only from the system data directory, so that is where VKey installs.
const IBUS_BIN: &str = "/usr/lib/vkey/vkey-ibus";
const IBUS_XML: &str = "/usr/share/ibus/component/vkey.xml";
const ICON: &str = "/usr/share/icons/hicolor/512x512/apps/vkey.png";
const ICON_PNG: &[u8] = include_bytes!("../../icons/icon.png");
const COMPONENT_XML_TEMPLATE: &str =
    include_str!("../../../../platforms/linux-ibus/data/vkey.xml.in");

fn user_fcitx5_conf() -> PathBuf {
    home_dir().join(".local/share/fcitx5/inputmethod/vkey.conf")
}

fn system_fcitx5_conf() -> PathBuf {
    PathBuf::from("/usr/share/fcitx5/inputmethod/vkey.conf")
}

/// The input method framework that delivers keys to applications in this session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Framework {
    Fcitx5,
    Ibus,
}

fn framework() -> Framework {
    let exists = |program: &str| Command::new(program).arg("--help").output().is_ok();
    // Without a running framework, the only one that is installed is the one to set up.
    if fcitx5_active_engine().is_some() || (!exists("ibus") && exists("fcitx5-remote")) {
        Framework::Fcitx5
    } else {
        Framework::Ibus
    }
}

/// `desktops` is the value of `XDG_CURRENT_DESKTOP`, for example `ubuntu:GNOME`.
fn has_desktop(desktops: &str, name: &str) -> bool {
    desktops.split(':').any(|d| d.eq_ignore_ascii_case(name))
}

fn is_plasma_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| has_desktop(&d, "KDE"))
}

/// The desktop file of the input method that KWin starts, from the contents of `kwinrc`.
fn kwin_input_method(kwinrc: &str) -> Option<&str> {
    kwinrc
        .lines()
        .skip_while(|line| line.trim() != "[Wayland]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        // The key may carry a flag, as in `InputMethod[$e]`.
        .find(|(key, _)| key.split('[').next() == Some("InputMethod"))
        .map(|(_, value)| value.trim())
}

/// Whether KWin's input method belongs to `framework`: `org.fcitx.Fcitx5.desktop` or
/// `org.freedesktop.IBus.Panel.Wayland.Gtk3.desktop`, for example, and not an on-screen keyboard.
fn kwin_starts(input_method: &str, framework: Framework) -> bool {
    input_method.to_ascii_lowercase().contains(match framework {
        Framework::Fcitx5 => "fcitx5",
        Framework::Ibus => "ibus",
    })
}

fn needs_kwin_setup(framework: Framework) -> bool {
    if !is_plasma_wayland() {
        return false;
    }
    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .unwrap_or_else(|| home_dir().join(".config"));
    let system = std::env::var("XDG_CONFIG_DIRS").unwrap_or_else(|_| "/etc/xdg".into());
    // The user's file comes first; distributions put their defaults in the others.
    let input_method = std::iter::once(config_home)
        .chain(system.split(':').map(PathBuf::from))
        .filter_map(|dir| std::fs::read_to_string(dir.join("kwinrc")).ok())
        .find_map(|kwinrc| kwin_input_method(&kwinrc).map(str::to_string));
    !input_method.is_some_and(|name| kwin_starts(&name, framework))
}

fn system_language_is_vi() -> bool {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var)
            && !val.trim().is_empty()
        {
            return val.to_ascii_lowercase().starts_with("vi");
        }
    }
    false
}

fn fcitx5_active_engine() -> Option<String> {
    let out = Command::new("fcitx5-remote").arg("-n").output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn ibus_active_engine() -> Option<String> {
    let out = Command::new("ibus").arg("engine").output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn ibus_has_vkey_engine() -> bool {
    let Ok(out) = Command::new("ibus").arg("list-engine").output() else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .any(|line| line.trim().starts_with("vkey") || line.contains("VKey"))
}

fn find_source_ibus_bin(app: &tauri::AppHandle) -> Option<PathBuf> {
    if let Ok(res_dir) = app.path().resource_dir() {
        let embedded = res_dir.join("vkey-ibus");
        if embedded.exists() {
            return Some(embedded);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("vkey-ibus");
            if sibling.exists() {
                return Some(sibling);
            }
        }
        for ancestor in exe.ancestors() {
            for profile in ["release", "debug"] {
                let candidate = ancestor.join("target").join(profile).join("vkey-ibus");
                if candidate.exists() {
                    return Some(candidate);
                }
            }
        }
    }
    Some(PathBuf::from(IBUS_BIN)).filter(|p| p.exists())
}

fn is_ime_outdated(app: &tauri::AppHandle) -> bool {
    find_source_ibus_bin(app)
        .is_some_and(|source| super::files_differ(&source, Path::new(IBUS_BIN)))
}

/// Replacing the system files needs the administrator password, so an outdated engine is only
/// reported in the status; the user starts the upgrade.
pub fn auto_upgrade_ime_if_needed(_app: &tauri::AppHandle) {}

fn is_ibus_engine_installed() -> bool {
    Path::new(IBUS_XML).exists() && Path::new(IBUS_BIN).exists()
}

pub fn query_ime_status(app: &tauri::AppHandle) -> ImeStatus {
    let framework = framework();
    let (installed, enabled, active_engine, install_path);
    match framework {
        Framework::Fcitx5 => {
            let conf = [user_fcitx5_conf(), system_fcitx5_conf()]
                .into_iter()
                .find(|path| path.exists());
            let is_loaded = input_sources::fcitx5_knows_vkey();
            installed = is_loaded || conf.is_some();
            enabled = is_loaded && Fcitx5Group::current().is_some_and(|group| group.has_vkey());
            active_engine = fcitx5_active_engine();
            install_path = conf.unwrap_or_else(system_fcitx5_conf);
        }
        Framework::Ibus => {
            installed = is_ibus_engine_installed();
            enabled = installed && ibus_has_vkey_engine();
            active_engine = ibus_active_engine();
            install_path = PathBuf::from(IBUS_BIN);
        }
    }

    ImeStatus {
        installed,
        registered: enabled,
        enabled,
        selected: active_engine.as_deref() == Some("vkey"),
        outdated: framework == Framework::Ibus && installed && is_ime_outdated(app),
        conflicting_apps: Vec::new(),
        install_path: install_path.display().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        system_lang_vi: system_language_is_vi(),
        needs_kwin_setup: needs_kwin_setup(framework),
        platform: "linux".to_string(),
    }
}

fn restart_ibus() {
    for command in ["write-cache", "restart"] {
        let _ = Command::new("ibus").arg(command).status();
    }
}

/// Run a shell script as root after PolicyKit asked the user for the administrator password.
fn run_privileged(script: &str, args: &[&Path]) -> Result<(), ImeError> {
    let status = Command::new("pkexec")
        .args(["/bin/sh", "-c", script, "vkey"])
        .args(args)
        .status();
    match status {
        Ok(status) if status.success() => Ok(()),
        Ok(status) if status.code() == Some(126) => Err(ImeErrorCode::Cancelled.into()),
        _ => Err(ImeErrorCode::NoAdminRights.into()),
    }
}

pub fn install_ime(app: &tauri::AppHandle) -> Result<ImeStatus, ImeError> {
    if framework() == Framework::Fcitx5 {
        return enable_in_fcitx5(app);
    }
    if Command::new("ibus").arg("version").output().is_err() {
        return Err(ImeErrorCode::IbusMissing.into());
    }
    let source = find_source_ibus_bin(app).ok_or(ImeErrorCode::EngineMissing)?;

    if source != Path::new(IBUS_BIN) {
        let stage = home_dir().join(format!(".cache/vkey/install-{}", std::process::id()));
        let result = stage_and_install(&source, &stage);
        let _ = std::fs::remove_dir_all(&stage);
        result?;
    }

    restart_ibus();
    // The daemon restarts in the background.
    let found = (0..15).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(200));
        ibus_has_vkey_engine()
    });
    if !found {
        return Err(ImeErrorCode::LogoutRequired.into());
    }
    Ok(query_ime_status(app))
}

/// The addon itself comes with the VKey package, built for the distribution's Fcitx5.
fn enable_in_fcitx5(app: &tauri::AppHandle) -> Result<ImeStatus, ImeError> {
    if input_sources::fcitx5_knows_vkey() {
        if let Some(group) = Fcitx5Group::current() {
            group.add_vkey();
        }
        return Ok(query_ime_status(app));
    }
    Err(if query_ime_status(app).installed {
        // Fcitx5 looks for new addons only when it starts.
        ImeErrorCode::LogoutRequired
    } else {
        ImeErrorCode::Fcitx5Running
    }
    .into())
}

fn stage_and_install(source: &Path, stage: &Path) -> Result<(), ImeError> {
    let (xml, icon) = (stage.join("vkey.xml"), stage.join("vkey.png"));
    let component = COMPONENT_XML_TEMPLATE
        .replace("@VKEY_IBUS_EXEC@", IBUS_BIN)
        .replace("@VKEY_VERSION@", env!("CARGO_PKG_VERSION"));
    std::fs::create_dir_all(stage)
        .and_then(|()| std::fs::write(&xml, component))
        .and_then(|()| std::fs::write(&icon, ICON_PNG))
        .map_err(|e| format!("Could not prepare the installation: {e}"))?;
    run_privileged(
        "set -e; install -Dm755 \"$1\" \"$2\"; install -Dm644 \"$3\" \"$4\"; \
         install -Dm644 \"$5\" \"$6\"",
        &[
            source,
            Path::new(IBUS_BIN),
            &xml,
            Path::new(IBUS_XML),
            &icon,
            Path::new(ICON),
        ],
    )
}

pub fn select_ime(app: &tauri::AppHandle) -> Result<ImeStatus, ImeError> {
    match framework() {
        Framework::Fcitx5 => {
            // Fcitx5 ignores a request for an input method outside the current group.
            if let Some(group) = Fcitx5Group::current() {
                group.add_vkey();
            }
            input_sources::switch_fcitx5_to_vkey();
        }
        Framework::Ibus => {
            // `ibus engine` lasts until logout; the desktop's list of input sources makes it stay.
            input_sources::add_to_desktop();
            let _ = Command::new("ibus").args(["engine", "vkey"]).status();
        }
    }
    Ok(query_ime_status(app))
}

pub fn quit_conflicting_imes(app: &tauri::AppHandle) -> ImeStatus {
    query_ime_status(app)
}

/// True if a package manager owns the installed files and therefore has to remove them.
fn is_packaged() -> bool {
    [("dpkg", "-S"), ("rpm", "-qf"), ("pacman", "-Qo")]
        .iter()
        .any(|(tool, flag)| {
            Command::new(tool)
                .args([flag, IBUS_XML])
                .output()
                .is_ok_and(|out| out.status.success())
        })
}

pub fn uninstall_ime(app: &tauri::AppHandle) -> Result<ImeStatus, ImeError> {
    if is_packaged() {
        return Err(ImeErrorCode::Packaged.into());
    }
    let is_engine_installed = Path::new(IBUS_XML).exists() || Path::new(IBUS_BIN).exists();
    if is_engine_installed {
        run_privileged(
            "rm -f \"$@\"",
            &[Path::new(IBUS_XML), Path::new(IBUS_BIN), Path::new(ICON)],
        )?;
    }
    // Only now: a declined administrator prompt must leave everything as it was.
    input_sources::remove_from_desktop();
    if fcitx5_active_engine().is_some()
        && let Some(group) = Fcitx5Group::current()
    {
        group.remove_vkey();
    }
    if is_engine_installed {
        restart_ibus();
    }
    Ok(query_ime_status(app))
}

pub fn open_input_sources_settings() {
    let start = |program: &str, args: &[&str]| Command::new(program).args(args).spawn().is_ok();
    let framework = framework();
    if needs_kwin_setup(framework) && start("systemsettings", &["kcm_virtualkeyboard"]) {
        return;
    }
    match framework {
        Framework::Fcitx5 => start("fcitx5-configtool", &[]),
        Framework::Ibus if is_plasma_wayland() => start("ibus-setup", &[]),
        Framework::Ibus => start("gnome-control-center", &["keyboard"]) || start("ibus-setup", &[]),
    };
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map_err(|e| format!("Failed to open URL via xdg-open: {e}"))?;
    Ok(())
}

/// The program started by a desktop entry's `Exec` line, seen through `env` and Flatpak.
fn exec_program(exec: &str) -> Option<&str> {
    let mut words = exec
        .split_whitespace()
        .map(|word| word.trim_matches('"'))
        .skip_while(|word| *word == "env" || word.contains('='));
    let program = Path::new(words.next()?).file_name()?.to_str()?;
    if program == "flatpak" {
        return words.find_map(|word| word.strip_prefix("--command="));
    }
    Some(program)
}

/// `(program, name)` of a visible application launcher.
fn parse_desktop_entry(content: &str) -> Option<(String, String)> {
    let main = content.split("\n[").next()?;
    let field = |key: &str| {
        main.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
    };
    if field("Type") != Some("Application")
        || field("NoDisplay") == Some("true")
        || field("Hidden") == Some("true")
    {
        return None;
    }
    let program = exec_program(field("Exec")?)?;
    Some((program.to_string(), field("Name")?.to_string()))
}

fn installed_applications() -> HashMap<String, String> {
    let data_dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    std::iter::once(home_dir().join(".local/share"))
        .chain(std::env::split_paths(&data_dirs))
        .filter_map(|dir| std::fs::read_dir(dir.join("applications")).ok())
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "desktop"))
        .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
        .filter_map(|content| parse_desktop_entry(&content))
        .collect()
}

/// The user's running applications that have a launcher, identified by program name, which is how
/// IBus and Fcitx5 identify them. Background services never appear.
pub fn list_running_apps() -> Vec<RunningApp> {
    let Ok(processes) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let applications = installed_applications();
    let own_uid = std::fs::metadata("/proc/self").map(|m| m.uid()).ok();

    let mut running = BTreeMap::new();
    for process in processes.flatten() {
        let path = process.path();
        if std::fs::metadata(&path).map(|m| m.uid()).ok() != own_uid {
            continue;
        }
        let Ok(cmdline) = std::fs::read(path.join("cmdline")) else {
            continue;
        };
        // Scripts run as `python3 /usr/bin/app`, so look at the first two arguments.
        for arg in String::from_utf8_lossy(&cmdline).split('\0').take(2) {
            if let Some(program) = Path::new(arg).file_name().and_then(|p| p.to_str())
                && let Some(name) = applications.get(program)
            {
                running.insert(name.clone(), program.to_string());
                break;
            }
        }
    }
    running
        .into_iter()
        .map(|(name, bundle_id)| RunningApp { bundle_id, name })
        .collect()
}

pub fn curl_binary() -> &'static str {
    "curl"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plasma_is_ready_when_kwin_starts_the_running_framework() {
        assert!(has_desktop("ubuntu:GNOME", "gnome"));
        assert!(!has_desktop("KDE", "GNOME"));
        for (kwinrc, wanted) in [
            ("", None),
            ("[Other]\nInputMethod=x\n[Wayland]\nEnabled=true\n", None),
            ("[Wayland]\n[Other]\nInputMethod=x\n", None),
            ("[Wayland]\nInputMethod=\n", Some("")),
            (
                "[A]\nb=c\n\n[Wayland]\nInputMethod[$e]=x.desktop\n",
                Some("x.desktop"),
            ),
        ] {
            assert_eq!(kwin_input_method(kwinrc), wanted, "{kwinrc:?}");
        }
        let fcitx5 = "/usr/share/applications/org.fcitx.Fcitx5.desktop";
        let ibus = "/usr/share/applications/org.freedesktop.IBus.Panel.Wayland.Gtk3.desktop";
        assert!(kwin_starts(fcitx5, Framework::Fcitx5) && kwin_starts(ibus, Framework::Ibus));
        assert!(!kwin_starts(fcitx5, Framework::Ibus) && !kwin_starts("", Framework::Fcitx5));
    }

    #[test]
    fn desktop_entries_yield_the_program_name() {
        for (exec, program) in [
            ("firefox %u", Some("firefox")),
            ("/usr/bin/gnome-text-editor %U", Some("gnome-text-editor")),
            ("env BAMF=1 /snap/bin/code %F", Some("code")),
            (
                "/usr/bin/flatpak run --branch=stable --command=gedit org.gnome.gedit",
                Some("gedit"),
            ),
            ("", None),
        ] {
            assert_eq!(exec_program(exec), program);
        }
        let hidden = "[Desktop Entry]\nType=Application\nName=X\nExec=x\nNoDisplay=true\n";
        assert!(parse_desktop_entry(hidden).is_none());
        assert_eq!(
            parse_desktop_entry(
                "[Desktop Entry]\nType=Application\nName=Text Editor\nExec=gedit %U\n\
                 [Desktop Action new]\nName=New Window\n",
            ),
            Some(("gedit".into(), "Text Editor".into()))
        );
    }
}
