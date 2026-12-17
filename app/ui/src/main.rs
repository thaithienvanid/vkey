//! vkey settings, styled with the Aurora design system (see style.css), in
//! English and Vietnamese (see i18n.rs). Every change saves immediately.
//!
//! Three panes (Typing, Apps, About), plus a welcome screen that appears only
//! while vkey is not ready to type.

mod api;
mod i18n;
mod tryit;

use std::time::Duration;

use leptos::html;
use leptos::leptos_dom::helpers::set_timeout;
use leptos::prelude::*;
use leptos::task::spawn_local;
use vkey_config::{
    AppInfo, AppSettings, Config, ImeStatus, Method, Style, Toggle, UNDERLINE_APPS, UiLanguage,
};
use vkey_engine::EngineConfig;

use i18n::{Lang, Tr, tr};
use tryit::TryIt;

fn main() {
    console_error_panic_hook::set_once();
    mount_to_body(App);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Welcome,
    Typing,
    Apps,
    About,
}

impl Page {
    const STORAGE_KEY: &str = "vkey.page";

    fn key(self) -> &'static str {
        match self {
            Page::Welcome => "welcome",
            Page::Typing => "typing",
            Page::Apps => "apps",
            Page::About => "about",
        }
    }

    fn title(self, t: &Tr) -> Option<&'static str> {
        match self {
            Page::Welcome => None,
            Page::Typing => Some(t.nav_typing),
            Page::Apps => Some(t.nav_apps),
            Page::About => Some(t.nav_about),
        }
    }

    /// The pane the user last had open (settings windows reopen where you
    /// left them). Browser storage can be missing; that just means Typing.
    fn restore() -> Page {
        let stored = window()
            .local_storage()
            .ok()
            .flatten()
            .and_then(|s| s.get_item(Self::STORAGE_KEY).ok().flatten());
        match stored.as_deref() {
            Some("apps") => Page::Apps,
            Some("about") => Page::About,
            _ => Page::Typing,
        }
    }

    fn remember(self) {
        if self == Page::Welcome {
            return;
        }
        if let Ok(Some(s)) = window().local_storage() {
            let _ = s.set_item(Self::STORAGE_KEY, self.key());
        }
    }
}

/// Shared app state, provided as context.
#[derive(Clone, Copy)]
struct Ctx {
    config: RwSignal<Config>,
    status: RwSignal<Option<ImeStatus>>,
    /// Apps to pick from, by name.
    apps: RwSignal<Vec<AppInfo>>,
    error: RwSignal<Option<String>>,
    page: RwSignal<Page>,
    /// An install or update of the input source is running.
    installing: RwSignal<bool>,
    /// A `watch_until_on` loop is running.
    watching: RwSignal<bool>,
    lang: Signal<Lang>,
}

impl Ctx {
    fn t(self) -> &'static Tr {
        tr(self.lang.get())
    }

    fn tr_signal(self) -> Signal<&'static Tr> {
        Signal::derive(move || tr(self.lang.get()))
    }

    /// Changes the config and saves it.
    fn edit(self, f: impl FnOnce(&mut Config)) {
        self.config.update(f);
        let config = self.config.get_untracked();
        spawn_local(async move {
            match api::set_config(&config).await {
                Ok(()) => self.error.set(None),
                Err(e) => self.error.set(Some(format!(
                    "{}: {e}",
                    tr(self.lang.get_untracked()).save_failed
                ))),
            }
        });
    }

    fn refresh_status(self) {
        spawn_local(async move {
            match api::ime_status().await {
                Ok(s) => self.status.set(Some(s)),
                Err(e) => self.error.set(Some(e)),
            }
        });
    }

    /// Turns vkey on, retrying for a while: macOS can take a moment to list a
    /// newly registered input source. Each try also turns on any mode macOS
    /// left off.
    fn watch_until_on(self, tries: u32) {
        if self.watching.get_untracked() {
            return;
        }
        self.watching.set(true);
        self.watch_step(tries);
    }

    fn watch_step(self, tries: u32) {
        let on = self
            .status
            .with_untracked(|s| s.as_ref().is_some_and(|s| s.enabled));
        if tries == 0 || on {
            self.watching.set(false);
            return;
        }
        set_timeout(
            move || {
                spawn_local(async move {
                    if let Ok(s) = api::turn_on_ime().await {
                        self.status.set(Some(s));
                    }
                    self.watch_step(tries - 1);
                });
            },
            Duration::from_millis(2000),
        );
    }

    fn install(self) {
        if self.installing.get_untracked() {
            return;
        }
        self.installing.set(true);
        spawn_local(async move {
            match api::install_ime().await {
                Ok(s) => {
                    self.error.set(None);
                    self.status.set(Some(s));
                    self.watch_until_on(60);
                }
                Err(e) => {
                    let t = tr(self.lang.get_untracked());
                    self.error.set(Some(format!("{}: {e}", t.install_failed)));
                }
            }
            self.installing.set(false);
        });
    }

    fn engine(self) -> Signal<EngineConfig> {
        Signal::derive(move || self.config.with(Config::engine))
    }

    fn status_has(self, f: impl Fn(&ImeStatus) -> bool) -> bool {
        self.status.with(|s| s.as_ref().is_some_and(&f))
    }

    fn open(self, page: Page) {
        page.remember();
        self.page.set(page);
    }
}

