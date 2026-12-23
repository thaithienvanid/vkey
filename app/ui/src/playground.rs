//! Live preview: the same engine as the installed input method, compiled to WebAssembly.

use crate::dates::format_js_date;
use crate::engine_config::{self, active_method};
use crate::state::use_ctx;
use leptos::html;
use leptos::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use vkey_engine::{Engine, Expansion, Key, Outcome, Part};
use vkey_methods::{MethodSpec, ToneOp};
use web_sys::HtmlInputElement;

fn utf16_to_byte_offset(s: &str, utf16_idx: usize) -> usize {
    let mut utf16 = 0usize;
    for (byte_idx, ch) in s.char_indices() {
        if utf16 >= utf16_idx {
            return byte_idx;
        }
        utf16 += ch.len_utf16();
    }
    s.len()
}

fn byte_to_utf16_offset(s: &str, byte_idx: usize) -> usize {
    s[..byte_idx.min(s.len())].encode_utf16().count()
}

/// The text field, its caret and the engine, kept in step on every key.
struct Field {
    engine: Engine,
    /// Where the caret was after the last key we handled. Anywhere else means it was moved.
    caret: usize,
}

/// Field text split around the selection.
struct Around {
    before: String,
    after: String,
    has_selection: bool,
    caret: usize,
}

impl Around {
    fn read(input: &HtmlInputElement) -> Self {
        let text = input.value();
        let total = text.encode_utf16().count();
        let position = |p: Option<u32>| p.map_or(total, |v| (v as usize).min(total));
        let start = position(input.selection_start().ok().flatten());
        let end = position(input.selection_end().ok().flatten()).max(start);
        Self {
            before: text[..utf16_to_byte_offset(&text, start)].to_string(),
            after: text[utf16_to_byte_offset(&text, end)..].to_string(),
            has_selection: start != end,
            caret: start,
        }
    }
}

impl Field {
    fn write(&mut self, input: &HtmlInputElement, before: &str, after: &str) {
        let text = format!("{before}{after}");
        self.caret = byte_to_utf16_offset(&text, before.len());
        input.set_value(&text);
        let _ = input.set_selection_range(self.caret as u32, self.caret as u32);
    }

    /// Finish the current word the way the input method does when focus or the caret moves.
    fn flush(&mut self, input: &HtmlInputElement) {
        let Some(flush) = self.engine.commit_without_macro() else {
            return;
        };
        let mut around = Around::read(input);
        if flush.edit.is_empty() || around.has_selection || around.caret != self.caret {
            return;
        }
        replace_suffix(&mut around.before, &flush.edit.old, &flush.edit.new);
        self.write(input, &around.before, &around.after);
    }

    fn press(&mut self, input: &HtmlInputElement, key: Key) {
        let mut around = Around::read(input);
        if around.has_selection {
            self.engine.reset();
            if key == Key::Backspace {
                self.write(input, &around.before, &around.after);
                return;
            }
        } else if around.caret != self.caret {
            self.engine.reset();
        }
        let typed = match key {
            Key::Char(ch) | Key::Boundary(ch) => Some(ch),
            _ => None,
        };
        let before = &mut around.before;
        match self.engine.process(key) {
            Outcome::PassThrough => match typed {
                Some(ch) => before.push(ch),
                None if key == Key::Backspace => {
                    before.pop();
                }
                None => {}
            },
            Outcome::Update(edit) => replace_suffix(before, &edit.old, &edit.new),
            Outcome::Commit {
                edit,
                expansion,
                pass_key,
            } => {
                match expansion {
                    Some(exp) => replace_suffix(before, &edit.old, &expand(exp)),
                    None => replace_suffix(before, &edit.old, &edit.new),
                }
                if pass_key && let Some(ch) = typed {
                    before.push(ch);
                }
            }
        }
        self.write(input, &around.before, &around.after);
    }
}

fn replace_suffix(text: &mut String, old: &str, new: &str) {
    if text.ends_with(old) {
        text.truncate(text.len() - old.len());
    }
    text.push_str(new);
}

