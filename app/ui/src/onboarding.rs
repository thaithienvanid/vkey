//! Notices above the page: first-run setup, conflicts, unreadable files and errors.

use crate::dom;
use crate::state::{Ctx, Load, SaveState, is_method_issue, is_policy_issue, use_ctx};
use crate::tauri_bridge::{self as backend, ImeStatus};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Install,
    Enable,
    Switch,
}

fn current_step(status: &ImeStatus) -> Option<Step> {
    // Without registration the system does not list VKey, so there would be nothing to enable.
    // Installing repairs that. Linux only knows whether VKey is listed, which is the next step.
    if !status.installed || (!status.registered && status.platform != "linux") {
        Some(Step::Install)
    } else if !status.enabled {
        Some(Step::Enable)
    } else if !status.selected {
        Some(Step::Switch)
    } else {
        None
    }
}

fn needs_kwin_step(status: &ImeStatus) -> bool {
    status.installed && status.needs_kwin_setup
}

fn step_text(ctx: Ctx, step: Step) -> &'static str {
    ctx.t(match (step, ctx.platform()) {
        (Step::Install, "linux") => "setup.install_linux",
        (Step::Install, "windows") => "setup.install_windows",
        (Step::Install, _) => "setup.install_macos",
        (Step::Enable, "linux") => "setup.enable_linux",
        (Step::Enable, "windows") => "setup.enable_windows",
        (Step::Enable, _) => "setup.enable_macos",
        (Step::Switch, "linux") => "setup.switch_linux",
        (Step::Switch, "windows") => "setup.switch_windows",
        (Step::Switch, _) => "setup.switch_macos",
    })
}

#[component]
pub fn Notices() -> impl IntoView {
    view! {
        <ErrorNotice />
        <ConfigIssues />
        <Conflicts />
        <Setup />
        <KwinSetup />
        <EngineUpdate />
    }
}

#[component]
fn ErrorNotice() -> impl IntoView {
    let ctx = use_ctx();
    move || {
        ctx.error.get().map(|err| {
            let can_retry = err.title == "err.save";
            let done = err.title == "ime.logout_title";
            let detail = err.detail;
            view! {
                <div class=if done { "banner" } else { "banner banner-error" } role="alert">
                    <div class="banner-row">
                        <div class="row-label">
                            <span class="row-title">{move || ctx.t(err.title)}</span>
                            {err
                                .hint
                                .map(|hint| {
                                    view! { <span class="row-desc">{move || ctx.t(hint)}</span> }
                                })}
                        </div>
                        <div class="row-actions">
                            <Show when=move || can_retry>
                                <button
                                    type="button"
                                    class="btn btn-sm btn-primary"
                                    disabled=move || ctx.save_state.get() == SaveState::Saving
                                    on:click=move |_| ctx.retry_save()
                                >
                                    {move || ctx.t("common.retry")}
                                </button>
                            </Show>
                            <button
                                type="button"
                                class="btn btn-sm"
                                on:click=move |_| ctx.error.set(None)
                            >
                                {move || ctx.t("common.dismiss")}
                            </button>
                        </div>
                    </div>
                    {(!detail.is_empty())
                        .then(|| {
                            view! {
                                <details class="details-inline">
                                    <summary>{move || ctx.t("common.details")}</summary>
                                    <code class="selectable">{detail}</code>
                                </details>
                            }
                        })}
                </div>
            }
        })
    }
}

#[component]
fn ConfigIssues() -> impl IntoView {
    let ctx = use_ctx();
    move || {
        let issues = ctx.issues.get();
        let has_policy_issue = issues.iter().any(is_policy_issue);
        let has_method_issue = issues.iter().any(is_method_issue);
        let has_user_issue = !issues
            .iter()
            .all(|i| is_policy_issue(i) || is_method_issue(i));
        (!issues.is_empty()).then(|| {
            view! {
                <div class="banner banner-warn" role="alert">
                    <div class="row-label">
                        <span class="row-title">{move || ctx.t("issues.title")}</span>
                        {has_user_issue
                            .then(|| view! { <span class="row-desc">{move || ctx.t("issues.desc")}</span> })}
                        {has_method_issue
                            .then(|| {
                                view! { <span class="row-desc">{move || ctx.t("issues.method_desc")}</span> }
                            })}
                        {has_policy_issue
                            .then(|| {
                                view! { <span class="row-desc">{move || ctx.t("issues.policy_desc")}</span> }
                            })}
                    </div>
                    <ul class="issue-list selectable">
                        {issues
                            .into_iter()
                            .map(|i| view! { <li><code>{i.file}</code> ": " {i.message}</li> })
                            .collect_view()}
                    </ul>
                </div>
            }
        })
    }
}