fn ctx() -> Ctx {
    expect_context::<Ctx>()
}

/// Picks one string out of the current language's table.
type Text = fn(&Tr) -> &'static str;

#[component]
fn App() -> impl IntoView {
    let config = RwSignal::new(Config::default());
    let preferred = window().navigator().language().unwrap_or_default();
    let lang = Signal::derive(move || Lang::resolve(config.with(|c| c.ui_language), &preferred));
    let cx = Ctx {
        config,
        status: RwSignal::new(None),
        apps: RwSignal::new(Vec::new()),
        error: RwSignal::new(None),
        page: RwSignal::new(Page::restore()),
        installing: RwSignal::new(false),
        watching: RwSignal::new(false),
        lang,
    };
    provide_context(cx);

    // Screen readers and hyphenation follow the page language; the window
    // title names the pane, as macOS settings windows do.
    Effect::new(move |_| {
        if let Some(root) = document().document_element() {
            let _ = root.set_attribute("lang", cx.lang.get().code());
        }
        let title = match cx.page.get().title(cx.t()) {
            Some(pane) => format!("vkey – {pane}"),
            None => "vkey".to_string(),
        };
        document().set_title(&title);
        spawn_local(async move {
            let _ = api::set_title(&title).await;
        });
    });

    spawn_local(async move {
        match api::get_config().await {
            Ok(c) => cx.config.set(c),
            Err(e) => cx.error.set(Some(e)),
        }
        if let Ok(s) = api::ime_status().await {
            if s.supported && !s.ready() {
                cx.page.set(Page::Welcome);
            }
            // Opening the app means "set me up": install the input source, or
            // update it when this app carries a newer one.
            let install = s.supported && (!s.installed || s.update_available());
            // Installed but (partly) off: turn it on without reinstalling.
            let repair = s.supported && s.installed && !install && !s.enabled;
            cx.status.set(Some(s));
            if install {
                cx.install();
            } else if repair {
                cx.watch_until_on(60);
            }
        }
        if let Ok(apps) = api::list_apps().await {
            cx.apps.set(apps);
        }
    });

    view! {
        <div class="au-aurora" aria-hidden="true">
            <span class="au-aurora__blob"></span>
            <span class="au-aurora__blob"></span>
            <span class="au-aurora__blob"></span>
        </div>
        {move || if cx.page.get() == Page::Welcome {
            view! { <Welcome /> }.into_any()
        } else {
            view! { <Shell /> }.into_any()
        }}
    }
}

#[component]
fn Shell() -> impl IntoView {
    let cx = ctx();
    let nav = move |page: Page| {
        view! {
            <button class="nav" aria-current=move || (cx.page.get() == page).then_some("page")
                    on:click=move |_| cx.open(page)>
                {move || page.title(cx.t())}
            </button>
        }
    };
    // Installed but not turned on, after the user left the welcome screen.
    let not_on = move || cx.status_has(|s| s.supported && s.installed && !s.enabled);

    view! {
        <div class="shell">
            <nav class="sidebar" aria-label=move || cx.t().nav_label>
                <div class="brand">
                    <img src="icon.png" alt="" />
                    <span>"vkey"</span>
                </div>
                {nav(Page::Typing)}
                {nav(Page::Apps)}
                {nav(Page::About)}
            </nav>
            <main class="content">
                <ErrorBanner />
                <Show when=not_on>
                    <div class="banner" role="status">
                        <span>{move || cx.t().not_on_banner}</span>
                        <button class="au-btn" on:click=move |_| cx.page.set(Page::Welcome)>
                            {move || cx.t().finish_setup}
                        </button>
                    </div>
                </Show>
                {move || match cx.page.get() {
                    Page::Apps => view! { <Apps /> }.into_any(),
                    Page::About => view! { <About /> }.into_any(),
                    _ => view! { <Typing /> }.into_any(),
                }}
            </main>
        </div>
    }
}