fn expand(expansion: Expansion) -> String {
    expansion
        .parts
        .into_iter()
        .map(|part| match part {
            Part::Text(t) => t.to_string(),
            Part::Date(fmt) => format_js_date(&js_sys::Date::new_0(), fmt.as_str()),
            // Reading the clipboard would trigger a permission prompt just for a preview.
            Part::Clipboard => "[clipboard]".to_string(),
        })
        .collect()
}

#[component]
pub fn Playground() -> impl IntoView {
    let ctx = use_ctx();
    let engine_config = move || {
        ctx.snapshot.with(|s| {
            ctx.custom_methods
                .with(|c| engine_config::engine_config(s, c))
        })
    };
    let field = Rc::new(RefCell::new(Field {
        engine: Engine::new(untrack(engine_config)),
        caret: 0,
    }));
    let input_ref = NodeRef::<html::Input>::new();
    // Keys of the latest word and what they became. Kept after a space so it can be read.
    let trace = RwSignal::new((String::new(), String::new()));
    let system_ime = RwSignal::new(false);

    Effect::new({
        let field = Rc::clone(&field);
        move |_| field.borrow_mut().engine.set_config(engine_config())
    });

    let flush = {
        let field = Rc::clone(&field);
        move || {
            if let Some(input) = input_ref.get_untracked() {
                field.borrow_mut().flush(&input);
            }
        }
    };
    let on_blur = {
        let flush = flush.clone();
        move |_| flush()
    };

    let key_field = Rc::clone(&field);
    let on_keydown = move |ev: web_sys::KeyboardEvent| {
        // Key code 229 is how browsers report a key an input method is handling (UI Events,
        // section 7.3.1). That may be VKey itself: processing it here too would mark twice.
        if ev.is_composing() || ev.key_code() == 229 {
            key_field.borrow_mut().engine.reset();
            system_ime.set(true);
            return;
        }
        let name = ev.key();
        // AltGr types characters on many layouts and is reported as Ctrl+Alt.
        let alt_gr = ev.get_modifier_state("AltGraph");
        let is_shortcut = ev.meta_key() || ((ev.ctrl_key() || ev.alt_key()) && !alt_gr);
        let mut chars = name.chars();
        let key = match (name.as_str(), chars.next(), chars.next()) {
            _ if is_shortcut => None,
            ("Backspace", ..) => Some(Key::Backspace),
            ("Escape", ..) => Some(Key::Escape),
            (_, Some(ch), None) => Some(Key::Char(ch)),
            _ => None,
        };
        let Some(key) = key else {
            // Modifiers alone do not end the word; Tab, arrows and shortcuts do.
            let is_modifier = matches!(
                name.as_str(),
                "Shift" | "CapsLock" | "AltGraph" | "Control" | "Alt" | "Meta"
            );
            if !is_modifier {
                flush();
            }
            return;
        };
        let Some(input) = input_ref.get_untracked() else {
            return;
        };
        ev.prevent_default();
        system_ime.set(false);
        let mut field = key_field.borrow_mut();
        let starts_word = !field.engine.is_composing();
        field.press(&input, key);
        let shown = field.engine.preview().to_string();
        trace.update(|(keys, out)| match key {
            Key::Char(ch) if !shown.is_empty() => {
                if starts_word {
                    keys.clear();
                }
                keys.push(ch);
                *out = shown;
            }
            // After an edit the keys no longer spell the word.
            Key::Backspace | Key::Escape => {
                keys.clear();
                out.clear();
            }
            _ => {}
        });
    };

    // Paste, cut, drag and system input methods change the text without going through us.
    let on_input = {
        let field = Rc::clone(&field);
        move |_| {
            let mut field = field.borrow_mut();
            field.engine.reset();
            if let Some(input) = input_ref.get_untracked() {
                field.caret = Around::read(&input).caret;
            }
            trace.set(Default::default());
        }
    };

    let on_clear = move |_| {
        let mut field = field.borrow_mut();
        field.engine.reset();
        if let Some(input) = input_ref.get_untracked() {
            field.write(&input, "", "");
            // Focusing runs no handler of ours that borrows the field.
            let _ = input.focus();
        }
        trace.set(Default::default());
    };

    let method = Memo::new(move |_| {
        ctx.snapshot
            .with(|s| ctx.custom_methods.with(|c| active_method(s, c)))
    });
    let placeholder = move || {
        ctx.t(if method.with(|m| m.id == "vni") {
            "typing.try_placeholder_vni"
        } else {
            "typing.try_placeholder"
        })
    };

    view! {
        <section class="try-box" aria-labelledby="try-title">
            <div class="heading-row">
                <h2 class="try-title" id="try-title">
                    {move || ctx.t("typing.try_title")}
                </h2>
                <button type="button" class="btn btn-sm" on:click=on_clear>
                    {move || ctx.t("typing.try_clear")}
                </button>
            </div>
            <input
                node_ref=input_ref
                class="try-input"
                type="text"
                lang="vi"
                autocapitalize="none"
                autocomplete="off"
                spellcheck="false"
                aria-labelledby="try-title"
                aria-describedby="try-hint"
                placeholder=placeholder
                on:keydown=on_keydown
                on:input=on_input
                on:blur=on_blur
            />
            <div class="try-hint" id="try-hint">
                {move || {
                    let (keys, out) = trace.get();
                    if system_ime.get() {
                        ctx.t("typing.try_system_ime").into_any()
                    } else if keys.is_empty() {
                        ctx.t("typing.try_hint").into_any()
                    } else {
                        view! {
                            <span class="try-trace">
                                <span>{ctx.t("typing.try_keys")}</span>
                                <span class="kbd">{keys}</span>
                                <span class="arrow" aria-hidden="true">
                                    "→"
                                </span>
                                <strong>{out}</strong>
                            </span>
                        }
                            .into_any()
                    }
                }}
            </div>
            <details class="details-inline">
                <summary>
                    {move || {
                        format!("{}: {}", ctx.t("typing.cheat"), method.with(|m| m.name.to_string()))
                    }}
                </summary>
                {move || view! { <CheatSheet method=method.get() /> }}
            </details>
        </section>
    }
}

