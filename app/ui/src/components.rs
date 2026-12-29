//! Form controls and rows shared by the settings pages. Controls are native inputs wherever
//! possible, so keyboard and screen reader behaviour comes from the browser.

use crate::dom::{event_checked, event_value};
use crate::state::use_ctx;
use leptos::prelude::*;
use std::sync::atomic::{AtomicU32, Ordering};

fn unique_id(prefix: &str) -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    format!("{prefix}-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// A `(value, label)` choice.
pub type Choice = (String, String);

/// The page heading, with optional page-level actions beside it.
#[component]
pub fn PageHeader(
    #[prop(into)] title: Signal<String>,
    #[prop(optional)] children: Option<Children>,
) -> impl IntoView {
    view! {
        <header class="heading-row page-header">
            <h1 class="page-title">{title}</h1>
            {children.map(|children| view! { <div class="row-actions">{children()}</div> })}
        </header>
    }
}

/// A labelled setting with its control on the right.
#[component]
pub fn Row(
    #[prop(into)] title: Signal<String>,
    #[prop(into, optional)] desc: Option<Signal<String>>,
    children: Children,
) -> impl IntoView {
    view! {
        <div class="row">
            <div class="row-label">
                <span class="row-title">{title}</span>
                {desc.map(|d| view! { <span class="row-desc">{d}</span> })}
            </div>
            {children()}
        </div>
    }
}

#[component]
pub fn ToggleRow(
    #[prop(into)] title: Signal<String>,
    #[prop(into)] desc: Signal<String>,
    #[prop(into)] checked: Signal<bool>,
    #[prop(into, optional)] disabled: Signal<bool>,
    on_toggle: impl Fn(bool) + 'static,
    /// An example below the description.
    #[prop(optional)]
    children: Option<Children>,
) -> impl IntoView {
    let desc_id = unique_id("desc");
    view! {
        <label class="row row-toggle">
            <span class="row-label">
                <span class="row-title">{title}</span>
                <span class="row-desc" id=desc_id.clone()>
                    {desc}
                </span>
                {children.map(|children| children())}
            </span>
            <span class="switch">
                <input
                    type="checkbox"
                    role="switch"
                    aria-label=title
                    aria-describedby=desc_id
                    disabled=disabled
                    prop:checked=checked
                    on:change=move |ev| on_toggle(event_checked(&ev))
                />
                <span class="slider"></span>
            </span>
        </label>
    }
}

/// Mutually exclusive choices, as native radio buttons (arrow keys move between them).
#[component]
pub fn Segmented(
    #[prop(into)] label: Signal<String>,
    #[prop(into)] options: Signal<Vec<Choice>>,
    #[prop(into)] value: Signal<String>,
    #[prop(into, optional)] disabled: Signal<bool>,
    #[prop(optional)] compact: bool,
    on_change: impl Fn(String) + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let name = StoredValue::new(unique_id("seg"));
    view! {
        <div
            class=if compact { "segmented segmented-compact" } else { "segmented" }
            role="radiogroup"
            aria-label=label
        >
            <For
                each=move || options.get()
                key=|choice| choice.clone()
                children=move |(id, text)| {
                    let id = StoredValue::new(id);
                    let checked = Memo::new(move |_| id.with_value(|id| value.with(|v| v == id)));
                    view! {
                        <label class="seg-btn" class:active=checked>
                            <input
                                class="sr-only"
                                type="radio"
                                name=name.get_value()
                                value=id.get_value()
                                disabled=disabled
                                prop:checked=checked
                                on:change=move |_| on_change(id.get_value())
                            />
                            {text}
                        </label>
                    }
                }
            />
        </div>
    }
}

#[component]
pub fn Select(
    #[prop(into)] label: Signal<String>,
    #[prop(into)] options: Signal<Vec<Choice>>,
    #[prop(into)] value: Signal<String>,
    #[prop(into, optional)] disabled: Signal<bool>,
    #[prop(optional)] small: bool,
    on_change: impl Fn(String) + 'static,
) -> impl IntoView {
    view! {
        <select
            class=if small { "select select-sm" } else { "select" }
            aria-label=label
            disabled=disabled
            on:change=move |ev| on_change(event_value(&ev))
        >
            {move || {
                options
                    .get()
                    .into_iter()
                    .map(|(id, text)| {
                        let own = id.clone();
                        view! {
                            <option value=id prop:selected=move || value.with(|v| *v == own)>
                                {text}
                            </option>
                        }
                    })
                    .collect_view()
            }}
        </select>
    }
}

/// Tells screen readers what a button just did. Its own text changes too, but a button is no live
/// region, and one that has the focus is not read again.
#[component]
pub fn Announce(#[prop(into)] text: Signal<String>) -> impl IntoView {
    view! {
        <span class="sr-only" role="status">
            {text}
        </span>
    }
}

/// A destructive button that asks once more in place. The same element stays mounted, so
/// keyboard focus is never lost between the two steps.
#[component]
pub fn ConfirmButton(
    #[prop(into)] label: Signal<String>,
    #[prop(into, optional)] disabled: Signal<bool>,
    on_confirm: impl Fn() + 'static,
) -> impl IntoView {
    let ctx = use_ctx();
    let armed = RwSignal::new(false);
    let question = move || format!("{}: {}?", ctx.t("common.confirm"), label.get());
    view! {
        <button
            type="button"
            class="btn btn-sm btn-danger"
            class:btn-danger-armed=armed
            disabled=disabled
            on:click=move |ev| {
                if armed.get_untracked() {
                    armed.set(false);
                    on_confirm();
                } else {
                    // WebKit does not focus a clicked button, and only `blur` disarms it.
                    let _ = event_target::<web_sys::HtmlElement>(&ev).focus();
                    armed.set(true);
                }
            }
            on:blur=move |_| armed.set(false)
            on:keydown=move |ev| {
                if ev.key() == "Escape" {
                    armed.set(false);
                }
            }
        >
            {move || {
                if armed.get() {
                    question()
                } else {
                    label.get()
                }
            }}
        </button>
        <Announce text=Signal::derive(move || {
            if armed.get() { question() } else { String::new() }
        }) />
    }
}

#[component]
pub fn EmptyState(
    #[prop(into)] title: Signal<String>,
    #[prop(into, optional)] desc: Option<Signal<String>>,
) -> impl IntoView {
    view! {
        <div class="empty-state">
            <span class="row-title">{title}</span>
            {desc.map(|d| view! { <span class="row-desc">{d}</span> })}
        </div>
    }
}
