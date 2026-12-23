use crate::components::{EmptyState, PageHeader, Select};
use crate::dom::event_value;
use crate::state::{Ctx, use_ctx};
use leptos::html;
use leptos::prelude::*;
use smol_str::SmolStr;
use vkey_config::{AppRule, CompositionStrategy, InputMode};

/// Rules match exactly, or by prefix/suffix with one `*` at either end.
fn is_valid_pattern(id: &str) -> bool {
    !id.is_empty()
        && match id.matches('*').count() {
            0 => true,
            1 => id.len() > 1 && (id.starts_with('*') || id.ends_with('*')),
            _ => false,
        }
}

fn add_rule(ctx: Ctx, id: &str, name: Option<&str>) {
    let shown = name.unwrap_or(id).to_string();
    if ctx
        .snapshot
        .with_untracked(|s| s.apps.rules.contains_key(id))
    {
        ctx.notify(untrack(|| ctx.tf("toast.rule_exists", &[("{x}", &shown)])));
        return;
    }
    ctx.update(|s| {
        s.apps.rules.insert(
            SmolStr::new(id),
            AppRule {
                display_name: name.map(SmolStr::new),
                ..AppRule::default()
            },
        );
    });
}

#[component]
pub fn AppsPage() -> impl IntoView {
    let ctx = use_ctx();
    let list = NodeRef::<html::Div>::new();
    let picked = RwSignal::new(String::new());
    let typed = RwSignal::new(String::new());
    let typed_invalid = Memo::new(move |_| {
        typed.with(|t| {
            let t = t.trim();
            !t.is_empty() && !is_valid_pattern(t)
        })
    });
    let ids = Memo::new(move |_| {
        ctx.snapshot
            .with(|s| s.apps.rules.keys().cloned().collect::<Vec<_>>())
    });
    // Apps that already have a rule are not offered again.
    let choices = Signal::derive(move || {
        let apps = ctx.running_apps.get();
        let first = ctx.t(if apps.is_empty() {
            "apps.none_running"
        } else {
            "apps.choose"
        });
        let mut out = vec![(String::new(), first.to_string())];
        out.extend(
            apps.into_iter()
                .filter(|a| ids.with(|ids| !ids.iter().any(|id| *id == a.bundle_id)))
                .map(|a| {
                    let label = if a.name == a.bundle_id {
                        a.name
                    } else {
                        format!("{} ({})", a.name, a.bundle_id)
                    };
                    (a.bundle_id, label)
                }),
        );
        out
    });

    view! {
        <PageHeader title=ctx.s("nav.apps") />
        <p class="page-intro">{move || ctx.t("apps.intro")}</p>
        <div class="field-grid">
            <div class="field">
                <span class="field-label" aria-hidden="true">
                    {move || ctx.t("apps.pick_label")}
                </span>
                <Select
                    label=ctx.s("a11y.running_apps")
                    options=choices
                    value=picked
                    on_change=move |id| picked.set(id)
                />
            </div>
            <button
                type="button"
                class="btn btn-primary"
                disabled=move || picked.with(String::is_empty)
                on:click=move |_| {
                    let id = picked.get_untracked();
                    let name = ctx
                        .running_apps
                        .with_untracked(|apps| {
                            apps.iter().find(|a| a.bundle_id == id).map(|a| a.name.clone())
                        });
                    add_rule(ctx, &id, name.as_deref());
                    picked.set(String::new());
                }
            >
                {move || ctx.t("apps.add")}
            </button>
        </div>
        <form
            class="field-grid"
            on:submit=move |ev| {
                ev.prevent_default();
                let id = typed.get_untracked().trim().to_string();
                if is_valid_pattern(&id) {
                    add_rule(ctx, &id, None);
                    typed.set(String::new());
                }
            }
        >
            <div class="field">
                <label class="field-label" for="app-id">
                    {move || ctx.t("apps.id_label")}
                </label>
                <input
                    id="app-id"
                    class="input"
                    type="text"
                    autocapitalize="none"
                    autocomplete="off"
                    spellcheck="false"
                    aria-invalid=move || typed_invalid.get().to_string()
                    aria-describedby="app-id-error"
                    placeholder=move || {
                        ctx.t(
                            match ctx.platform() {
                                "macos" => "apps.id_ph_macos",
                                "windows" => "apps.id_ph_windows",
                                _ => "apps.id_ph_linux",
                            },
                        )
                    }
                    prop:value=typed
                    on:input=move |ev| typed.set(event_value(&ev))
                />
                <span id="app-id-error" class="field-error" aria-live="polite">
                    {move || typed_invalid.get().then(|| ctx.t("apps.err_wildcard"))}
                </span>
            </div>
            <button
                type="submit"
                class="btn"
                disabled=move || typed.with(|t| !is_valid_pattern(t.trim()))
            >
                {move || ctx.t("apps.add")}
            </button>
        </form>

        <div node_ref=list class="group" tabindex="-1">
            <Show
                when=move || ids.with(|ids| !ids.is_empty())
                fallback=move || {
                    view! { <EmptyState title=ctx.s("apps.empty_title") desc=ctx.s("apps.empty") /> }
                }
            >
                <For each=move || ids.get() key=|id| id.clone() children=move |id| view! { <AppRow id list /> } />
            </Show>
        </div>
        <Show when=move || ids.with(|ids| !ids.is_empty())>
            <p class="row-desc footnote">{move || ctx.t("apps.strat_help")}</p>
        </Show>
    }
}

