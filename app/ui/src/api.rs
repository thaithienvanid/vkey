//! Calls into the Tauri backend (`window.__TAURI__.core.invoke`).

use serde::Serialize;
use serde::de::DeserializeOwned;
use vkey_config::{AppInfo, Config, ImeStatus};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__TAURI__", "core"], catch)]
    async fn invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;
}

async fn call<T: DeserializeOwned>(cmd: &str, args: impl Serialize) -> Result<T, String> {
    let args = args
        .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(|e| e.to_string())?;
    let value = invoke(cmd, args).await.map_err(|e| {
        e.as_string()
            .unwrap_or_else(|| "The vkey app is not available (open it from Applications).".into())
    })?;
    serde_wasm_bindgen::from_value(value).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct NoArgs {}

#[derive(Serialize)]
struct ConfigArgs<'a> {
    config: &'a Config,
}

pub async fn get_config() -> Result<Config, String> {
    call("get_config", NoArgs {}).await
}

pub async fn set_config(config: &Config) -> Result<(), String> {
    call("set_config", ConfigArgs { config }).await
}

pub async fn list_apps() -> Result<Vec<AppInfo>, String> {
    call("list_apps", NoArgs {}).await
}

#[derive(Serialize)]
struct TitleArgs<'a> {
    title: &'a str,
}

pub async fn set_title(title: &str) -> Result<(), String> {
    call("set_title", TitleArgs { title }).await
}

pub async fn ime_status() -> Result<ImeStatus, String> {
    call("ime_status", NoArgs {}).await
}

pub async fn install_ime() -> Result<ImeStatus, String> {
    call("install_ime", NoArgs {}).await
}

pub async fn turn_on_ime() -> Result<ImeStatus, String> {
    call("turn_on_ime", NoArgs {}).await
}

pub async fn open_input_sources() -> Result<(), String> {
    call("open_input_sources", NoArgs {}).await
}

pub async fn open_config_folder() -> Result<(), String> {
    call("open_config_folder", NoArgs {}).await
}