/// Key guide derived from the method itself, so it is also right for custom methods.
#[component]
fn CheatSheet(method: MethodSpec) -> impl IntoView {
    let ctx = use_ctx();
    let marks = [
        ("ă", 'a', method.key_for_breve()),
        ("â", 'a', method.key_for_circumflex('a')),
        ("ê", 'e', method.key_for_circumflex('e')),
        ("ô", 'o', method.key_for_circumflex('o')),
        ("ơ", 'o', method.key_for_horn()),
        ("ư", 'u', method.key_for_horn()),
        ("đ", 'd', method.key_for_stroke()),
    ]
    .into_iter()
    .filter_map(|(out, base, key)| {
        let keys = format!("{base}{}", key?);
        Some(view! {
            <li class="chip">
                <span class="kbd">{keys}</span>
                <strong>{out}</strong>
            </li>
        })
    })
    .collect_view();
    let tones = [
        (ToneOp::Acute, "á", "tone.acute"),
        (ToneOp::Grave, "à", "tone.grave"),
        (ToneOp::Hook, "ả", "tone.hook"),
        (ToneOp::Tilde, "ã", "tone.tilde"),
        (ToneOp::Dot, "ạ", "tone.dot"),
        (ToneOp::Clear, "a", "tone.clear"),
    ]
    .into_iter()
    .filter_map(|(op, out, name)| {
        let key = method.key_for_tone(op)?.to_string();
        Some(view! {
            <li class="chip">
                <span class="kbd">{key}</span>
                <strong>{out}</strong>
                <span class="row-desc">{ctx.t(name)}</span>
            </li>
        })
    })
    .collect_view();
    let undo = method.key_for_tone(ToneOp::Acute).map(|k| {
        let example = format!("a{k} → á, a{k}{k} → a{k}");
        view! { <p class="row-desc">{ctx.tf("typing.cheat_undo", &[("{x}", &example)])}</p> }
    });

    view! {
        <h3 class="field-label">{ctx.t("typing.cheat_marks")}</h3>
        <ul class="chips">{marks}</ul>
        <h3 class="field-label">{ctx.t("typing.cheat_tones")}</h3>
        <ul class="chips">{tones}</ul>
        {undo}
    }
}
