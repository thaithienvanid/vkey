#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod platform;

use std::process::Command;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::Manager;
use tauri::window::Color;
use vkey_config::{
    ConfigIssue, ConfigSnapshot, ImeError, ImeErrorCode, ImeStatus, MdmPolicy, RunningApp,
    RuntimeState, UpdateStatus, store,
};
use vkey_methods::MethodSpec;

/// Serialises install/upgrade/uninstall with status queries, so the UI never reports a
/// half-replaced input method.
static IME_OPS: Mutex<()> = Mutex::new(());

fn ime_ops() -> MutexGuard<'static, ()> {
    IME_OPS.lock().unwrap_or_else(PoisonError::into_inner)
}

// Commands are `async` so disk, subprocess and network work never blocks the window. macOS TIS and
// AppKit calls hop back to the main thread inside the Objective-C bridge.

/// Load settings leniently: a malformed file falls back to defaults for that file only and is
/// reported through [`config_issues`].
#[tauri::command(async)]
fn get_config() -> ConfigSnapshot {
    store::load_snapshot_lenient(&store::config_dir()).0
}

#[tauri::command(async)]
fn config_issues() -> Vec<ConfigIssue> {
    let dir = store::config_dir();
    let mut issues = store::load_snapshot_lenient(&dir).1;
    issues.extend(store::read_custom_methods(&dir).1);
    issues
}

/// The organisation's policy, so the UI can show which settings are locked.
#[tauri::command(async)]
fn managed_policy() -> MdmPolicy {
    store::load_mdm_policy()
}

/// Save what was changed from `base`, the settings as the window last knew them, to `snapshot`.
/// Returns the settings now in force, with changes made elsewhere in the meantime.
#[tauri::command(async)]
fn set_config(base: ConfigSnapshot, snapshot: ConfigSnapshot) -> Result<ConfigSnapshot, String> {
    store::save_user_changes(&store::config_dir(), &base, &snapshot).map_err(|e| e.to_string())?;
    Ok(get_config())
}

#[tauri::command(async)]
fn clear_app_memory() -> Result<(), String> {
    let dir = store::config_dir();
    store::save_state(&dir, &RuntimeState::default()).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn ime_status(app: tauri::AppHandle) -> ImeStatus {
    let _guard = ime_ops();
    platform::query_ime_status(&app)
}

#[tauri::command(async)]
fn install_ime(app: tauri::AppHandle) -> Result<ImeStatus, ImeError> {
    let _guard = ime_ops();
    platform::install_ime(&app)
}

#[tauri::command(async)]
fn select_ime(app: tauri::AppHandle) -> Result<ImeStatus, ImeError> {
    let _guard = ime_ops();
    platform::select_ime(&app)
}

#[tauri::command(async)]
fn quit_conflicting_imes(app: tauri::AppHandle) -> ImeStatus {
    let _guard = ime_ops();
    platform::quit_conflicting_imes(&app)
}

#[tauri::command(async)]
fn uninstall_ime(app: tauri::AppHandle) -> Result<ImeStatus, ImeError> {
    let _guard = ime_ops();
    platform::uninstall_ime(&app)
}

#[tauri::command(async)]
fn open_input_sources_settings() {
    platform::open_input_sources_settings();
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let allowed = matches!(
        url.as_str(),
        vkey_config::DONATE_URL | vkey_config::REPO_URL | vkey_config::RELEASES_LATEST_URL
    );
    if !allowed {
        return Err("URL not allowed".into());
    }
    platform::open_external_url(&url)
}

/// Name and version of the operating system, for problem reports.
fn system_name() -> String {
    if cfg!(target_os = "macos") {
        let version = Command::new("/usr/bin/sw_vers")
            .arg("-productVersion")
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .unwrap_or_default();
        return format!("macOS {version}").trim_end().to_string();
    }
    if cfg!(target_os = "windows") {
        return "Windows".into();
    }
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let distribution = release
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .map_or("Linux", |name| name.trim_matches('"'));
    let desktop = ["XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE"]
        .map(|name| std::env::var(name).unwrap_or_default())
        .join(" ");
    format!("{distribution} {desktop}").trim_end().to_string()
}

/// Open the problem report form. The link is built here, so the window cannot choose it.
#[tauri::command(async)]
fn report_problem() -> Result<(), String> {
    let (snapshot, _) = store::load_snapshot_lenient(&store::config_dir());
    platform::open_external_url(&vkey_config::typing_issue_url(
        &snapshot,
        &system_name(),
        None,
    ))
}

/// Takes no path, so that the interface cannot open anything else.
#[tauri::command(async)]
fn open_settings_folder() -> Result<(), String> {
    let dir = store::config_dir();
    // Nothing has been saved yet on a new computer.
    store::ensure_private_dir(&dir).map_err(|e| e.to_string())?;
    platform::open_folder(&dir)
}

#[tauri::command(async)]
fn list_custom_methods() -> Vec<MethodSpec> {
    store::read_custom_methods(&store::config_dir()).0
}

#[tauri::command(async)]
fn list_running_apps() -> Vec<RunningApp> {
    platform::list_running_apps()
}

/// Whether `latest` is newer than `current`. A pre-release comes before its final version.
fn is_newer(latest: &str, current: &str) -> Result<bool, semver::Error> {
    Ok(semver::Version::parse(latest)? > semver::Version::parse(current)?)
}

/// `UpdateStatus::message` carries a stable code that the UI translates:
/// `managed_policy`, `opt_in_off`, `offline`, `refused`, `up_to_date` or `available`.
fn update_status(latest: Option<String>, code: &str) -> UpdateStatus {
    let current = env!("CARGO_PKG_VERSION").to_string();
    UpdateStatus {
        latest_version: latest.unwrap_or_else(|| current.clone()),
        current_version: current,
        up_to_date: code != "available",
        message: code.into(),
    }
}

/// HTTPS only, also after a redirect, and an answer no larger than such a one can be.
const UPDATE_CHECK_OPTIONS: &[&str] = &[
    "-fsSL",
    "--proto",
    "=https",
    "--proto-redir",
    "=https",
    "--tlsv1.2",
    "--max-redirs",
    "3",
    "--max-filesize",
    "1048576",
    "--max-time",
    "5",
    "-H",
    "Accept: application/vnd.github+json",
    "-H",
    "User-Agent: VKey",
];

#[tauri::command(async)]
fn check_update() -> Result<UpdateStatus, String> {
    if store::load_mdm_policy().disable_update_check {
        return Ok(update_status(None, "managed_policy"));
    }
    let (snap, _) = store::load_snapshot_lenient(&store::config_dir());
    if !snap.config.check_updates_opt_in {
        return Ok(update_status(None, "opt_in_off"));
    }

    let mut curl = Command::new(platform::curl_binary());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        curl.creation_flags(CREATE_NO_WINDOW);
    }
    let output = curl
        .args(UPDATE_CHECK_OPTIONS)
        .arg(vkey_config::RELEASES_API_URL)
        .output()
        .map_err(|e| format!("Failed to invoke curl: {e}"))?;

    if !output.status.success() {
        // 22: GitHub was reached and refused, for example after too many requests.
        let refused = output.status.code() == Some(22);
        let code = if refused { "refused" } else { "offline" };
        return Ok(update_status(None, code));
    }

    let json: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid GitHub API response: {e}"))?;
    let Some(tag) = json.get("tag_name").and_then(|v| v.as_str()) else {
        return Err("GitHub API response has no tag_name".into());
    };
    let latest = tag.trim().trim_start_matches('v').to_string();
    let newer = is_newer(&latest, env!("CARGO_PKG_VERSION"))
        .map_err(|e| format!("Unexpected version {latest:?}: {e}"))?;
    let code = if newer { "available" } else { "up_to_date" };
    Ok(update_status(Some(latest), code))
}