#[component]
fn ErrorBanner() -> impl IntoView {
    let cx = ctx();
    view! {
        <Show when=move || cx.error.get().is_some()>
            <div class="banner error" role="alert">
                <span>{move || cx.error.get()}</span>
                <button class="au-btn au-btn--ghost" on:click=move |_| cx.error.set(None)>
                    {move || cx.t().dismiss}
                </button>
            </div>
        </Show>
    }
}

/// A page heading that takes keyboard focus when its page opens, so screen
/// reader and keyboard users land at the top of the new page.
#[component]
fn PageTitle(text: Text) -> impl IntoView {
    let cx = ctx();
    let node = NodeRef::<html::H1>::new();
    Effect::new(move |_| {
        if let Some(h) = node.get() {
            let _ = h.focus();
        }
    });
    view! { <h1 tabindex="-1" node_ref=node>{move || text(cx.t())}</h1> }
}

/// The bare switch control; its label comes from the surrounding row.
#[component]
fn SwitchInput(
    #[prop(into)] checked: Signal<bool>,
    on_change: impl Fn(bool) + 'static,
    #[prop(optional, into)] labelledby: Option<String>,
    #[prop(optional, into)] describedby: Option<String>,
    #[prop(optional, into)] label: Option<Signal<String>>,
) -> impl IntoView {
    view! {
        <span class="au-toggle">
            <input class="au-toggle__input" type="checkbox" role="switch"
                   aria-labelledby=labelledby aria-describedby=describedby
                   aria-label=move || label.map(|l| l.get())
                   prop:checked=move || checked.get()
                   on:change=move |ev| on_change(event_target_checked(&ev)) />
            <span class="au-toggle__track" aria-hidden="true"></span>
        </span>
    }
}

/// A settings row with a switch: label and description on the left, the
/// switch on the right. Clicking anywhere on the row flips it.
#[component]
fn SwitchRow(
    id: &'static str,
    label: Text,
    desc: Text,
    #[prop(into)] checked: Signal<bool>,
    on_change: impl Fn(bool) + 'static,
) -> impl IntoView {
    let cx = ctx();
    let label_id = format!("{id}-label");
    let desc_id = format!("{id}-desc");
    view! {
        <label class="field">
            <span class="field__text">
                <span class="field__label" id=label_id.clone()>{move || label(cx.t())}</span>
                <span class="field__desc" id=desc_id.clone()>{move || desc(cx.t())}</span>
            </span>
            <SwitchInput checked=checked on_change=on_change labelledby=label_id.clone() describedby=desc_id.clone() />
        </label>
    }
}

/// A settings row with any control on the right.
#[component]
fn Row(label: Text, #[prop(optional)] desc: Option<Text>, children: Children) -> impl IntoView {
    let cx = ctx();
    view! {
        <div class="field">
            <span class="field__text">
                <span class="field__label">{move || label(cx.t())}</span>
                {desc.map(|d| view! { <span class="field__desc">{move || d(cx.t())}</span> })}
            </span>
            <span class="field__control">{children()}</span>
        </div>
    }
}

/// A status badge: green with a dot when `ok`, amber otherwise.
fn badge(ok: bool, text: &'static str) -> impl IntoView {
    let class = if ok {
        "au-badge au-badge--success"
    } else {
        "au-badge au-badge--warning"
    };
    view! { <span class=class><span class="au-badge__dot" aria-hidden="true"></span>{text}</span> }
}

