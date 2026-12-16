//! "Try it": the real engine, compiled to WASM, running the user's settings.
//!
//! The box is a focusable element rather than a text field, so a system
//! input method (including vkey itself) does not also process the keys.

use leptos::ev::KeyboardEvent;
use leptos::prelude::*;
use vkey_engine::{Engine, EngineConfig, Key, Outcome};

use crate::i18n::Tr;

#[component]
pub fn TryIt(
    #[prop(into)] config: Signal<EngineConfig>,
    #[prop(into)] t: Signal<&'static Tr>,
) -> impl IntoView {
    let engine = StoredValue::new(Engine::new(config.get_untracked()));
    let committed = RwSignal::new(String::new());
    let preview = RwSignal::new(String::new());

    // Settings changed: start over with the new method or tone style.
    Effect::new(move |_| {
        let cfg = config.get();
        engine.update_value(|e| {
            if e.config() != cfg {
                e.set_config(cfg);
            }
        });
        preview.set(String::new());
    });

    let on_key = move |ev: KeyboardEvent| {
        if ev.meta_key() || ev.ctrl_key() || ev.alt_key() {
            return;
        }
        let name = ev.key();
        let key = match name.as_str() {
            "Backspace" => Key::Backspace,
            "Escape" => Key::Escape,
            "Enter" | "Tab" | "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown" => Key::Nav,
            s if s.chars().count() == 1 => Key::Char(s.chars().next().unwrap_or(' ')),
            _ => return,
        };
        // Tab finishes the word and moves focus on, so keyboard users are
        // never trapped in the box.
        if name != "Tab" {
            ev.prevent_default();
        }
        let Some((outcome, shown)) = engine.try_update_value(|e| {
            let out = e.process(key);
            (out, e.preview().to_owned())
        }) else {
            return;
        };
        match outcome {
            Outcome::PassThrough => committed.update(|t| match key {
                Key::Char(c) => t.push(c),
                Key::Backspace => {
                    t.pop();
                }
                Key::Nav if name == "Enter" => t.push('\n'),
                _ => {}
            }),
            Outcome::Update(_) => preview.set(shown),
            Outcome::Commit { text, pass_key, .. } => {
                committed.update(|t| {
                    t.push_str(&text);
                    match key {
                        Key::Char(c) if pass_key => t.push(c),
                        Key::Nav if pass_key && name == "Enter" => t.push('\n'),
                        _ => {}
                    }
                });
                preview.set(String::new());
            }
        }
    };

    let clear = move |_| {
        engine.update_value(|e| e.reset());
        committed.set(String::new());
        preview.set(String::new());
    };

    view! {
        <div class="tryit-wrap">
            <div class="tryit" tabindex="0" role="textbox" aria-multiline="true"
                 aria-label=move || t.get().try_label on:keydown=on_key>
                <Show when=move || committed.with(String::is_empty) && preview.with(String::is_empty)>
                    <span class="placeholder" aria-hidden="true">{move || t.get().try_placeholder}</span>
                </Show>
                <span>{move || committed.get()}</span>
                <span class="composing">{move || preview.get()}</span>
                <span class="caret"></span>
            </div>
            <button class="au-btn au-btn--ghost" on:click=clear>{move || t.get().clear}</button>
        </div>
    }
}