#[component]
fn Conflicts() -> impl IntoView {
    let ctx = use_ctx();
    let names = Memo::new(move |_| {
        ctx.status
            .with(|s| s.as_ref().map(|s| s.conflicting_apps.join(", ")))
            .unwrap_or_default()
    });
    view! {
        <Show when=move || !names.with(String::is_empty)>
            <div class="banner banner-warn" role="alert">
                <div class="banner-row">
                    <div class="row-label">
                        <span class="row-title">
                            {move || ctx.tf("conflict.title", &[("{x}", &names.get())])}
                        </span>
                        <span class="row-desc">{move || ctx.t("conflict.desc")}</span>
                    </div>
                    <button type="button"
                        class="btn"
                        disabled=ctx.busy
                        on:click=move |_| ctx.quit_conflicts()
                    >
                        {move || ctx.tf("conflict.quit", &[("{x}", &names.get())])}
                    </button>
                </div>
            </div>
        </Show>
    }
}

#[component]
fn Setup() -> impl IntoView {
    let ctx = use_ctx();
    let step = Memo::new(move |_| {
        let step = ctx.status.with(|s| s.as_ref().and_then(current_step))?;
        (step != Step::Switch || !ctx.setup_done.get()).then_some(step)
    });

    // System Settings changes happen elsewhere: follow them without asking for a refresh.
    let is_waiting = Memo::new(move |_| {
        step.get().is_some() || ctx.status.with(|s| s.as_ref().is_some_and(needs_kwin_step))
    });
    Effect::new(move |_| {
        if !is_waiting.get() {
            return;
        }
        let timer = set_interval_with_handle(
            move || {
                if dom::is_page_visible() {
                    ctx.refresh_status();
                }
            },
            Duration::from_secs(3),
        );
        if let Ok(timer) = timer {
            on_cleanup(move || timer.clear());
        }
    });

    let primary = move |label: &'static str, action: fn(Ctx)| {
        view! {
            <button type="button" class="btn btn-primary" disabled=ctx.busy on:click=move |_| action(ctx)>
                {move || ctx.t(if ctx.busy.get() { "setup.working" } else { label })}
            </button>
        }
    };

    view! {
        <Show when=move || step.get().is_some()>
            <section class="banner setup" aria-label=move || ctx.t("setup.title")>
                <div class="heading-row">
                    <h2 class="setup-title">{move || ctx.t("setup.title")}</h2>
                    <span class="row-desc" aria-live="polite">
                        {move || {
                            let n = step.get().map_or(3, |s| s as usize + 1).to_string();
                            ctx.tf("setup.progress", &[("{x}", &n)])
                        }}
                    </span>
                </div>
                <ol class="steps">
                    {[
                        (Step::Install, "setup.step1"),
                        (Step::Enable, "setup.step2"),
                        (Step::Switch, "setup.step3"),
                    ]
                        .into_iter()
                        .map(|(own, label)| {
                            let done = move || step.get().is_some_and(|s| own as u8 <= s as u8 && own != s);
                            let current = move || step.get() == Some(own);
                            view! {
                                <li
                                    class="step"
                                    class:done=done
                                    class:current=current
                                    aria-current=move || current().then_some("step")
                                >
                                    <span class="step-mark" aria-hidden="true">
                                        {move || if done() { "✓".to_string() } else { (own as u8 + 1).to_string() }}
                                    </span>
                                    <span>{move || ctx.t(label)}</span>
                                    <span class="sr-only">
                                        {move || {
                                            if done() {
                                                ctx.t("setup.done")
                                            } else if current() {
                                                ctx.t("setup.current")
                                            } else {
                                                ""
                                            }
                                        }}
                                    </span>
                                </li>
                            }
                        })
                        .collect_view()}
                </ol>
                <p class="row-desc setup-desc">
                    {move || step.get().map(|s| step_text(ctx, s))}
                </p>
                <div class="btn-group">
                    {move || match step.get() {
                        Some(Step::Install) => {
                            primary("setup.install_btn", Ctx::install).into_any()
                        }
                        Some(Step::Enable) => {
                            view! {
                                <button type="button"
                                    class="btn btn-primary"
                                    on:click=move |_| {
                                        spawn_local(backend::open_input_sources_settings())
                                    }
                                >
                                    {move || ctx.t("setup.open_settings")}
                                </button>
                                <button type="button"
                                    class="btn"
                                    disabled=ctx.busy
                                    on:click=move |_| {
                                        // Installing always asks for approval on Windows, and only
                                        // the user's own list of keyboards is missing here.
                                        if untrack(|| ctx.platform()) == "windows" {
                                            ctx.select();
                                        } else {
                                            ctx.install();
                                        }
                                    }
                                >
                                    {move || ctx.t("setup.retry_enable")}
                                </button>
                            }
                                .into_any()
                        }
                        Some(Step::Switch) => {
                            view! {
                                {primary("setup.switch_btn", Ctx::select)}
                                <button type="button"
                                    class="btn"
                                    on:click=move |_| ctx.set_setup_done(true)
                                >
                                    {move || ctx.t("setup.later")}
                                </button>
                            }
                                .into_any()
                        }
                        None => ().into_any(),
                    }}
                </div>
            </section>
        </Show>
    }
}

