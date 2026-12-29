use crate::components::{Announce, EmptyState, PageHeader, ToggleRow};
use crate::dates::format_js_date;
use crate::dom::{copy_text, event_checked, event_value};
use crate::macro_text;
use crate::state::{Ctx, use_ctx};
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use smol_str::SmolStr;
use std::collections::HashMap;
use vkey_config::MacroEntry;
use vkey_engine::{Part, parse_expansion};
use wasm_bindgen::JsCast;

/// Identifies a row even if a hand-edited file defines the same trigger twice.
type RowKey = (SmolStr, usize);

/// The entries with their keys, in order.
fn keyed(entries: &[MacroEntry]) -> impl Iterator<Item = (RowKey, &MacroEntry)> {
    let mut seen = HashMap::<&SmolStr, usize>::new();
    entries.iter().map(move |entry| {
        let next = seen.entry(&entry.trigger).or_default();
        let nth = *next;
        *next += 1;
        ((entry.trigger.clone(), nth), entry)
    })
}

fn find_index(entries: &[MacroEntry], (trigger, nth): &RowKey) -> Option<usize> {
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.trigger == *trigger)
        .nth(*nth)
        .map(|(i, _)| i)
}

/// What an expansion with `{date:...}` inserts right now, or `None` if it has no date.
fn preview(expansion: &str) -> Option<String> {
    let parts = parse_expansion(expansion).parts;
    if !parts.iter().any(|p| matches!(p, Part::Date(_))) {
        return None;
    }
    let now = js_sys::Date::new_0();
    Some(
        parts
            .into_iter()
            .map(|part| match part {
                Part::Text(t) => t.to_string(),
                Part::Date(fmt) => format_js_date(&now, fmt.as_str()),
                Part::Clipboard => "…".to_string(),
            })
            .collect(),
    )
}

/// What the buttons below the form insert.
const PLACEHOLDERS: [(&str, &str); 4] = [
    ("macros.add_date", "{date:%d/%m/%Y}"),
    ("macros.add_iso_date", "{date:%Y-%m-%d}"),
    ("macros.add_time", "{date:%H:%M}"),
    ("macros.add_clipboard", "{clipboard}"),
];

/// The add/edit form, shared with the rows' Edit buttons.
#[derive(Clone, Copy)]
struct Form {
    trigger: RwSignal<String>,
    expansion: RwSignal<String>,
    trigger_input: NodeRef<html::Input>,
    expansion_input: NodeRef<html::Input>,
}

impl Form {
    fn edit(self, entry: &MacroEntry) {
        self.trigger.set(entry.trigger.to_string());
        self.expansion.set(entry.expansion.to_string());
        if let Some(input) = self.expansion_input.get_untracked() {
            let _ = input.focus();
        }
    }

    /// Put `text` in place of the selection of the full text, or at its caret.
    fn insert(self, text: &str) {
        let Some(input) = self.expansion_input.get_untracked() else {
            return;
        };
        let end = input.value().encode_utf16().count() as u32;
        let at = |position: Result<Option<u32>, _>| position.ok().flatten().unwrap_or(end);
        let (start, end) = (at(input.selection_start()), at(input.selection_end()));
        let _ = input.set_range_text_with_start_and_end_and_selection_mode(
            text,
            start,
            end,
            web_sys::SelectionMode::End,
        );
        self.expansion.set(input.value());
        let _ = input.focus();
    }

    fn clear(self) {
        self.trigger.set(String::new());
        self.expansion.set(String::new());
        if let Some(input) = self.trigger_input.get_untracked() {
            let _ = input.focus();
        }
    }
}