/// A segmented control over a small set of values.
fn segmented<T: Copy + PartialEq + Send + Sync + 'static>(
    label: Text,
    options: Vec<(T, Text)>,
    get: impl Fn(&Config) -> T + Copy + Send + Sync + 'static,
    set: impl Fn(&mut Config, T) + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let cx = ctx();
    view! {
        <div class="au-segmented" role="group" aria-label=move || label(cx.t())>
            {options
                .into_iter()
                .map(|(value, text)| view! {
                    <button class="au-segmented__item"
                            aria-pressed=move || (cx.config.with(get) == value).to_string()
                            on:click=move |_| cx.edit(|c| set(c, value))>
                        {move || text(cx.t())}
                    </button>
                })
                .collect_view()}
        </div>
    }
}

#[component]
fn MethodPicker() -> impl IntoView {
    let cx = ctx();
    let choice = move |m: Method, name: Text, hint: Text| {
        view! {
            <button class="choice" aria-pressed=move || cx.config.with(|c| c.method == m).to_string()
                    on:click=move |_| cx.edit(|c| c.method = m)>
                {move || name(cx.t())}
                <span>{move || hint(cx.t())}</span>
            </button>
        }
    };
    view! {
        <div class="choices" role="group" aria-label=move || cx.t().method_group>
            {choice(Method::Telex, |_| "Telex", |t| t.telex_hint)}
            {choice(Method::Vni, |_| "VNI", |t| t.vni_hint)}
            {choice(Method::SimpleTelex, |t| t.simple_telex, |t| t.simple_telex_hint)}
        </div>
    }
}

// ---------------------------------------------------------------- Welcome

#[component]
fn Welcome() -> impl IntoView {
    let cx = ctx();
    let busy = cx.installing;
    let supported = move || cx.status_has(|s| s.supported);
    let installed = move || cx.status_has(|s| s.installed);
    let enabled = move || cx.status_has(|s| s.enabled);
    let failed = move || !busy.get() && !installed() && cx.error.with(Option::is_some);
    let open_sources = move |_| {
        spawn_local(async move {
            if let Err(e) = api::open_input_sources().await {
                cx.error.set(Some(e));
            }
        });
        // Turns green as soon as the user has added vkey.
        cx.watch_until_on(60);
    };

    view! {
        <main class="welcome">
            <img class="welcome__icon" src="icon.png" alt="" />
            <PageTitle text=|t| t.welcome_title />
            <p class="lead">{move || cx.t().welcome_lead}</p>
            <ErrorBanner />
            <Show when=move || !supported() && cx.status.with(Option::is_some)>
                <div class="banner">{move || cx.t().unsupported}</div>
            </Show>

            <ol class="steps">
                <Show when=supported>
                    <li class="au-card step" class:done=enabled>
                        <div class="step__head">
                            <h2>{move || cx.t().step_install}</h2>
                            <span role="status" aria-live="polite">
                                {move || {
                                    let t = cx.t();
                                    if busy.get() {
                                        view! { <span class="au-badge">{t.installing}</span> }.into_any()
                                    } else if enabled() {
                                        badge(true, t.ready).into_any()
                                    } else if installed() {
                                        badge(false, t.not_ready).into_any()
                                    } else {
                                        ().into_any()
                                    }
                                }}
                            </span>
                        </div>
                        <Show when=move || enabled()>
                            <p>{move || cx.t().step_on_done}</p>
                        </Show>
                        <Show when=move || installed() && !enabled() && !busy.get()>
                            <p>{move || cx.t().step_on_manual}</p>
                            <div class="actions">
                                <button class="au-btn" on:click=open_sources>{move || cx.t().open_input_sources}</button>
                                <button class="au-btn au-btn--ghost" on:click=move |_| cx.watch_until_on(1)>
                                    {move || cx.t().check_again}
                                </button>
                            </div>
                        </Show>
                        <Show when=failed>
                            <div class="actions">
                                <button class="au-btn au-btn--primary" on:click=move |_| cx.install()>
                                    {move || cx.t().retry}
                                </button>
                            </div>
                        </Show>
                    </li>
                </Show>
                <li class="au-card step">
                    <h2>{move || cx.t().step_method}</h2>
                    <MethodPicker />
                </li>
                <li class="au-card step">
                    <h2>{move || cx.t().step_try}</h2>
                    <p>{move || cx.t().step_try_body}</p>
                    <TryIt config=cx.engine() t=cx.tr_signal() />
                </li>
            </ol>
            <div class="actions welcome__actions">
                <button class="au-btn au-btn--primary" on:click=move |_| cx.open(Page::Typing)>
                    {move || if !supported() || enabled() { cx.t().start_typing } else { cx.t().skip }}
                </button>
            </div>
        </main>
    }
}