/// On Wayland, KDE Plasma starts the input method framework itself, and only once it is told to.
#[component]
fn KwinSetup() -> impl IntoView {
    let ctx = use_ctx();
    let is_needed =
        Memo::new(move |_| ctx.status.with(|s| s.as_ref().is_some_and(needs_kwin_step)));
    view! {
        <Show when=move || is_needed.get()>
            <div class="banner" role="status">
                <div class="banner-row">
                    <div class="row-label">
                        <span class="row-title">{move || ctx.t("setup.kwin_title")}</span>
                        <span class="row-desc">{move || ctx.t("setup.kwin_desc")}</span>
                    </div>
                    <button type="button"
                        class="btn btn-primary"
                        on:click=move |_| spawn_local(backend::open_input_sources_settings())
                    >
                        {move || ctx.t("setup.open_settings")}
                    </button>
                </div>
            </div>
        </Show>
    }
}

#[component]
fn EngineUpdate() -> impl IntoView {
    let ctx = use_ctx();
    let outdated = Memo::new(move |_| {
        ctx.status
            .with(|s| s.as_ref().is_some_and(|s| s.installed && s.outdated))
    });
    view! {
        <Show when=move || outdated.get()>
            <div class="banner" role="status">
                <div class="banner-row">
                    <div class="row-label">
                        <span class="row-title">{move || ctx.t("setup.update_title")}</span>
                        <span class="row-desc">{move || ctx.t("setup.update_desc")}</span>
                    </div>
                    <button type="button"
                        class="btn btn-primary"
                        disabled=ctx.busy
                        on:click=move |_| ctx.install()
                    >
                        {move || {
                            ctx.t(if ctx.busy.get() { "setup.working" } else { "setup.update_btn" })
                        }}
                    </button>
                </div>
            </div>
        </Show>
    }
}

/// Shown instead of the pages when settings could not be loaded at all.
#[component]
pub fn LoadFailure() -> impl IntoView {
    let ctx = use_ctx();
    let detail = move || match ctx.load.get() {
        Load::Failed(detail) => detail,
        _ => String::new(),
    };
    view! {
        <div class="banner banner-error" role="alert">
            <div class="row-label">
                <h1 class="row-title">{move || ctx.t("err.load")}</h1>
                <span class="row-desc">{move || ctx.t("err.load_desc")}</span>
            </div>
            <code class="selectable">{detail}</code>
            <div class="btn-group">
                <button type="button" class="btn btn-primary" on:click=move |_| ctx.load_all()>
                    {move || ctx.t("common.retry")}
                </button>
            </div>
        </div>
    }
}

/// One live region for transient results, with Undo where something was removed.
#[component]
pub fn ToastHost() -> impl IntoView {
    let ctx = use_ctx();
    view! {
        <div class="toast-host" role="status" aria-live="polite">
            {move || {
                ctx.toast
                    .get()
                    .map(|toast| {
                        let has_undo = toast.undo.is_some();
                        view! {
                            <div
                                class="toast"
                                on:mouseenter=move |_| ctx.toast_held.set(true)
                                on:mouseleave=move |_| ctx.toast_held.set(false)
                                on:focusin=move |_| ctx.toast_held.set(true)
                                on:focusout=move |_| ctx.toast_held.set(false)
                            >
                                <span>{toast.text}</span>
                                {has_undo
                                    .then(|| {
                                        view! {
                                            <button type="button"
                                                class="toast-action"
                                                on:click=move |_| ctx.undo()
                                            >
                                                {move || ctx.t("common.undo")}
                                            </button>
                                        }
                                    })}
                            </div>
                        }
                    })
            }}
        </div>
    }
}