#[component]
fn AppRow(id: SmolStr, list: NodeRef<html::Div>) -> impl IntoView {
    let ctx = use_ctx();
    let id = StoredValue::new(id);
    let rule = Memo::new(move |_| {
        ctx.snapshot
            .with(|s| s.apps.rules.get(&id.get_value()).cloned())
            .unwrap_or_default()
    });
    let locked = Signal::derive(move || {
        ctx.policy
            .with(|p| p.excluded_apps.iter().any(|a| a.trim() == id.get_value()))
    });
    let title = Memo::new(move |_| {
        rule.with(|r| r.display_name.clone())
            .unwrap_or_else(|| id.get_value())
            .to_string()
    });
    let edit = move |change: &dyn Fn(&mut AppRule)| {
        ctx.update(|s| {
            if let Some(rule) = s.apps.rules.get_mut(&id.get_value()) {
                change(rule);
            }
        });
    };

    view! {
        <div class="row row-wrap">
            <div class="row-label">
                <span class="row-title truncate">{title}</span>
                <span class="row-desc truncate">
                    {move || {
                        if locked.get() {
                            ctx.t("common.managed").to_string()
                        } else if title.with(|t| *t == id.get_value()) {
                            String::new()
                        } else {
                            id.get_value().to_string()
                        }
                    }}
                </span>
            </div>
            <div class="row-actions">
                <Select
                    small=true
                    label=Signal::derive(move || ctx.tf("apps.mode_x", &[("{x}", &title.get())]))
                    disabled=locked
                    options=Signal::derive(move || {
                        [
                            ("auto", "apps.default"),
                            ("vi", "apps.vi"),
                            ("en", "apps.en"),
                            ("excluded", "apps.excluded"),
                        ]
                            .map(|(id, key)| (id.to_string(), ctx.t(key).to_string()))
                            .to_vec()
                    })
                    value=Signal::derive(move || {
                        rule.with(|r| match (r.excluded, r.pinned_mode) {
                            (true, _) => "excluded",
                            (_, Some(InputMode::Vietnamese)) => "vi",
                            (_, Some(InputMode::English)) => "en",
                            _ => "auto",
                        })
                            .to_string()
                    })
                    on_change=move |v| {
                        edit(&|r| {
                            r.excluded = v == "excluded";
                            r.pinned_mode = match v.as_str() {
                                "vi" => Some(InputMode::Vietnamese),
                                "en" => Some(InputMode::English),
                                _ => None,
                            };
                        })
                    }
                />
                <Select
                    small=true
                    label=Signal::derive(move || ctx.tf("apps.strat_x", &[("{x}", &title.get())]))
                    disabled=Signal::derive(move || rule.with(|r| r.excluded))
                    options=Signal::derive(move || {
                        [
                            ("auto", "apps.strat_auto"),
                            ("hidden", "apps.strat_hidden"),
                            ("direct", "apps.strat_direct"),
                        ]
                            .map(|(id, key)| (id.to_string(), ctx.t(key).to_string()))
                            .to_vec()
                    })
                    value=Signal::derive(move || {
                        rule.with(|r| match r.strategy {
                            CompositionStrategy::Auto => "auto",
                            CompositionStrategy::HiddenPreedit => "hidden",
                            CompositionStrategy::DirectReplace => "direct",
                        })
                            .to_string()
                    })
                    on_change=move |v| {
                        edit(&|r| {
                            r.strategy = match v.as_str() {
                                "hidden" => CompositionStrategy::HiddenPreedit,
                                "direct" => CompositionStrategy::DirectReplace,
                                _ => CompositionStrategy::Auto,
                            };
                        })
                    }
                />
                <button
                    type="button"
                    class="btn btn-sm btn-danger"
                    disabled=locked
                    aria-label=move || ctx.tf("apps.remove_x", &[("{x}", &title.get())])
                    on:click=move |_| {
                        // This button is about to disappear: keep keyboard focus in the list.
                        if let Some(list) = list.get_untracked() {
                            let _ = list.focus();
                        }
                        let text = untrack(|| ctx.tf("toast.rule_deleted", &[("{x}", &title.get())]));
                        ctx.update_undoable(
                            text,
                            |s| {
                                s.apps.rules.remove(&id.get_value());
                            },
                        );
                    }
                >
                    {move || ctx.t("apps.remove")}
                </button>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::is_valid_pattern;

    #[test]
    fn wildcards_only_at_one_end() {
        for ok in ["com.apple.Terminal", "com.jetbrains.*", "*.exe"] {
            assert!(is_valid_pattern(ok), "{ok}");
        }
        for bad in ["", "*", "a*b", "*a*"] {
            assert!(!is_valid_pattern(bad), "{bad}");
        }
    }
}
