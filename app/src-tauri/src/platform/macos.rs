use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Manager;
use vkey_config::{ImeStatus, RunningApp};

use crate::{ImeError, ImeErrorCode};

const SYSTEM_INPUT_METHODS_DIR: &str = "/Library/Input Methods";
const SYSTEM_IME_PATH: &str = "/Library/Input Methods/vkey-ime.app";
const INSTALL_SCRIPT: &str = include_str!("install_ime.sh");
const IME_BUNDLE_ID: &str = "dev.vkey.inputmethod.vkey";
const KEYBOARD_SETTINGS_ID: &str = "com.apple.Keyboard-Settings.extension";
const LSREGISTER_BIN: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

/// Set once the lists kept by System Settings and the switcher were refreshed by this app.
static LISTS_ARE_FRESH: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn vkey_tis_register(app_path: *const c_char) -> c_int;
    fn vkey_tis_enable();
    fn vkey_tis_select_vi() -> c_int;
    fn vkey_tis_select(source_id: *const c_char) -> c_int;
    fn vkey_tis_select_ascii();
    fn vkey_tis_current_source() -> *mut c_char;
    fn vkey_tis_disable_all();
    fn vkey_tis_query_status(
        out_registered: *mut c_int,
        out_enabled: *mut c_int,
        out_selected: *mut c_int,
    );
    fn vkey_list_conflicting_apps_json() -> *mut c_char;
    fn vkey_quit_conflicting_apps() -> c_int;
    fn vkey_list_running_apps_json() -> *mut c_char;
    fn vkey_open_input_sources_settings();
    fn vkey_open_url(url_str: *const c_char);
    fn vkey_system_language_is_vi() -> c_int;
    fn vkey_tis_free_string(ptr: *mut c_char);
}

fn dirs_home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn ime_install_path() -> PathBuf {
    PathBuf::from(SYSTEM_IME_PATH)
}

fn legacy_user_ime_paths() -> [PathBuf; 2] {
    let user_dir = dirs_home().join("Library").join("Input Methods");
    [user_dir.join("vkey-ime.app"), user_dir.join("vkey.app")]
}

fn find_source_ime_bundle(app: &tauri::AppHandle) -> Option<PathBuf> {
    // 1. Embedded inside VKey.app's Contents/Resources/vkey-ime.app
    if let Ok(res_dir) = app.path().resource_dir() {
        let embedded = res_dir.join("vkey-ime.app");
        if embedded.exists() {
            return Some(embedded);
        }
    }
    // 2. Development builds only: what is found here is run as root.
    super::workspace_build("vkey-ime.app")
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let dst_path = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &dst_path)?;
        } else {
            std::fs::copy(entry.path(), dst_path)?;
        }
    }
    Ok(())
}

fn shell_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn applescript_escape(s: &str) -> String {
    // A line break inside a literal may arrive as a carriage return, so spell it out.
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

fn run_privileged_shell_script(script: &str) -> Result<(), ImeError> {
    let as_cmd = format!(
        "do shell script \"{}\" with administrator privileges",
        applescript_escape(script)
    );
    let output = Command::new("/usr/bin/osascript")
        .args(["-e", &as_cmd])
        .output()
        .map_err(|e| format!("Failed to invoke osascript: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        // AppleScript reports a dismissed password dialog as error -128.
        if stderr.is_empty() || stderr.contains("(-128)") {
            Err(ImeErrorCode::Cancelled.into())
        } else {
            Err(stderr.into())
        }
    }
}

/// Create a fresh directory only the current user can enter. The bundle staged here is copied
/// into place as root, so its path must not be one another user could prepare in advance.
fn private_stage_dir() -> std::io::Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let mut last_err = None;
    for attempt in 0..16u32 {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "vkey-stage-{}-{nanos:x}-{attempt}",
            std::process::id()
        ));
        // `create` (not `create_dir_all`) fails if anything already exists at this path.
        match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::other("no temporary directory")))
}

/// Whether the engine can be installed or updated without an administrator. An installed bundle
/// can belong to root even where its folder is writable.
fn is_install_path_writable() -> bool {
    let is_writable = |dir: &Path| {
        let probe = dir.join(format!(".vkey-probe-{}", std::process::id()));
        let created = std::fs::File::create(&probe).is_ok();
        let _ = std::fs::remove_file(&probe);
        created
    };
    let program_dir = ime_install_path().join("Contents/MacOS");
    is_writable(Path::new(SYSTEM_INPUT_METHODS_DIR))
        && (!program_dir.exists() || is_writable(&program_dir))
}