#[component]
pub fn MacrosPage() -> impl IntoView {
    let ctx = use_ctx();
    let show_import = RwSignal::new(false);
    let copied = RwSignal::new(false);
    let search = RwSignal::new(String::new());
    let list = NodeRef::<html::Div>::new();
    let form = Form {
        trigger: RwSignal::new(String::new()),
        expansion: RwSignal::new(String::new()),
        trigger_input: NodeRef::new(),
        expansion_input: NodeRef::new(),
    };

    let total = Memo::new(move |_| ctx.snapshot.with(|s| s.macros.entries.len()));
    let rows = Memo::new(move |_| {
        let q = search.get().trim().to_lowercase();
        ctx.snapshot.with(|s| {
            keyed(&s.macros.entries)
                .filter(|(_, e)| {
                    q.is_empty()
                        || e.trigger.to_lowercase().contains(&q)
                        || e.expansion.to_lowercase().contains(&q)
                })
                .map(|(key, _)| key)
                .collect::<Vec<RowKey>>()
        })
    });
    let entries = Memo::new(move |_| {
        ctx.snapshot.with(|s| {
            keyed(&s.macros.entries)
                .map(|(key, entry)| (key, entry.clone()))
                .collect::<HashMap<_, _>>()
        })
    });
    let import_button = NodeRef::<html::Button>::new();
    let close_import = move || {
        show_import.set(false);
        // The focus was in the panel, which is gone.
        if let Some(button) = import_button.get_untracked() {
            let _ = button.focus();
        }
    };

    view! {
        <PageHeader title=ctx.s("nav.macros")>
            <button
                type="button"
                class="btn btn-sm"
                disabled=move || total.get() == 0
                on:click=move |_| {
                    let text = ctx
                        .snapshot
                        .with_untracked(|s| macro_text::export(&s.macros.entries));
                    spawn_local(async move {
                        if copy_text(&text).await {
                            copied.set(true);
                        } else {
                            ctx.fail("err.copy", String::new());
                        }
                    });
                }
            >
                {move || ctx.t(if copied.get() { "macros.exported" } else { "macros.export" })}
            </button>
            <Announce text=Signal::derive(move || {
                if copied.get() { ctx.t("macros.exported").into() } else { String::new() }
            }) />
            <button
                node_ref=import_button
                type="button"
                class="btn btn-sm"
                aria-expanded=move || show_import.get().to_string()
                on:click=move |_| show_import.update(|v| *v = !*v)
            >
                {move || ctx.t("macros.import")}
            </button>
        </PageHeader>

        <Show when=move || show_import.get()>
            <ImportPanel close=close_import />
        </Show>

        <div class="group">
            <ToggleRow
                title=ctx.s("macros.enable")
                desc=ctx.s("macros.enable_desc")
                checked=Signal::derive(move || ctx.snapshot.with(|s| s.macros.enabled))
                on_toggle=move |v| ctx.update(|s| s.macros.enabled = v)
            />
        </div>

        <MacroForm form />

        <Show when=move || { total.get() > 1 }>
            <div class="btn-group list-tools">
                {[(true, "macros.all_on", "toast.macros_on"), (false, "macros.all_off", "toast.macros_off")]
                    .map(|(on, name, done)| {
                        view! {
                            <button
                                type="button"
                                class="btn btn-sm"
                                on:click=move |_| {
                                    ctx.update_undoable(
                                        untrack(|| ctx.t(done).to_string()),
                                        |s| {
                                            for entry in &mut s.macros.entries {
                                                entry.enabled = on;
                                            }
                                        },
                                    );
                                }
                            >
                                {move || ctx.t(name)}
                            </button>
                        }
                    })}
            </div>
        </Show>

        <Show when=move || { total.get() > 5 || !search.with(String::is_empty) }>
            <div class="heading-row list-tools">
                <input
                    class="input"
                    type="search"
                    autocapitalize="none"
                    autocomplete="off"
                    spellcheck="false"
                    aria-label=move || ctx.t("macros.search_ph")
                    placeholder=move || ctx.t("macros.search_ph")
                    prop:value=search
                    on:input=move |ev| search.set(event_value(&ev))
                />
                <span class="row-desc" role="status">
                    {move || ctx.count("macros.count", rows.with(Vec::len))}
                </span>
            </div>
        </Show>

        <div
            node_ref=list
            class="group"
            class:dimmed=move || ctx.snapshot.with(|s| !s.macros.enabled)
            tabindex="-1"
        >
            <Show
                when=move || !rows.with(Vec::is_empty)
                fallback=move || {
                    if total.get() == 0 {
                        view! {
                            <EmptyState
                                title=ctx.s("macros.empty_title")
                                desc=ctx.s("macros.empty")
                            />
                        }
                            .into_any()
                    } else {
                        view! {
                            <EmptyState title=Signal::derive(move || {
                                ctx.tf("macros.no_match", &[("{x}", search.get().trim())])
                            }) />
                        }
                            .into_any()
                    }
                }
            >
                <For
                    each=move || rows.get()
                    key=|key| key.clone()
                    children=move |key| view! { <MacroRow key entries form list /> }
                />
            </Show>
        </div>
    }
}