// ---------------------------------------------------------------- Typing

#[component]
fn Typing() -> impl IntoView {
    let cx = ctx();
    let flag = |get: fn(&Config) -> bool| Signal::derive(move || cx.config.with(get));
    view! {
        <PageTitle text=|t| t.typing_title />
        <section aria-labelledby="method-h">
            <h2 id="method-h">{move || cx.t().input_method}</h2>
            <MethodPicker />
        </section>
        <section aria-labelledby="try-h">
            <h2 id="try-h">{move || cx.t().try_title}</h2>
            <TryIt config=cx.engine() t=cx.tr_signal() />
        </section>
        <section aria-labelledby="options-h">
            <h2 id="options-h">{move || cx.t().options}</h2>
            <div class="group">
                <SwitchRow id="no-underline" label=|t| t.no_underline desc=|t| t.no_underline_desc
                           checked=flag(|c| c.no_underline)
                           on_change=move |v| cx.edit(|c| c.no_underline = v) />
                <SwitchRow id="english" label=|t| t.english_words desc=|t| t.english_words_desc
                           checked=flag(|c| c.restore_invalid)
                           on_change=move |v| cx.edit(|c| c.restore_invalid = v) />
                <SwitchRow id="hotkey" label=|t| t.hotkey desc=|t| t.hotkey_desc
                           checked=flag(|c| c.toggle == Toggle::CtrlShift)
                           on_change=move |v| cx.edit(|c| c.toggle = if v { Toggle::CtrlShift } else { Toggle::Off }) />
                <Row label=|t| t.tone_marks desc=|t| t.tone_marks_desc>
                    {segmented(|t| t.tone_marks, vec![(Style::Old, |_| "hòa, thúy"), (Style::Modern, |_| "hoà, thuý")],
                               |c| c.tone_style, |c, v| c.tone_style = v)}
                </Row>
            </div>
        </section>
    }
}

// ---------------------------------------------------------------- Apps

/// One row of the exceptions list.
#[derive(Clone, PartialEq)]
struct Exception {
    id: String,
    name: String,
    /// Keeps the underline unless overridden (see `UNDERLINE_APPS`).
    built_in: bool,
}

fn app_name(apps: &[AppInfo], id: &str) -> String {
    apps.iter()
        .find(|a| a.id == id)
        .map(|a| a.name.clone())
        .or_else(|| {
            UNDERLINE_APPS
                .iter()
                .find(|(i, _)| *i == id)
                .map(|(_, n)| (*n).to_string())
        })
        .unwrap_or_else(|| id.to_string())
}

#[component]
fn Apps() -> impl IntoView {
    let cx = ctx();
    let picker = NodeRef::<html::Dialog>::new();

    // Built-in exceptions for apps on this Mac, then the user's own.
    let rows = Memo::new(move |_| {
        cx.apps.with(|apps| {
            cx.config.with(|c| {
                let mut rows: Vec<Exception> = UNDERLINE_APPS
                    .iter()
                    .filter(|(id, _)| apps.iter().any(|a| a.id == *id) || c.apps.contains_key(*id))
                    .map(|(id, _)| Exception {
                        id: (*id).into(),
                        name: app_name(apps, id),
                        built_in: true,
                    })
                    .collect();
                for id in c.apps.keys() {
                    if !rows.iter().any(|r| &r.id == id) {
                        rows.push(Exception {
                            id: id.clone(),
                            name: app_name(apps, id),
                            built_in: false,
                        });
                    }
                }
                rows.sort_by_cached_key(|r| r.name.to_lowercase());
                rows
            })
        })
    });

    view! {
        <PageTitle text=|t| t.apps_title />
        <p class="lead">{move || cx.t().apps_lead}</p>
        <div class="group">
            <SwitchRow id="per-app" label=|t| t.per_app_mode desc=|t| t.per_app_mode_desc
                       checked=Signal::derive(move || cx.config.with(|c| c.per_app_mode))
                       on_change=move |v| cx.edit(|c| c.per_app_mode = v) />
        </div>

        <section aria-labelledby="exceptions-h">
            <div class="section-head">
                <div>
                    <h2 id="exceptions-h">{move || cx.t().exceptions}</h2>
                    <p class="hint">{move || cx.t().exceptions_desc}</p>
                </div>
                <button class="au-btn" on:click=move |_| {
                    if let Some(d) = picker.get() {
                        let _ = d.show_modal();
                    }
                }>{move || cx.t().add_app}</button>
            </div>
            <div class="group list" role="table" aria-labelledby="exceptions-h">
                <div class="list__head" role="row">
                    <span role="columnheader">{move || cx.t().col_app}</span>
                    <span role="columnheader">{move || cx.t().col_no_underline}</span>
                    <span role="columnheader"><span class="sr-only">{move || cx.t().remove}</span></span>
                </div>
                <For each=move || rows.get() key=|r| r.id.clone() children=move |r| view! { <ExceptionRow row=r /> } />
                <Show when=move || rows.with(Vec::is_empty)>
                    <p class="list__empty">{move || cx.t().no_exceptions}</p>
                </Show>
            </div>
        </section>
        <AppPicker node=picker exclude=rows />
    }
}

