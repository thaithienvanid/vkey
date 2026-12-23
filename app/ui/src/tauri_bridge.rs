//! Calls into the Tauri backend. In a plain browser (`trunk serve`) a small in-memory stand-in
//! answers instead, so the UI can be developed without building the desktop app.

use crate::dom;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
pub use vkey_config::{
    ConfigIssue, ConfigSnapshot, ImeStatus, MdmPolicy, RunningApp, UpdateStatus,
};
use vkey_methods::MethodSpec;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__TAURI_INTERNALS__"], js_name = invoke, catch)]
    async fn tauri_invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;
}

fn has_tauri() -> bool {
    web_sys::window().is_some_and(|win| {
        js_sys::Reflect::has(&win, &JsValue::from_str("__TAURI_INTERNALS__")).unwrap_or(false)
    })
}

fn error_text(err: &JsValue) -> String {
    err.as_string()
        .or_else(|| {
            js_sys::Reflect::get(err, &"message".into())
                .ok()?
                .as_string()
        })
        .unwrap_or_else(|| format!("{err:?}"))
}

async fn invoke(cmd: &str, args: JsValue) -> Result<JsValue, String> {
    tauri_invoke(cmd, args).await.map_err(|e| error_text(&e))
}

async fn call<T: DeserializeOwned>(cmd: &str) -> Result<T, String> {
    let value = invoke(cmd, JsValue::UNDEFINED).await?;
    serde_wasm_bindgen::from_value(value).map_err(|e| e.to_string())
}

fn preview_status() -> ImeStatus {
    ImeStatus {
        installed: true,
        registered: true,
        enabled: true,
        selected: true,
        version: env!("CARGO_PKG_VERSION").into(),
        platform: dom::guess_platform().into(),
        ..ImeStatus::default()
    }
}

pub async fn get_config() -> Result<ConfigSnapshot, String> {
    if !has_tauri() {
        return Ok(ConfigSnapshot::default());
    }
    call("get_config").await
}

pub async fn config_issues() -> Vec<ConfigIssue> {
    if !has_tauri() {
        return Vec::new();
    }
    call("config_issues").await.unwrap_or_default()
}

pub async fn managed_policy() -> MdmPolicy {
    if !has_tauri() {
        return MdmPolicy::default();
    }
    call("managed_policy").await.unwrap_or_default()
}

/// Save what was changed from `base` to `snapshot`, and return the settings now in force.
pub async fn set_config(
    base: &ConfigSnapshot,
    snapshot: &ConfigSnapshot,
) -> Result<ConfigSnapshot, String> {
    if !has_tauri() {
        return Ok(snapshot.clone());
    }
    #[derive(Serialize)]
    struct Args<'a> {
        base: &'a ConfigSnapshot,
        snapshot: &'a ConfigSnapshot,
    }
    let args = Args { base, snapshot }
        .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(|e| e.to_string())?;
    let saved = invoke("set_config", args).await?;
    serde_wasm_bindgen::from_value(saved).map_err(|e| e.to_string())
}

pub async fn clear_app_memory() -> Result<(), String> {
    if !has_tauri() {
        return Ok(());
    }
    invoke("clear_app_memory", JsValue::UNDEFINED)
        .await
        .map(drop)
}

/// Mirrors `ImeErrorCode` in the desktop app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImeErrorCode {
    Cancelled,
    LogoutRequired,
    EngineMissing,
    NoAdminRights,
    IbusMissing,
    Fcitx5Running,
    Packaged,
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ImeError {
    pub code: ImeErrorCode,
    pub detail: String,
}

async fn ime_action(cmd: &str) -> Result<ImeStatus, ImeError> {
    if !has_tauri() {
        return Ok(preview_status());
    }
    let other = |detail| ImeError {
        detail,
        ..ImeError::default()
    };
    match tauri_invoke(cmd, JsValue::UNDEFINED).await {
        Ok(status) => serde_wasm_bindgen::from_value(status).map_err(|e| other(e.to_string())),
        Err(e) => {
            Err(serde_wasm_bindgen::from_value(e.clone()).unwrap_or_else(|_| other(error_text(&e))))
        }
    }
}

pub async fn ime_status() -> Result<ImeStatus, String> {
    if !has_tauri() {
        return Ok(preview_status());
    }
    call("ime_status").await
}

pub async fn install_ime() -> Result<ImeStatus, ImeError> {
    ime_action("install_ime").await
}

pub async fn select_ime() -> Result<ImeStatus, ImeError> {
    ime_action("select_ime").await
}

pub async fn quit_conflicting_imes() -> Result<ImeStatus, ImeError> {
    ime_action("quit_conflicting_imes").await
}

pub async fn uninstall_ime() -> Result<ImeStatus, ImeError> {
    ime_action("uninstall_ime").await
}

pub async fn open_input_sources_settings() {
    if has_tauri() {
        let _ = invoke("open_input_sources_settings", JsValue::UNDEFINED).await;
    }
}

pub async fn open_external_url(url: &str) {
    if has_tauri() {
        #[derive(Serialize)]
        struct Args<'a> {
            url: &'a str,
        }
        if let Ok(args) = serde_wasm_bindgen::to_value(&Args { url }) {
            let _ = invoke("open_external_url", args).await;
        }
    } else if let Some(win) = web_sys::window() {
        let _ = win.open_with_url_and_target(url, "_blank");
    }
}

/// Open the problem report form; the desktop app fills in the version, system and settings.
pub async fn report_problem() -> Result<(), String> {
    if !has_tauri() {
        open_external_url(vkey_config::ISSUES_NEW_URL).await;
        return Ok(());
    }
    invoke("report_problem", JsValue::UNDEFINED).await.map(drop)
}

pub async fn list_custom_methods() -> Vec<MethodSpec> {
    if !has_tauri() {
        return Vec::new();
    }
    call("list_custom_methods").await.unwrap_or_default()
}

pub async fn list_running_apps() -> Vec<RunningApp> {
    if !has_tauri() {
        return vec![RunningApp {
            bundle_id: "com.apple.Safari".into(),
            name: "Safari".into(),
        }];
    }
    call("list_running_apps").await.unwrap_or_default()
}

pub async fn check_update() -> Result<UpdateStatus, String> {
    if !has_tauri() {
        let version = env!("CARGO_PKG_VERSION").to_string();
        return Ok(UpdateStatus {
            current_version: version.clone(),
            latest_version: version,
            up_to_date: true,
            message: "up_to_date".into(),
        });
    }
    call("check_update").await
}

pub fn close_window() {
    if has_tauri() {
        wasm_bindgen_futures::spawn_local(async {
            let _ = invoke("close_window", JsValue::UNDEFINED).await;
        });
    }
}
