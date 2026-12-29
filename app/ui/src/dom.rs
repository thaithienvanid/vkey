//! Small wrappers around the browser APIs the settings window needs.

use wasm_bindgen::prelude::*;

pub fn event_value(ev: &web_sys::Event) -> String {
    let Some(target) = ev.target() else {
        return String::new();
    };
    if let Some(input) = target.dyn_ref::<web_sys::HtmlInputElement>() {
        input.value()
    } else if let Some(select) = target.dyn_ref::<web_sys::HtmlSelectElement>() {
        select.value()
    } else if let Some(area) = target.dyn_ref::<web_sys::HtmlTextAreaElement>() {
        area.value()
    } else {
        String::new()
    }
}

pub fn event_checked(ev: &web_sys::Event) -> bool {
    ev.target()
        .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
        .is_some_and(|i| i.checked())
}

/// Copy text, reporting whether the browser really accepted it.
pub async fn copy_text(text: &str) -> bool {
    let Some(win) = web_sys::window() else {
        return false;
    };
    let clipboard = win.navigator().clipboard();
    if clipboard.is_undefined() {
        return false; // Only exposed to secure origins.
    }
    wasm_bindgen_futures::JsFuture::from(clipboard.write_text(text))
        .await
        .is_ok()
}

pub fn is_page_visible() -> bool {
    web_sys::window()
        .and_then(|w| w.document())
        .is_some_and(|d| !d.hidden())
}

pub fn root_attribute(name: &str, value: &str) {
    if let Some(root) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
    {
        let _ = root.set_attribute(name, value);
    }
}

/// Best guess before the backend has answered, so the window frame does not jump.
pub fn guess_platform() -> &'static str {
    let agent = web_sys::window()
        .and_then(|w| w.navigator().user_agent().ok())
        .unwrap_or_default();
    if agent.contains("Mac OS") {
        "macos"
    } else if agent.contains("Windows") {
        "windows"
    } else {
        "linux"
    }
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

pub fn flag(name: &str) -> bool {
    storage().is_some_and(|s| matches!(s.get_item(name), Ok(Some(_))))
}

pub fn set_flag(name: &str, on: bool) {
    if let Some(s) = storage() {
        let _ = if on {
            s.set_item(name, "1")
        } else {
            s.remove_item(name)
        };
    }
}
