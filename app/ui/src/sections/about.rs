use crate::components::{ConfirmButton, PageHeader, Row, Select, ToggleRow};
use crate::state::use_ctx;
use crate::tauri_bridge::{self as backend, UpdateStatus};
use leptos::prelude::*;
use leptos::task::spawn_local;
use vkey_config::{AppConfig, UiLanguage};

#[component]
pub fn AboutPage() -> impl IntoView {
    let ctx = use_ctx();
    let update = RwSignal::new(Option::<UpdateStatus>::None);
    let checking = RwSignal::new(false);
    let status = move || ctx.status.get().unwrap_or_default();
    let updates_locked = Signal::derive(move || ctx.policy.with(|p| p.disable_update_check));
    let updates_on = move || ctx.snapshot.with(|s| s.config.check_updates_opt_in);

    let update_text = move || {
        if checking.get() {
            return ctx.t("about.checking").to_string();
        }
        if updates_locked.get() {
            return ctx.t("about.update.managed_policy").to_string();
        }
        if !updates_on() {
            return ctx.t("about.update.opt_in_off").to_string();
        }
        let info = update.get();
        let key = match info.as_ref().map(|u| u.message.as_str()) {
            Some("available") => "about.update.available",
            Some("up_to_date") => "about.update.up_to_date",
            Some("offline") => "about.update.offline",
            Some("refused") => "about.update.refused",
            _ => "about.update.idle",
        };
        let latest = info.map(|u| u.latest_version).unwrap_or_default();
        ctx.tf(key, &[("{x}", env!("CARGO_PKG_VERSION")), ("{y}", &latest)])
    };

    let pill = move |on: bool, yes: &'static str, no: &'static str| {
        view! {
            <span class=if on { "pill pill-ok" } else { "pill pill-warn" }>
                {ctx.t(if on { yes } else { no })}
            </span>
        }
    };

    view! {
        <PageHeader title=ctx.s("nav.about") />
        <div class="group">
            <Row
                title=Signal::derive(move || {
                    let os = match ctx.platform() {
                        "linux" => "Linux",
                        "windows" => "Windows",
                        _ => "macOS",
                    };
                    format!("VKey {} · {os}", env!("CARGO_PKG_VERSION"))
                })
                desc=ctx.s("about.subtitle")
            >
                <button
                    type="button"
                    class="btn btn-sm"
                    on:click=move |_| spawn_local(backend::open_external_url(vkey_config::REPO_URL))
                >
                    "GitHub"
                </button>
            </Row>
            <Row title=ctx.s("about.lang") desc=ctx.s("about.lang_desc")>
                <Select
                    label=ctx.s("about.lang")
                    options=Signal::derive(move || {
                        vec![
                            ("vi".to_string(), "Tiếng Việt".to_string()),
                            ("en".to_string(), "English".to_string()),
                            ("system".to_string(), ctx.t("about.lang_sys").to_string()),
                        ]
                    })
                    value=Signal::derive(move || {
                        match ctx.snapshot.with(|s| s.config.ui_language) {
                            UiLanguage::Vietnamese => "vi",
                            UiLanguage::English => "en",
                            UiLanguage::System => "system",
                        }
                            .to_string()
                    })
                    on_change=move |v| {
                        ctx.update(|s| {
                            s.config.ui_language = match v.as_str() {
                                "en" => UiLanguage::English,
                                "system" => UiLanguage::System,
                                _ => UiLanguage::Vietnamese,
                            };
                        })
                    }
                />
            </Row>
        </div>

        <h2 class="section-heading">{move || ctx.t("about.group_ime")}</h2>
        <div class="group">
            <Row title=ctx.s("about.health") desc=Signal::derive(move || status().install_path)>
                <div class="row-actions" role="status">
                    {move || {
                        let s = status();
                        view! {
                            {pill(s.installed, "about.installed", "about.not_installed")}
                            {s.installed
                                .then(|| pill(s.enabled, "about.enabled", "about.disabled"))}
                            {s.enabled.then(|| pill(s.selected, "about.active", "about.inactive"))}
                            {s.outdated.then(|| pill(false, "about.outdated", "about.outdated"))}
                        }
                    }}
                </div>
            </Row>
            <Row title=ctx.s("about.manage") desc=ctx.s("about.manage_desc")>
                <div class="row-actions row-actions-wrap">
                    <Show when=move || {
                        let s = status();
                        s.enabled && !s.selected
                    }>
                        <button
                            type="button"
                            class="btn btn-sm btn-primary"
                            disabled=ctx.busy
                            on:click=move |_| ctx.select()
                        >
                            {move || ctx.t("about.activate")}
                        </button>
                    </Show>
                    <button
                        type="button"
                        class="btn btn-sm"
                        on:click=move |_| spawn_local(backend::open_input_sources_settings())
                    >
                        {move || ctx.t("about.sys_settings")}
                    </button>
                    <button
                        type="button"
                        class="btn btn-sm"
                        disabled=ctx.busy
                        on:click=move |_| ctx.install()
                    >
                        {move || {
                            ctx.t(
                                if ctx.busy.get() {
                                    "setup.working"
                                } else if status().installed {
                                    "about.reinstall"
                                } else {
                                    "setup.install_btn"
                                },
                            )
                        }}
                    </button>
                    <ConfirmButton
                        label=ctx.s("about.uninstall")
                        disabled=Signal::derive(move || ctx.busy.get() || !status().installed)
                        on_confirm=move || ctx.uninstall()
                    />
                </div>
            </Row>
        </div>

        <h2 class="section-heading">{move || ctx.t("about.group_app")}</h2>
        <div class="group">
            <ToggleRow
                title=ctx.s("about.updates_opt")
                desc=ctx.s("about.updates_opt_desc")
                checked=Signal::derive(updates_on)
                disabled=updates_locked
                on_toggle=move |v| ctx.update(|s| s.config.check_updates_opt_in = v)
            />
            <div class="row">
                <div class="row-label">
                    <span class="row-title">{move || ctx.t("about.updates")}</span>
                    <span class="row-desc" role="status">
                        {update_text}
                    </span>
                </div>
                <div class="row-actions">
                    <Show when=move || update.with(|u| u.as_ref().is_some_and(|u| !u.up_to_date))>
                        <button
                            type="button"
                            class="btn btn-sm btn-primary"
                            on:click=move |_| {
                                spawn_local(
                                    backend::open_external_url(vkey_config::RELEASES_LATEST_URL),
                                )
                            }
                        >
                            {move || ctx.t("about.download")}
                        </button>
                    </Show>
                    <button
                        type="button"
                        class="btn btn-sm"
                        disabled=move || checking.get() || updates_locked.get() || !updates_on()
                        on:click=move |_| {
                            checking.set(true);
                            spawn_local(async move {
                                match backend::check_update().await {
                                    Ok(info) => update.set(Some(info)),
                                    Err(e) => ctx.fail("err.update", e),
                                }
                                checking.set(false);
                            });
                        }
                    >
                        {move || ctx.t("about.check_now")}
                    </button>
                </div>
            </div>
            <Row title=ctx.s("about.reset") desc=ctx.s("about.reset_desc")>
                <button
                    type="button"
                    class="btn btn-sm"
                    on:click=move |_| {
                        ctx.update_undoable(
                            untrack(|| ctx.t("toast.reset").to_string()),
                            |s| {
                                s.config = AppConfig {
                                    ui_language: s.config.ui_language,
                                    keep_words: std::mem::take(&mut s.config.keep_words),
                                    ..AppConfig::default()
                                };
                            },
                        )
                    }
                >
                    {move || ctx.t("about.reset_btn")}
                </button>
            </Row>
            <Row title=ctx.s("about.folder") desc=ctx.s("about.folder_desc")>
                <button
                    type="button"
                    class="btn btn-sm"
                    on:click=move |_| {
                        spawn_local(async move {
                            if let Err(e) = backend::open_settings_folder().await {
                                ctx.fail("err.folder", e);
                            }
                        });
                    }
                >
                    {move || ctx.t("about.folder_btn")}
                </button>
            </Row>
            <Row title=ctx.s("about.report") desc=ctx.s("about.report_desc")>
                <button
                    type="button"
                    class="btn btn-sm"
                    on:click=move |_| {
                        spawn_local(async move {
                            if let Err(e) = backend::report_problem().await {
                                ctx.fail("err.report", e);
                            }
                        });
                    }
                >
                    {move || ctx.t("about.report_btn")}
                </button>
            </Row>
            <Row title=ctx.s("about.support") desc=ctx.s("about.support_desc")>
                <button
                    type="button"
                    class="btn btn-sm"
                    on:click=move |_| {
                        spawn_local(backend::open_external_url(vkey_config::DONATE_URL))
                    }
                >
                    {move || ctx.t("about.donate")}
                </button>
            </Row>
        </div>
        <p class="row-desc footnote">{move || ctx.t("about.licence")}</p>
    }
}