#[component]
fn ExceptionRow(row: Exception) -> impl IntoView {
    let cx = ctx();
    let Exception { id, name, built_in } = row;
    let id = StoredValue::new(id);
    let overridden = move || cx.config.with(|c| c.apps.contains_key(&id.get_value()));
    let checked = Signal::derive(move || {
        cx.config
            .with(|c| c.no_underline_for(Some(&id.get_value())))
    });
    let set = move |on: bool| {
        cx.edit(|c| {
            let id = id.get_value();
            if built_in && on == c.default_no_underline(&id) {
                c.apps.remove(&id);
            } else {
                c.apps.insert(id, AppSettings { no_underline: on });
            }
        });
    };
    let remove = move |_| {
        cx.edit(|c| {
            c.apps.remove(&id.get_value());
        })
    };
    let label_name = name.clone();
    let switch_label =
        Signal::derive(move || format!("{} – {}", label_name, cx.t().col_no_underline));
    let action_name = name.clone();

    view! {
        <div class="list__row" role="row">
            <span class="list__app" role="cell">
                <span class="monogram" aria-hidden="true">{name.chars().next().unwrap_or('?').to_uppercase().to_string()}</span>
                <span class="list__name">
                    <span title=id.get_value()>{name}</span>
                    <span class="list__sub">
                        {move || {
                            let t = cx.t();
                            match (built_in, overridden()) {
                                (true, false) => t.row_default,
                                (true, true) => t.row_changed,
                                (false, _) => t.row_added,
                            }
                        }}
                    </span>
                </span>
            </span>
            <span role="cell"><SwitchInput checked=checked on_change=set label=switch_label /></span>
            <span role="cell" class="list__action">
                {move || {
                    let t = cx.t();
                    let text = if built_in { t.reset } else { t.remove };
                    let aria = format!("{text} {action_name}");
                    (!built_in || overridden()).then(|| view! {
                        <button class="au-btn au-btn--ghost" aria-label=aria on:click=remove>{text}</button>
                    })
                }}
            </span>
        </div>
    }
}

