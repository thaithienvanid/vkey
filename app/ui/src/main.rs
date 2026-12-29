//! VKey settings window.

mod components;
mod dates;
mod dom;
mod engine_config;
mod i18n;
mod icons;
mod macro_text;
mod onboarding;
mod playground;
mod sections;
mod state;
mod tauri_bridge;

use components::Segmented;
use icons::*;
use leptos::prelude::*;
use onboarding::{LoadFailure, Notices, ToastHost};
use sections::{AboutPage, AppsPage, MacrosPage, SmartPage, ToolsPage, TypingPage};
use state::{Ctx, Load, SaveState, Section, use_ctx};
use vkey_config::UiLanguage;

fn icon(section: Section) -> AnyView {
    match section {
        Section::Typing => IconKeyboard().into_any(),
        Section::Smart => IconSpark().into_any(),
        Section::Apps => IconApps().into_any(),
        Section::Macros => IconMacros().into_any(),
        Section::Tools => IconTools().into_any(),
        Section::About => IconInfo().into_any(),
    }
}

#[component]
fn App() -> impl IntoView {
    let ctx = Ctx::new();
    provide_context(ctx);
    ctx.load_all();

    window_event_listener(leptos::ev::focus, move |_| ctx.refresh_after_focus());
    window_event_listener(leptos::ev::keydown, move |ev| on_shortcut(ctx, &ev));

    // Screen readers pick the voice, and CSS the window frame, from these attributes.
    Effect::new(move |_| dom::root_attribute("lang", ctx.lang().code()));
    Effect::new(move |_| dom::root_attribute("data-platform", ctx.platform()));
    Effect::new(move |_| {
        if ctx.section.get() == Section::Apps {
            ctx.refresh_apps();
        }
    });

    view! {
        <div class="app-shell">
            <div class="drag-region" data-tauri-drag-region=""></div>
            <Sidebar />
            <main class="content">
                {move || match ctx.load.get() {
                    Load::Loading => ().into_any(),
                    Load::Failed(_) => view! { <LoadFailure /> }.into_any(),
                    Load::Ready => {
                        view! {
                            <Notices />
                            <Page />
                        }
                            .into_any()
                    }
                }}
            </main>
            <ToastHost />
        </div>
    }
}

/// Ctrl/Cmd + 1…6 opens a page, Ctrl/Cmd + W closes the window.
fn on_shortcut(ctx: Ctx, ev: &web_sys::KeyboardEvent) {
    let accel = if untrack(|| ctx.platform()) == "macos" {
        ev.meta_key() && !ev.ctrl_key()
    } else {
        ev.ctrl_key() && !ev.meta_key()
    };
    if !accel || ev.alt_key() || ev.shift_key() {
        return;
    }
    let key = ev.key();
    if key.eq_ignore_ascii_case("w") {
        ev.prevent_default();
        tauri_bridge::close_window();
    } else if let Some(section) = key
        .parse::<usize>()
        .ok()
        .and_then(|n| Section::ALL.get(n.checked_sub(1)?))
    {
        ev.prevent_default();
        ctx.section.set(*section);
    }
}

#[component]
fn Page() -> impl IntoView {
    let ctx = use_ctx();
    view! {
        {move || match ctx.section.get() {
            Section::Typing => view! { <TypingPage /> }.into_any(),
            Section::Smart => view! { <SmartPage /> }.into_any(),
            Section::Apps => view! { <AppsPage /> }.into_any(),
            Section::Macros => view! { <MacrosPage /> }.into_any(),
            Section::Tools => view! { <ToolsPage /> }.into_any(),
            Section::About => view! { <AboutPage /> }.into_any(),
        }}
    }
}

#[component]
fn Sidebar() -> impl IntoView {
    let ctx = use_ctx();
    let status = move || {
        ctx.status.with(|s| match s {
            None => ("status-dot", "status.checking"),
            Some(s) if !s.installed || !s.enabled => ("status-dot warn", "status.setup"),
            Some(s) if s.selected => ("status-dot ok", "status.active"),
            Some(_) => ("status-dot ok", "status.ready"),
        })
    };
    view! {
        <aside class="sidebar">
            <div class="brand-row">
                <div class="brand-mark" aria-hidden="true">
                    "V"
                </div>
                <span class="brand-name">"VKey"</span>
            </div>

            <nav class="nav-list" aria-label=move || ctx.t("a11y.settings_sections")>
                {Section::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(i, section)| {
                        let active = move || ctx.section.get() == section;
                        let shortcut = move || {
                            let accel = if ctx.platform() == "macos" { "⌘" } else { "Ctrl+" };
                            format!("{accel}{}", i + 1)
                        };
                        view! {
                            <button
                                type="button"
                                class="nav-item"
                                class:active=active
                                aria-current=move || active().then_some("page")
                                title=shortcut
                                on:click=move |_| ctx.section.set(section)
                            >
                                {icon(section)}
                                <span>{move || ctx.t(section.title_key())}</span>
                            </button>
                        }
                    })
                    .collect_view()}
            </nav>

            <div class="sidebar-footer">
                <div role="status">
                    <span class=move || status().0></span>
                    {move || ctx.t(status().1)}
                </div>
                <div class="heading-row">
                    <span class="save-state" role="status">
                        {move || match ctx.save_state.get() {
                            SaveState::Idle => "",
                            SaveState::Saving => ctx.t("save.saving"),
                            SaveState::Saved => ctx.t("save.saved"),
                            SaveState::Failed => ctx.t("save.failed"),
                        }}
                    </span>
                <Segmented
                    compact=true
                    label=ctx.s("a11y.lang_switcher")
                    options=Signal::derive(|| {
                        vec![
                            ("vi".to_string(), "VI".to_string()),
                            ("en".to_string(), "EN".to_string()),
                        ]
                    })
                    value=Signal::derive(move || ctx.lang().code().to_string())
                    on_change=move |id: String| {
                        ctx.update(|s| {
                            s.config.ui_language = if id == "vi" {
                                UiLanguage::Vietnamese
                            } else {
                                UiLanguage::English
                            };
                        })
                    }
                />
                </div>
            </div>
        </aside>
    }
}

fn main() {
    dom::root_attribute("data-platform", dom::guess_platform());
    leptos::mount::mount_to_body(App);
    tauri_bridge::show_window();
}