/// Adds a macro, or replaces the text of an existing one.
#[component]
fn MacroForm(form: Form) -> impl IntoView {
    let ctx = use_ctx();
    let Form {
        trigger, expansion, ..
    } = form;
    let has_space = Memo::new(move |_| trigger.with(|t| t.trim().contains(char::is_whitespace)));
    let exists = Memo::new(move |_| {
        trigger.with(|t| {
            let t = t.trim();
            ctx.snapshot
                .with(|s| s.macros.entries.iter().any(|e| e.trigger == t))
        })
    });
    let ready = Memo::new(move |_| {
        trigger.with(|t| !t.trim().is_empty())
            && !has_space.get()
            && expansion.with(|e| !e.trim().is_empty())
    });
    let message = move || {
        if has_space.get() {
            ctx.t("macros.err_space").to_string()
        } else if let Some(text) = expansion.with(|e| preview(e)) {
            ctx.tf("macros.preview", &[("{x}", &text)])
        } else if exists.get() {
            ctx.tf("macros.replaces", &[("{x}", trigger.get().trim())])
        } else {
            ctx.t("macros.vars").to_string()
        }
    };

    view! {
        <form
            class="macro-add-grid"
            on:submit=move |ev| {
                ev.prevent_default();
                if ready.get_untracked() {
                    let entry = MacroEntry {
                        trigger: SmolStr::new(trigger.get_untracked().trim()),
                        expansion: SmolStr::new(expansion.get_untracked()),
                        enabled: true,
                    };
                    ctx.update(|s| macro_text::upsert(&mut s.macros.entries, entry));
                    form.clear();
                }
            }
        >
            <div class="field">
                <label class="field-label" for="macro-trigger">
                    {move || ctx.t("macros.trigger_label")}
                </label>
                <input
                    node_ref=form.trigger_input
                    id="macro-trigger"
                    class="input"
                    type="text"
                    autocapitalize="none"
                    autocomplete="off"
                    spellcheck="false"
                    aria-invalid=move || has_space.get().to_string()
                    aria-describedby="macro-message"
                    placeholder=move || ctx.t("macros.trigger_ph")
                    prop:value=trigger
                    on:input=move |ev| trigger.set(event_value(&ev))
                />
            </div>
            <div class="field">
                <label class="field-label" for="macro-expansion">
                    {move || ctx.t("macros.exp_label")}
                </label>
                <input
                    node_ref=form.expansion_input
                    id="macro-expansion"
                    class="input"
                    type="text"
                    autocomplete="off"
                    aria-describedby="macro-message"
                    placeholder=move || ctx.t("macros.exp_ph")
                    prop:value=expansion
                    on:input=move |ev| expansion.set(event_value(&ev))
                />
            </div>
            <button type="submit" class="btn btn-primary" disabled=move || !ready.get()>
                {move || ctx.t(if exists.get() { "macros.save" } else { "apps.add" })}
            </button>
            <div class="btn-group" role="group" aria-label=move || ctx.t("macros.placeholders")>
                {PLACEHOLDERS
                    .map(|(name, text)| {
                        view! {
                            <button
                                type="button"
                                class="btn btn-sm"
                                on:click=move |_| form.insert(text)
                            >
                                {move || ctx.t(name)}
                            </button>
                        }
                    })}
            </div>
            <span id="macro-message" class="field-hint" class:field-error=has_space role="status">
                {message}
            </span>
        </form>
    }
}

#[component]
fn MacroRow(
    key: RowKey,
    entries: Memo<HashMap<RowKey, MacroEntry>>,
    form: Form,
    list: NodeRef<html::Div>,
) -> impl IntoView {
    let ctx = use_ctx();
    let name = StoredValue::new(key.0.to_string());
    let key = StoredValue::new(key);
    let index = move |entries: &[MacroEntry]| key.with_value(|k| find_index(entries, k));
    let entry = Memo::new(move |_| key.with_value(|k| entries.with(|all| all.get(k).cloned())));
    // The engine takes the first macro that is on.
    let is_shadowed = Memo::new(move |_| {
        key.with_value(|(trigger, nth)| {
            entries.with(|all| {
                (0..*nth).any(|earlier| {
                    all.get(&(trigger.clone(), earlier))
                        .is_some_and(|e| e.enabled)
                })
            })
        })
    });
    let named = move |ctx: Ctx, key: &'static str| name.with_value(|n| ctx.tf(key, &[("{x}", n)]));

    view! {
        <div class="row row-compact">
            <div class="macro-text">
                <span class="kbd">{name.get_value()}</span>
                <span class="arrow" aria-hidden="true">
                    "→"
                </span>
                <span class="truncate">
                    {move || entry.with(|e| e.as_ref().map(|e| e.expansion.to_string()))}
                </span>
            </div>
            <div class="row-actions">
                <Show when=move || is_shadowed.get()>
                    <span class="pill pill-warn">{move || ctx.t("macros.shadowed")}</span>
                </Show>
                <label class="switch">
                    <input
                        type="checkbox"
                        role="switch"
                        aria-label=move || named(ctx, "macros.toggle_x")
                        prop:checked=move || entry.with(|e| e.as_ref().is_some_and(|e| e.enabled))
                        on:change=move |ev| {
                            let on = event_checked(&ev);
                            ctx.update(|s| {
                                if let Some(i) = index(&s.macros.entries) {
                                    s.macros.entries[i].enabled = on;
                                }
                            });
                        }
                    />
                    <span class="slider"></span>
                </label>
                <button
                    type="button"
                    class="btn btn-sm"
                    aria-label=move || named(ctx, "macros.edit_x")
                    on:click=move |_| {
                        if let Some(e) = entry.get_untracked() {
                            form.edit(&e);
                        }
                    }
                >
                    {move || ctx.t("macros.edit")}
                </button>
                <button
                    type="button"
                    class="btn btn-sm btn-danger"
                    aria-label=move || named(ctx, "macros.delete_x")
                    on:click=move |_| {
                        // This button is about to disappear: keep keyboard focus in the list.
                        if let Some(list) = list.get_untracked() {
                            let _ = list.focus();
                        }
                        let text = untrack(|| named(ctx, "toast.macro_deleted"));
                        ctx.update_undoable(
                            text,
                            |s| {
                                if let Some(i) = index(&s.macros.entries) {
                                    s.macros.entries.remove(i);
                                }
                            },
                        );
                    }
                >
                    {move || ctx.t("macros.delete")}
                </button>
            </div>
        </div>
    }
}