/// How long the interface may take to ask for the window before it is shown as it is.
const SHOW_WINDOW_AFTER: Duration = Duration::from_secs(3);

/// The window starts hidden, because it would be white until the interface has loaded.
#[tauri::command]
fn show_window(window: tauri::Window) {
    if !window.is_visible().unwrap_or(false) {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// `--bg-canvas` of the interface, for the moments before it draws.
fn background(theme: tauri::Theme) -> Color {
    match theme {
        tauri::Theme::Dark => Color(0x22, 0x22, 0x26, 0xff),
        _ => Color(0xff, 0xff, 0xff, 0xff),
    }
}

#[tauri::command]
fn close_window(window: tauri::Window) {
    let _ = window.close();
}

fn main() {
    let builder = tauri::Builder::default();
    // First, so that a second launch ends before it touches anything. Two windows would overwrite
    // each other's settings. macOS itself opens an app only once.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
    }));
    builder
        .setup(|app| {
            // Off the main thread: comparing and replacing the bundled IME must not delay the
            // window. `ime_status` waits for it through `IME_OPS`.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let _guard = ime_ops();
                platform::auto_upgrade_ime_if_needed(&handle);
            });
            if let Some(window) = app.get_webview_window("main") {
                let theme = window.theme().unwrap_or(tauri::Theme::Light);
                let _ = window.set_background_color(Some(background(theme)));
                // An interface that cannot load must not leave an invisible program behind.
                std::thread::spawn(move || {
                    std::thread::sleep(SHOW_WINDOW_AFTER);
                    show_window(window.as_ref().window());
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            config_issues,
            managed_policy,
            set_config,
            clear_app_memory,
            ime_status,
            install_ime,
            select_ime,
            quit_conflicting_imes,
            uninstall_ime,
            open_input_sources_settings,
            open_external_url,
            report_problem,
            open_settings_folder,
            list_custom_methods,
            list_running_apps,
            check_update,
            show_window,
            close_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running vkey Settings");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1 is curl's "unsupported protocol"; 2 would mean that it does not know an option.
    #[test]
    fn the_update_check_refuses_plain_http() {
        let Ok(out) = Command::new(platform::curl_binary())
            .args(UPDATE_CHECK_OPTIONS)
            .arg("http://127.0.0.1:9/")
            .output()
        else {
            return; // no curl here
        };
        assert_eq!(out.status.code(), Some(1), "{out:?}");
    }

    #[test]
    fn the_window_has_the_colours_of_the_interface() {
        let css = include_str!("../../ui/styles.css");
        let colours: Vec<_> = css
            .lines()
            .filter_map(|line| line.trim().strip_prefix("--bg-canvas: "))
            .collect();
        let hex = |theme| {
            let Color(r, g, b, _) = background(theme);
            format!("#{r:02x}{g:02x}{b:02x};")
        };
        assert_eq!(colours, [hex(tauri::Theme::Light), hex(tauri::Theme::Dark)]);
    }

    #[test]
    fn a_pre_release_is_older_than_its_final_version() {
        for (latest, current, newer) in [
            ("1.2.0", "1.2.0-rc.1", true),
            ("1.2.0", "1.2.0", false),
            ("1.10.0", "1.9.0", true),
            ("1.2.0-rc.1", "1.2.0", false),
        ] {
            assert_eq!(
                is_newer(latest, current).unwrap(),
                newer,
                "{latest} {current}"
            );
        }
        assert!(is_newer("latest", "1.2.0").is_err());
    }
}