/// A searchable list of apps by name, in a modal dialog.
#[component]
fn AppPicker(node: NodeRef<html::Dialog>, exclude: Memo<Vec<Exception>>) -> impl IntoView {
    let cx = ctx();
    let query = RwSignal::new(String::new());
    let matches = Memo::new(move |_| {
        let q = query.with(|q| q.trim().to_lowercase());
        let taken = exclude.get();
        cx.apps.with(|apps| {
            apps.iter()
                .filter(|a| !taken.iter().any(|r| r.id == a.id))
                .filter(|a| {
                    q.is_empty()
                        || a.name.to_lowercase().contains(&q)
                        || a.id.to_lowercase().contains(&q)
                })
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    let close = move || {
        if let Some(d) = node.get() {
            d.close();
        }
        query.set(String::new());
    };
    // An app added from here is an exception: it starts opposite to what
    // it does now.
    let add = move |id: String| {
        cx.edit(|c| {
            let on = !c.no_underline_for(Some(&id));
            c.apps.insert(id, AppSettings { no_underline: on });
        });
        close();
    };
    let section = move |title: Text, recent: bool| {
        let items = Memo::new(move |_| {
            matches.with(|m| {
                m.iter()
                    .filter(|a| a.recent == recent)
                    .cloned()
                    .collect::<Vec<_>>()
            })
        });
        view! {
            <Show when=move || items.with(|i| !i.is_empty())>
                <h3>{move || title(cx.t())}</h3>
                <ul class="picker__list">
                    <For each=move || items.get() key=|a| a.id.clone() children=move |a: AppInfo| {
                        let id = a.id.clone();
                        view! {
                            <li>
                                <button type="button" class="picker__item" title=a.id.clone() on:click=move |_| add(id.clone())>
                                    <span class="monogram" aria-hidden="true">{a.name.chars().next().unwrap_or('?').to_uppercase().to_string()}</span>
                                    {a.name}
                                </button>
                            </li>
                        }
                    } />
                </ul>
            </Show>
        }
    };

    view! {
        <dialog class="picker" node_ref=node aria-labelledby="picker-h"
                on:close=move |_| query.set(String::new())
                on:click=move |ev| {
                    // A click on the backdrop (the dialog itself) closes it.
                    if ev.target() == ev.current_target() { close() }
                }>
            <form class="picker__body" on:submit=move |ev| {
                ev.prevent_default();
                if let Some(first) = matches.with(|m| m.first().map(|a| a.id.clone())) {
                    add(first);
                }
            }>
                <h2 id="picker-h">{move || cx.t().pick_title}</h2>
                <input class="au-input" type="search" autofocus aria-label=move || cx.t().pick_search
                       placeholder=move || cx.t().pick_search
                       prop:value=move || query.get() on:input=move |ev| query.set(event_target_value(&ev)) />
                <div class="picker__scroll">
                    {section(|t| t.pick_recent, true)}
                    {section(|t| t.pick_all, false)}
                    <Show when=move || matches.with(Vec::is_empty)>
                        <p class="list__empty">{move || cx.t().pick_none}</p>
                    </Show>
                </div>
                <div class="actions">
                    <button type="button" class="au-btn" on:click=move |_| close()>{move || cx.t().cancel}</button>
                </div>
            </form>
        </dialog>
    }
}

// ---------------------------------------------------------------- About

#[component]
fn About() -> impl IntoView {
    let cx = ctx();
    cx.refresh_status();
    let busy = cx.installing;
    let open_folder = move |_| {
        spawn_local(async move {
            if let Err(e) = api::open_config_folder().await {
                cx.error.set(Some(e));
            }
        });
    };
    let value = |v: String| view! { <span class="field__value">{v}</span> };

    view! {
        <PageTitle text=|t| t.about_title />
        <p class="lead">{move || cx.t().about_lead}</p>
        <div class="group">
            <Row label=|t| t.app_version>{value(vkey_config::BUILD_VERSION.into())}</Row>
            <Row label=|t| t.input_source>
                {move || {
                    let t = cx.t();
                    let text = match cx.status.get() {
                        None => t.checking.to_string(),
                        Some(s) if !s.supported => t.not_available.to_string(),
                        Some(s) if s.installed => s.version.unwrap_or_else(|| t.installed.into()),
                        Some(_) => t.not_installed.to_string(),
                    };
                    value(text)
                }}
            </Row>
            <Show when=move || cx.status_has(|s| s.supported)>
                <Row label=|t| t.status>
                    {move || {
                        let ready = cx.status_has(ImeStatus::ready);
                        badge(ready, if ready { cx.t().ready } else { cx.t().not_ready })
                    }}
                </Row>
            </Show>
            <Row label=|t| t.language>
                {segmented(|t| t.language,
                           vec![(UiLanguage::Auto, |t| t.lang_auto), (UiLanguage::En, |_| "English"), (UiLanguage::Vi, |_| "Tiếng Việt")],
                           |c| c.ui_language, |c, v| c.ui_language = v)}
            </Row>
        </div>
        <div class="actions">
            <Show when=move || cx.status_has(|s| s.supported)>
                <button class="au-btn" disabled=move || busy.get() on:click=move |_| cx.install()>
                    {move || {
                        let t = cx.t();
                        if busy.get() {
                            t.installing
                        } else if cx.status_has(ImeStatus::update_available) {
                            t.update_source
                        } else {
                            t.reinstall_source
                        }
                    }}
                </button>
            </Show>
            <button class="au-btn" on:click=move |_| cx.page.set(Page::Welcome)>{move || cx.t().run_setup}</button>
            <button class="au-btn" on:click=open_folder>{move || cx.t().open_folder}</button>
        </div>
        <p class="hint footer">{move || cx.t().footer}</p>
    }
}
