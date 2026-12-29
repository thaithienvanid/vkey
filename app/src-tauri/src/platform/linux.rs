mod input_sources;

use input_sources::Fcitx5Group;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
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

/// Arguments: a digest, a source, a destination and a mode for each file. The sources belong to the
/// user, so another program can change them while the password prompt is open. The digests are part
/// of the approved command and are compared with copies that only root can change.
const INSTALL_SCRIPT: &str = r#"set -eu
umask 022
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
check() {
    n=0
    while [ $# -gt 0 ]; do
        n=$((n + 1))
        cp -- "$2" "$tmp/$n"
        echo "$1  $tmp/$n" | sha256sum --check --status
        shift 4
    done
}
check "$@"
n=0
while [ $# -gt 0 ]; do
    n=$((n + 1))
    install -Dm"$4" "$tmp/$n" "$3"
    shift 4
done
"#;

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
    if let Ok(exe) = std::env::current_exe()
        && let Some(sibling) = exe.parent().map(|dir| dir.join("vkey-ibus"))
        && sibling.exists()
    {
        return Some(sibling);
    }
    super::workspace_build("vkey-ibus")
        .or_else(|| Some(PathBuf::from(IBUS_BIN)).filter(|p| p.exists()))
}

fn is_ime_outdated(app: &tauri::AppHandle) -> bool {
    find_source_ibus_bin(app)
        .is_some_and(|source| super::files_differ(&source, Path::new(IBUS_BIN)))
}

/// Replacing the system files needs the administrator password, so an outdated engine is only
/// reported in the status; the user starts the upgrade.
pub fn auto_upgrade_ime_if_needed(_app: &tauri::AppHandle) {}

fn component_xml() -> String {
    COMPONENT_XML_TEMPLATE
        .replace("@VKEY_IBUS_EXEC@", IBUS_BIN)
        .replace("@VKEY_VERSION@", env!("CARGO_PKG_VERSION"))
}

/// Whether the engine and its description are already in place, so that nothing needs the password.
fn is_up_to_date(source: &Path) -> bool {
    let has_same = |path: &str, wanted: &[u8]| std::fs::read(path).is_ok_and(|old| old == wanted);
    source == Path::new(IBUS_BIN)
        || (has_same(IBUS_XML, component_xml().as_bytes())
            && std::fs::read(source).is_ok_and(|engine| has_same(IBUS_BIN, &engine)))
}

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
fn run_privileged<S: AsRef<OsStr>>(script: &str, args: &[S]) -> Result<(), ImeError> {
    let status = Command::new("pkexec")
        .args(["/bin/sh", "-c", script, "vkey"])
        .args(args)
        .status();
    match status {
        Ok(status) if status.success() => Ok(()),
        Ok(status) if status.code() == Some(126) => Err(ImeErrorCode::Cancelled.into()),
        // 127: not authorised, or no way to ask. Everything else comes from the script.
        Ok(status) if status.code() != Some(127) => {
            Err(format!("The files could not be changed ({status})").into())
        }
        _ => Err(ImeErrorCode::NoAdminRights.into()),
    }
}

/// The SHA-256 digest of `content`, from the tool that the installation script compares it with.
fn sha256(content: &[u8]) -> std::io::Result<String> {
    use std::io::Write;
    let mut tool = Command::new("sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    tool.stdin.take().expect("piped").write_all(content)?;
    let out = tool.wait_with_output()?;
    let text = String::from_utf8_lossy(&out.stdout);
    match text.split_whitespace().next() {
        Some(digest) if out.status.success() && digest.len() == 64 => Ok(digest.to_string()),
        _ => Err(std::io::Error::other("sha256sum gave no digest")),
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

    if !is_up_to_date(&source) {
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

/// The arguments of [`INSTALL_SCRIPT`]: the engine as it is now, its description and its icon.
fn install_arguments(source: &Path, stage: &Path) -> std::io::Result<Vec<OsString>> {
    use std::os::unix::fs::DirBuilderExt;
    let (engine, xml, icon) = (
        stage.join("vkey-ibus"),
        stage.join("vkey.xml"),
        stage.join("vkey.png"),
    );
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(stage)?;
    let mut args = Vec::new();
    for (content, staged, target, mode) in [
        (std::fs::read(source)?, engine, IBUS_BIN, "755"),
        (component_xml().into_bytes(), xml, IBUS_XML, "644"),
        (ICON_PNG.to_vec(), icon, ICON, "644"),
    ] {
        // Of what was read, not of the file, which is no longer ours alone once it is written.
        let digest = sha256(&content)?;
        std::fs::write(&staged, content)?;
        args.extend([digest.into(), staged.into(), target.into(), mode.into()]);
    }
    Ok(args)
}

fn stage_and_install(source: &Path, stage: &Path) -> Result<(), ImeError> {
    let args = install_arguments(source, stage)
        .map_err(|e| format!("Could not prepare the installation: {e}"))?;
    run_privileged(INSTALL_SCRIPT, &args)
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
        run_privileged("rm -f \"$@\"", &[IBUS_XML, IBUS_BIN, ICON])?;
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

pub fn open_folder(dir: &Path) -> Result<(), String> {
    Command::new("xdg-open")
        .arg(dir)
        .spawn()
        .map_err(|e| format!("Failed to open {} via xdg-open: {e}", dir.display()))?;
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

/// `program -> name` for the launchers in `data_dirs`. The first folder that has a file of some
/// name hides that file in all others, also to remove a launcher.
fn applications_in(data_dirs: impl Iterator<Item = PathBuf>) -> HashMap<String, String> {
    let mut seen = HashSet::new();
    let mut applications = HashMap::new();
    for dir in data_dirs {
        let Ok(entries) = std::fs::read_dir(dir.join("applications")) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.path().extension().is_none_or(|ext| ext != "desktop")
                || !seen.insert(entry.file_name())
            {
                continue;
            }
            if let Ok(content) = std::fs::read_to_string(entry.path())
                && let Some((program, name)) = parse_desktop_entry(&content)
            {
                applications.entry(program).or_insert(name);
            }
        }
    }
    applications
}

fn installed_applications() -> HashMap<String, String> {
    let data_dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let own = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .unwrap_or_else(|| home_dir().join(".local/share"));
    applications_in(std::iter::once(own).chain(std::env::split_paths(&data_dirs)))
}

/// The user's running applications that have a launcher, identified by program name, which is how
/// IBus and Fcitx5 identify them. Background services never appear.
pub fn list_running_apps() -> Vec<RunningApp> {
    let Ok(processes) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let applications = installed_applications();
    let own_uid = std::fs::metadata("/proc/self").map(|m| m.uid()).ok();

    // By name for the reader, and by program too, because two can have the same name.
    let mut running = BTreeSet::new();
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
                running.insert((name.clone(), program.to_string()));
                break;
            }
        }
    }
    running
        .into_iter()
        .map(|(name, bundle_id)| RunningApp { bundle_id, name })
        .collect()
}

pub fn curl_binary() -> PathBuf {
    // `PATH` last, for distributions such as NixOS that keep it elsewhere.
    Some(PathBuf::from("/usr/bin/curl"))
        .filter(|path| path.exists())
        .unwrap_or_else(|| "curl".into())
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

    #[test]
    fn files_changed_during_the_prompt_are_not_installed() {
        let root = std::env::temp_dir().join(format!("vkey install' {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (stage, target) = (root.join("stage"), root.join("target"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("engine"), "good").unwrap();
        let mut args = install_arguments(&root.join("engine"), &stage).unwrap();
        assert_eq!(args.len(), 12);
        assert_eq!(std::fs::metadata(&stage).unwrap().mode() & 0o777, 0o700);
        for (n, name) in [(2, "bin/engine"), (6, "vkey.xml"), (10, "vkey.png")] {
            args[n] = target.join(name).into();
        }
        let install = || {
            Command::new("/bin/sh")
                .args(["-c", INSTALL_SCRIPT, "vkey"])
                .args(&args)
                .status()
                .unwrap()
                .success()
        };
        for staged in ["vkey-ibus", "vkey.xml", "vkey.png"] {
            let staged = stage.join(staged);
            let good = std::fs::read(&staged).unwrap();
            std::fs::write(&staged, "evil").unwrap();
            assert!(!install(), "{staged:?}");
            assert!(
                !target.exists(),
                "all files are checked before the first is installed"
            );
            std::fs::write(&staged, good).unwrap();
        }
        assert!(install());
        let engine = target.join("bin/engine");
        assert_eq!(std::fs::read_to_string(&engine).unwrap(), "good");
        assert_eq!(std::fs::metadata(&engine).unwrap().mode() & 0o777, 0o755);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_users_launcher_replaces_the_one_of_the_system() {
        let root = std::env::temp_dir().join(format!("vkey-launchers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write = |dir: &str, file: &str, text: &str| {
            let dir = root.join(dir).join("applications");
            std::fs::create_dir_all(&dir).unwrap();
            let text = format!("[Desktop Entry]\nType=Application\n{text}");
            std::fs::write(dir.join(file), text).unwrap();
        };
        write("own", "a.desktop", "Name=Mine\nExec=a\n");
        write("system", "a.desktop", "Name=Theirs\nExec=a\n");
        write("own", "b.desktop", "Name=B\nExec=b\nHidden=true\n");
        write("system", "b.desktop", "Name=B\nExec=b\n");
        write("system", "c.desktop", "Name=C\nExec=c\n");
        let found = applications_in(["own", "system"].map(|dir| root.join(dir)).into_iter());
        let wanted = [("a", "Mine"), ("c", "C")].map(|(p, n)| (p.into(), n.into()));
        assert_eq!(found, HashMap::from(wanted));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