fn is_ime_outdated(app: &tauri::AppHandle) -> bool {
    let dst = ime_install_path();
    if !dst.exists() {
        // Legacy user-home install exists without system install: flag for migration.
        return legacy_user_ime_paths().iter().any(|p| p.exists());
    }
    let Some(src) = find_source_ime_bundle(app) else {
        return false;
    };
    super::files_differ(
        &src.join("Contents/MacOS/vkey-ime"),
        &dst.join("Contents/MacOS/vkey-ime"),
    ) || super::files_differ(
        &src.join("Contents/Info.plist"),
        &dst.join("Contents/Info.plist"),
    )
}

pub fn auto_upgrade_ime_if_needed(app: &tauri::AppHandle) {
    // Only auto-upgrade silently when `/Library/Input Methods` is already writable without
    // prompting for an admin password; otherwise the UI's "Update Engine" banner lets the user
    // authorize the upgrade intentionally.
    if is_ime_outdated(app) && is_install_path_writable() {
        // Only the files: enabling or selecting VKey is for the user to ask for.
        let was_selected = tis_status().selected;
        let previous = current_source();
        if copy_and_register(app).is_ok() && was_selected {
            let _ = select_if_engine_starts(previous);
        }
    } else if ime_install_path().exists() && !tis_status().registered {
        // Installed by Homebrew or an administrator, who cannot register it for this user.
        // Registering asks nothing; it only makes VKey appear in System Settings.
        let _ = register_ime();
    }
}

struct TisStatus {
    registered: bool,
    enabled: bool,
    selected: bool,
}

fn tis_status() -> TisStatus {
    let (mut registered, mut enabled, mut selected) = (0, 0, 0);
    unsafe { vkey_tis_query_status(&mut registered, &mut enabled, &mut selected) };
    TisStatus {
        registered: registered != 0,
        enabled: enabled != 0,
        selected: selected != 0,
    }
}