#[component]
fn ImportPanel(close: impl Fn() + Copy + Send + Sync + 'static) -> impl IntoView {
    let ctx = use_ctx();
    let text = RwSignal::new(String::new());
    let file_error = RwSignal::new(false);
    let parsed = Memo::new(move |_| text.with(|t| macro_text::import(t)));
    let count = Memo::new(move |_| parsed.with(|p| p.as_ref().map_or(0, Vec::len)));
    let failed = Memo::new(move |_| file_error.get() || parsed.with(Result::is_err));

    let message = move || {
        if file_error.get() {
            return ctx.t("macros.err_file").to_string();
        }
        parsed.with(|p| match p {
            Err(e) => {
                let line = ctx.tf("macros.err_line", &[("{n}", &e.line.to_string())]);
                format!("{line}{}", ctx.t(e.reason))
            }
            Ok(pairs) if pairs.is_empty() => String::new(),
            Ok(pairs) => {
                let updated = ctx.snapshot.with(|s| {
                    pairs
                        .iter()
                        .filter(|new| s.macros.entries.iter().any(|e| e.trigger == new.trigger))
                        .count()
                });
                ctx.tf(
                    "macros.import_counts",
                    &[
                        ("{x}", &(pairs.len() - updated).to_string()),
                        ("{y}", &updated.to_string()),
                    ],
                )
            }
        })
    };

    let on_file = move |ev: web_sys::Event| {
        let Some(file) = ev
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
            .and_then(|i| i.files())
            .and_then(|f| f.get(0))
        else {
            return;
        };
        spawn_local(async move {
            // A macro list is small; anything bigger is the wrong file.
            let content = if file.size() <= 1_048_576.0 {
                wasm_bindgen_futures::JsFuture::from(file.text())
                    .await
                    .ok()
                    .and_then(|v| v.as_string())
                    // Not UTF-8 text: decoding left replacement characters behind.
                    .filter(|s| !s.contains(['\u{0}', '\u{fffd}']))
            } else {
                None
            };
            file_error.set(content.is_none());
            if let Some(content) = content {
                text.set(content);
            }
        });
    };

    view! {
        <div class="panel">
            <label class="row-desc" for="macro-import">
                {move || ctx.t("macros.import_hint")}
            </label>
            <textarea
                id="macro-import"
                class="textarea mono"
                spellcheck="false"
                aria-invalid=move || failed.get().to_string()
                aria-describedby="macro-import-status"
                placeholder=move || ctx.t("macros.import_ph")
                prop:value=text
                on:input=move |ev| {
                    file_error.set(false);
                    text.set(event_value(&ev));
                }
            ></textarea>
            <div class="heading-row">
                <div class="row-actions">
                    <button
                        type="button"
                        class="btn btn-primary btn-sm"
                        disabled=move || count.get() == 0
                        on:click=move |_| {
                            let Ok(pairs) = parsed.get_untracked() else {
                                return;
                            };
                            ctx.update_undoable(
                                untrack(|| ctx.count("toast.imported", pairs.len())),
                                |s| {
                                    for entry in pairs {
                                        macro_text::upsert(&mut s.macros.entries, entry);
                                    }
                                },
                            );
                            close();
                        }
                    >
                        {move || match count.get() {
                            0 => ctx.t("macros.import_apply0").to_string(),
                            n => ctx.tf("macros.import_apply", &[("{x}", &n.to_string())]),
                        }}
                    </button>
                    <label class="btn btn-sm">
                        <input
                            class="sr-only"
                            type="file"
                            accept=".txt,.toml,text/plain"
                            on:change=on_file
                        />
                        {move || ctx.t("macros.import_file")}
                    </label>
                    <button type="button" class="btn btn-sm" on:click=move |_| close()>
                        {move || ctx.t("common.cancel")}
                    </button>
                </div>
                <span
                    id="macro-import-status"
                    class="field-hint"
                    class:field-error=failed
                    role="status"
                >
                    {message}
                </span>
            </div>
        </div>
    }
}
