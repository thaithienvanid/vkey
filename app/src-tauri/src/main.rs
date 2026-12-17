//! vkey settings app: reads and writes the shared config files and installs
//! the platform input source. It is never in the typing path.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod apps;
mod ime;

use std::path::PathBuf;
use std::process::Command;

use vkey_config::{AppInfo, CONFIG_FILE, CONFIG_VERSION, Config, ImeStatus};

fn config_dir() -> Result<PathBuf, String> {
    vkey_config::config_dir()
        .ok_or_else(|| "Cannot find the settings folder (HOME is not set).".to_string())
}

#[tauri::command]
fn get_config() -> Result<Config, String> {
    vkey_config::load(&config_dir()?.join(CONFIG_FILE)).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_config(mut config: Config) -> Result<(), String> {
    config.version = CONFIG_VERSION;
    vkey_config::save(&config_dir()?.join(CONFIG_FILE), &config).map_err(|e| e.to_string())
}

/// Apps to pick from for per-app settings.
#[tauri::command]
fn list_apps() -> Vec<AppInfo> {
    config_dir().map(|d| apps::list(&d)).unwrap_or_default()
}

/// The window title follows the visible pane, as in macOS settings windows.
#[tauri::command]
fn set_title(window: tauri::WebviewWindow, title: String) -> Result<(), String> {
    window.set_title(&title).map_err(|e| e.to_string())
}

#[tauri::command]
fn ime_status(app: tauri::AppHandle) -> ImeStatus {
    ime::status(&app)
}

#[tauri::command]
fn install_ime(app: tauri::AppHandle) -> Result<ImeStatus, String> {
    ime::install(&app)?;
    Ok(ime::status(&app))
}

/// Turns on whatever part of vkey macOS has left off, then reports status.
#[tauri::command]
fn turn_on_ime(app: tauri::AppHandle) -> ImeStatus {
    ime::turn_on();
    ime::status(&app)
}

#[tauri::command]
fn open_input_sources() -> Result<(), String> {
    ime::open_input_sources()
}

#[tauri::command]
fn open_config_folder() -> Result<(), String> {
    let dir = config_dir()?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open(dir.as_os_str())
}

/// Opens a file, folder or URL with the system's default handler.
pub fn open(target: &std::ffi::OsStr) -> Result<(), String> {
    let mut cmd = if cfg!(target_os = "macos") {
        Command::new("/usr/bin/open")
    } else if cfg!(windows) {
        Command::new("explorer")
    } else {
        Command::new("xdg-open")
    };
    cmd.arg(target)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_config,
            set_config,
            list_apps,
            set_title,
            ime_status,
            install_ime,
            turn_on_ime,
            open_input_sources,
            open_config_folder,
        ])
        .run(tauri::generate_context!())
        .expect("vkey settings failed to start");
}