/// The list of input sources changes some time after a call that changes it. Wait at most two
/// seconds, off the main thread, which has to receive the news.
fn wait_for_status(done: impl Fn(&TisStatus) -> bool) -> bool {
    for _ in 0..20 {
        if done(&tis_status()) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    done(&tis_status())
}

/// Make the installed bundle known to macOS for this user. This shows nothing and asks nothing.
fn register_ime() -> Result<(), ImeError> {
    let dst = ime_install_path();
    let path = CString::new(dst.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
    let mut status = 0;
    for _ in 0..3 {
        let _ = Command::new(LSREGISTER_BIN).arg("-f").arg(&dst).status();
        status = unsafe { vkey_tis_register(path.as_ptr()) };
        if status == 0 && wait_for_status(|s| s.registered) {
            return Ok(());
        }
    }
    Err(ImeError {
        code: ImeErrorCode::LogoutRequired,
        detail: format!("TISRegisterInputSource returned {status}; VKey is not in the list"),
    })
}

/// The process IDs of this user's engine; another user may be logged in as well.
fn engine_pids() -> Vec<String> {
    let Ok(home) = std::fs::metadata(dirs_home()) else {
        return Vec::new();
    };
    Command::new("/usr/bin/pgrep")
        .args(["-x", "-U", &home.uid().to_string(), "vkey-ime"])
        .output()
        .map(|out| {
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// Stop the engine and wait until it is gone. macOS starts it again when it is needed. Leave
/// `imklaunchagent` alone: it connects apps to input methods, and without it no open app receives
/// keys from VKey before the next login.
fn stop_engine() {
    let old = engine_pids();
    let _ = Command::new("/usr/bin/killall").arg("vkey-ime").status();
    for _ in 0..20 {
        if !engine_pids().iter().any(|pid| old.contains(pid)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

fn current_source() -> Option<CString> {
    unsafe {
        let ptr = vkey_tis_current_source();
        (!ptr.is_null()).then(|| {
            let id = CStr::from_ptr(ptr).to_owned();
            vkey_tis_free_string(ptr);
            id
        })
    }
}

/// Select VKey, which makes macOS start the engine. After a removal in the same login session macOS
/// can refuse to start the new copy. No app would receive any key then, so go back to `previous`, or
/// to a plain keyboard if that was VKey.
fn select_if_engine_starts(previous: Option<CString>) -> Result<(), ImeError> {
    if unsafe { vkey_tis_select_vi() } == 0 {
        return Err("macOS did not select VKey".to_string().into());
    }
    for _ in 0..100 {
        if !engine_pids().is_empty() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let is_other = |id: &CString| !id.to_bytes().starts_with(IME_BUNDLE_ID.as_bytes());
    let went_back = previous
        .filter(is_other)
        .is_some_and(|id| unsafe { vkey_tis_select(id.as_ptr()) } != 0);
    if !went_back {
        unsafe { vkey_tis_select_ascii() };
    }
    Err(ImeError {
        code: ImeErrorCode::LogoutRequired,
        detail: "macOS did not start vkey-ime".to_string(),
    })
}

fn pkill(args: &[&str]) {
    let _ = Command::new("/usr/bin/pkill").args(args).status();
}

fn is_system_settings_running() -> bool {
    Command::new("/usr/bin/pgrep")
        .args(["-x", "System Settings"])
        .output()
        .is_ok_and(|out| out.status.success())
}

/// Make System Settings and the switcher show a newly registered input method now rather than
/// after the next login. Each reads the list of input sources once and keeps it; the one of the
/// "Add" dialog is also cached in files that macOS writes only at login.
///
/// System Settings has to be closed for that, which loses nothing. Never do it unasked.
fn refresh_input_source_lists() {
    if is_system_settings_running() {
        pkill(&["-x", "System Settings"]);
        // Opening it again while it is still closing would do nothing.
        for _ in 0..20 {
            if !is_system_settings_running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    pkill(&[
        "-f",
        r"/KeyboardSettings\.appex/Contents/MacOS/KeyboardSettings",
    ]);
    if let Ok(out) = Command::new("/usr/bin/getconf")
        .arg("DARWIN_USER_CACHE_DIR")
        .output()
    {
        let caches = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        if caches.is_absolute()
            && let Ok(entries) = std::fs::read_dir(caches.join(KEYBOARD_SETTINGS_ID))
        {
            for entry in entries.flatten() {
                if entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("com.apple.IntlDataCache.le")
                {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
    // Both ignore a polite request; macOS starts them again when they are needed.
    pkill(&["-KILL", "-x", "TextInputSwitcher"]);
    pkill(&["-KILL", "-x", "CursorUIViewService"]);
    LISTS_ARE_FRESH.store(true, Ordering::Relaxed);
}

/// Copy the bundle into place, with an administrator prompt unless the folder is writable.
fn copy_ime(src: &Path) -> Result<(), ImeError> {
    // A clean, quarantine-free copy that no other user can change before it is installed.
    let stage_dir = private_stage_dir().map_err(|e| e.to_string())?;
    let stage = stage_dir.join("vkey-ime.app");
    let copied = copy_dir_recursive(src, &stage)
        .map_err(|e| ImeError::from(e.to_string()))
        .and_then(|()| digest_of(&stage))
        .and_then(|digest| {
            let command = format!(
                "/bin/sh -c {} install_ime {} {} {digest}",
                shell_single_quote(INSTALL_SCRIPT),
                shell_single_quote(&stage.to_string_lossy()),
                shell_single_quote(SYSTEM_IME_PATH),
            );
            if is_install_path_writable() {
                run_shell_script(&command)
            } else {
                run_privileged_shell_script(&command)
            }
        });
    let _ = std::fs::remove_dir_all(&stage_dir);
    copied
}

/// What the approved command must find in `stage`, which the user's other programs can change.
fn digest_of(stage: &Path) -> Result<String, ImeError> {
    let output = Command::new("/bin/sh")
        .args(["-c", INSTALL_SCRIPT, "install_ime", "--digest"])
        .arg(stage)
        .output()
        .map_err(|e| e.to_string())?;
    let digest = String::from_utf8_lossy(&output.stdout).trim().to_string();
    // The script checks nothing if it is given no digest.
    if digest.len() == 64 {
        Ok(digest)
    } else {
        Err("Could not read the files to install".to_string().into())
    }
}

fn run_shell_script(script: &str) -> Result<(), ImeError> {
    let output = Command::new("/bin/sh")
        .args(["-c", script])
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr)
            .trim()
            .to_string()
            .into())
    }
}

pub fn query_ime_status(app: &tauri::AppHandle) -> ImeStatus {
    let dst = ime_install_path();
    let installed = dst.exists();
    let outdated = is_ime_outdated(app);
    let tis = tis_status();
    let conflicting_apps: Vec<String> = unsafe {
        let ptr = vkey_list_conflicting_apps_json();
        if ptr.is_null() {
            Vec::new()
        } else {
            let json = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            vkey_tis_free_string(ptr);
            serde_json::from_str(&json).unwrap_or_default()
        }
    };
    let system_lang_vi = unsafe { vkey_system_language_is_vi() != 0 };

    ImeStatus {
        installed,
        registered: tis.registered,
        enabled: tis.enabled,
        selected: tis.selected,
        outdated,
        conflicting_apps,
        install_path: dst.display().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        system_lang_vi,
        needs_kwin_setup: false,
        platform: "macos".to_string(),
    }
}

/// Copy the engine if it is absent or old, and make it known to macOS. The running engine keeps
/// working until the new copy is complete, so a cancelled password prompt or a failed copy leaves
/// the user able to keep typing.
fn copy_and_register(app: &tauri::AppHandle) -> Result<(), ImeError> {
    // Checked first, so that trying again after a login does not ask for the password again.
    if !ime_install_path().exists() || is_ime_outdated(app) {
        let src = find_source_ime_bundle(app).ok_or(ImeErrorCode::EngineMissing)?;
        copy_ime(&src)?;
        // Stale copies in the home folder have the same bundle ID, so macOS could load them.
        for legacy in legacy_user_ime_paths() {
            if legacy.exists() {
                let _ = std::fs::remove_dir_all(&legacy);
            }
        }
    }
    let registered = register_ime();
    // Only now: started earlier, the engine could come from the old registration.
    stop_engine();
    registered
}

/// Install or repair: copy what is missing, restart the engine, and ask macOS to enable it. Whether
/// macOS did is in the returned status; it may leave that to the user. VKey is selected if it was
/// before or has just been enabled.
pub fn install_ime(app: &tauri::AppHandle) -> Result<ImeStatus, ImeError> {
    let before = tis_status();
    let previous = current_source();
    let registered = copy_and_register(app);
    if let Err(e) = &registered
        && !matches!(e.code, ImeErrorCode::LogoutRequired)
    {
        return Err(e.clone());
    }
    if before.enabled {
        registered?;
        if before.selected {
            select_if_engine_starts(previous)?;
        }
        return Ok(query_ime_status(app));
    }

    // Before enabling, because macOS may answer that by opening System Settings.
    refresh_input_source_lists();
    registered?;
    unsafe { vkey_tis_enable() };
    if wait_for_status(|s| s.enabled) {
        select_if_engine_starts(previous)?;
    }
    Ok(query_ime_status(app))
}

pub fn select_ime(app: &tauri::AppHandle) -> Result<ImeStatus, ImeError> {
    select_if_engine_starts(current_source())?;
    Ok(query_ime_status(app))
}

pub fn quit_conflicting_imes(app: &tauri::AppHandle) -> ImeStatus {
    unsafe {
        vkey_quit_conflicting_apps();
    }
    std::thread::sleep(std::time::Duration::from_millis(350));
    query_ime_status(app)
}

pub fn uninstall_ime(app: &tauri::AppHandle) -> Result<ImeStatus, ImeError> {
    let legacy_sys = Path::new("/Library/Input Methods/vkey.app");
    if ime_install_path().exists() || legacy_sys.exists() {
        let command = format!(
            "/bin/rm -rf {} {}",
            shell_single_quote(SYSTEM_IME_PATH),
            shell_single_quote(&legacy_sys.to_string_lossy()),
        );
        // A dismissed prompt ends here and must leave everything as it was: macOS might not let
        // VKey add itself to the input menu again.
        // An older bundle can belong to root although the folder does not.
        if !is_install_path_writable() || run_shell_script(&command).is_err() {
            run_privileged_shell_script(&command)?;
        }
    }
    unsafe {
        vkey_tis_disable_all();
    }
    stop_engine();
    for legacy in legacy_user_ime_paths() {
        if legacy.exists() {
            let _ = std::fs::remove_dir_all(&legacy);
        }
    }

    Ok(query_ime_status(app))
}

pub fn open_input_sources_settings() {
    // Once only, or a second click would close the dialog in which VKey is being added.
    if !LISTS_ARE_FRESH.load(Ordering::Relaxed) && !tis_status().enabled {
        refresh_input_source_lists();
    }
    unsafe {
        vkey_open_input_sources_settings();
    }
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    let cstr = CString::new(url).map_err(|e| e.to_string())?;
    unsafe {
        vkey_open_url(cstr.as_ptr());
    }
    Ok(())
}

pub fn open_folder(dir: &Path) -> Result<(), String> {
    match Command::new("/usr/bin/open").arg(dir).status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("open: {status}")),
        Err(e) => Err(e.to_string()),
    }
}

pub fn list_running_apps() -> Vec<RunningApp> {
    unsafe {
        let ptr = vkey_list_running_apps_json();
        if ptr.is_null() {
            return Vec::new();
        }
        let json = CStr::from_ptr(ptr).to_string_lossy().into_owned();
        vkey_tis_free_string(ptr);
        serde_json::from_str(&json).unwrap_or_default()
    }
}

pub fn curl_binary() -> PathBuf {
    "/usr/bin/curl".into()
}
