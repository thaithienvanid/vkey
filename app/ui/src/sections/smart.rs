use crate::components::{Announce, PageHeader, Row, ToggleRow};
use crate::dom::event_value;
use crate::state::use_ctx;
use crate::tauri_bridge as backend;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use smol_str::SmolStr;
use vkey_config::is_valid_keep_word;

#[component]
pub fn SmartPage() -> impl IntoView {
    let ctx = use_ctx();
    let config = move |read: fn(&vkey_config::AppConfig) -> bool| {
        Signal::derive(move || ctx.snapshot.with(|s| read(&s.config)))
    };
    let cleared = RwSignal::new(false);
    view! {
        <PageHeader title=ctx.s("nav.smart") />
        <h2 class="section-heading">{move || ctx.t("smart.group_text")}</h2>
        <div class="group">
            <ToggleRow
                title=ctx.s("smart.restore")
                desc=ctx.s("smart.restore_desc")
                checked=config(|c| c.restore_non_vietnamese)
                on_toggle=move |v| ctx.update(|s| s.config.restore_non_vietnamese = v)
            />
            <KeepWords />
            <ToggleRow
                title=ctx.s("smart.autocap")
                desc=ctx.s("smart.autocap_desc")
                checked=config(|c| c.auto_capitalise)
                on_toggle=move |v| ctx.update(|s| s.config.auto_capitalise = v)
            />
            <ToggleRow
                title=ctx.s("smart.quick_telex")
                desc=ctx.s("smart.quick_telex_desc")
                checked=config(|c| c.quick_telex)
                on_toggle=move |v| ctx.update(|s| s.config.quick_telex = v)
            />
        </div>

        <h2 class="section-heading">{move || ctx.t("smart.group_switch")}</h2>
        <div class="group">
            <ToggleRow
                title=ctx.s("smart.per_app")
                desc=ctx.s("smart.per_app_desc")
                checked=config(|c| c.per_app_memory)
                on_toggle=move |v| ctx.update(|s| s.config.per_app_memory = v)
            />
            <ToggleRow
                title=ctx.s("smart.context")
                desc=ctx.s("smart.context_desc")
                checked=config(|c| c.context_hints)
                on_toggle=move |v| ctx.update(|s| s.config.context_hints = v)
            />
            <Row title=ctx.s("smart.clear_mem") desc=ctx.s("smart.clear_mem_desc")>
                <button
                    type="button"
                    class="btn btn-sm"
                    on:click=move |_| {
                        spawn_local(async move {
                            match backend::clear_app_memory().await {
                                Ok(()) => cleared.set(true),
                                Err(e) => ctx.fail("err.clear", e),
                            }
                        });
                    }
                >
                    {move || {
                        ctx.t(if cleared.get() { "smart.clear_mem_done" } else { "smart.clear_mem_btn" })
                    }}
                </button>
                <Announce text=Signal::derive(move || {
                    if cleared.get() { ctx.t("smart.clear_mem_done").into() } else { String::new() }
                }) />
            </Row>
        </div>
    }
}

/// Words the user wants left alone although they mean something in the typing method.
#[component]
fn KeepWords() -> impl IntoView {
    let ctx = use_ctx();
    let input = NodeRef::<html::Input>::new();
    let typed = RwSignal::new(String::new());
    let is_invalid =
        Memo::new(move |_| typed.with(|t| !t.split_whitespace().all(is_valid_keep_word)));
    let words = Memo::new(move |_| ctx.snapshot.with(|s| s.config.keep_words.clone()));

    let add = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        if is_invalid.get_untracked() {
            return;
        }
        let text = typed.get_untracked();
        ctx.update(|s| {
            let kept = &mut s.config.keep_words;
            for word in text.split_whitespace() {
                if !kept.iter().any(|k| k.eq_ignore_ascii_case(word)) {
                    kept.push(word.into());
                }
            }
        });
        typed.set(String::new());
    };
    let remove = move |word: &SmolStr| {
        ctx.update(|s| s.config.keep_words.retain(|k| k != word));
        // The button is gone; without this, keyboard focus would be lost.
        if let Some(input) = input.get_untracked() {
            let _ = input.focus();
        }
    };

    view! {
        <div class="row row-stack">
            <div class="row-label">
                <span class="row-title">{move || ctx.t("smart.keep")}</span>
                <span class="row-desc">{move || ctx.t("smart.keep_desc")}</span>
            </div>
            <form class="inline-form" on:submit=add>
                <input
                    node_ref=input
                    id="keep-words"
                    class="input"
                    type="text"
                    autocapitalize="none"
                    autocomplete="off"
                    spellcheck="false"
                    aria-label=ctx.s("smart.keep_label")
                    aria-invalid=move || is_invalid.get().to_string()
                    aria-describedby="keep-words-error"
                    placeholder=ctx.s("smart.keep_ph")
                    prop:value=typed
                    on:input=move |ev| typed.set(event_value(&ev))
                />
                <button
                    type="submit"
                    class="btn"
                    disabled=move || is_invalid.get() || typed.with(|t| t.trim().is_empty())
                >
                    {move || ctx.t("smart.keep_add")}
                </button>
            </form>
            <span id="keep-words-error" class="field-error" aria-live="polite">
                {move || is_invalid.get().then(|| ctx.t("smart.keep_err"))}
            </span>
            <Show when=move || words.with(|w| !w.is_empty())>
                <ul class="word-list" aria-label=ctx.s("smart.keep")>
                    <For
                        each=move || words.get()
                        key=|word| word.clone()
                        children=move |word| {
                            let word = StoredValue::new(word);
                            view! {
                                <li>
                                    <button
                                        type="button"
                                        class="btn btn-sm word"
                                        aria-label=move || {
                                            ctx.tf("smart.keep_remove", &[("{word}", &word.get_value())])
                                        }
                                        on:click=move |_| remove(&word.get_value())
                                    >
                                        {word.get_value().to_string()}
                                        <span aria-hidden="true">"×"</span>
                                    </button>
                                </li>
                            }
                        }
                    />
                </ul>
            </Show>
        </div>
    }
}
