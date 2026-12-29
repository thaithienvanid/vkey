use crate::components::{Announce, Choice, PageHeader, Select};
use crate::dom::{copy_text, event_value};
use crate::icons::IconTools;
use crate::state::use_ctx;
use leptos::prelude::*;
use leptos::task::spawn_local;
use vkey_charset::Charset;

const CHARSETS: [(&str, &str, Charset); 4] = [
    ("unicode", "Unicode (NFC)", Charset::Unicode),
    ("tcvn3", "TCVN3 (ABC)", Charset::Tcvn3),
    ("vni", "VNI-Windows", Charset::VniWindows),
    ("viscii", "VISCII", Charset::Viscii),
];

fn parse(id: &str) -> Charset {
    CHARSETS
        .iter()
        .find(|(own, ..)| *own == id)
        .map_or(Charset::Unicode, |(_, _, cs)| *cs)
}

#[component]
pub fn ToolsPage() -> impl IntoView {
    let ctx = use_ctx();
    let from = RwSignal::new("tcvn3".to_string());
    let to = RwSignal::new("unicode".to_string());
    let input = RwSignal::new(String::new());
    let output = Memo::new(move |_| {
        input.with(|text| vkey_charset::convert(text, parse(&from.get()), parse(&to.get())))
    });
    // The text copied last. The button says so only while it is still the result.
    let copied_text = RwSignal::new(String::new());
    let copied = Memo::new(move |_| {
        copied_text.with(|copied| !copied.is_empty() && output.with(|out| out == copied))
    });
    let options = Signal::derive(|| {
        CHARSETS
            .iter()
            .map(|(id, name, _)| (id.to_string(), name.to_string()))
            .collect::<Vec<Choice>>()
    });

    view! {
        <PageHeader title=ctx.s("nav.tools") />
        <p class="page-intro">{move || ctx.t("tools.desc")}</p>
        <div class="converter-grid">
            <Select
                label=ctx.s("a11y.source_encoding")
                options=options
                value=from
                on_change=move |v| from.set(v)
            />
            <button
                type="button"
                class="btn btn-icon"
                aria-label=move || ctx.t("a11y.swap_encodings")
                title=move || ctx.t("a11y.swap_encodings")
                on:click=move |_| {
                    // Swap the text too, so the result can be converted back.
                    let converted = output.get_untracked();
                    let previous = from.get_untracked();
                    from.set(to.get_untracked());
                    to.set(previous);
                    input.set(converted);
                }
            >
                <IconTools />
            </button>
            <Select
                label=ctx.s("a11y.target_encoding")
                options=options
                value=to
                on_change=move |v| to.set(v)
            />
        </div>
        <p class="row-desc footnote" role="status">
            {move || {
                let (source, target) = (parse(&from.get()), parse(&to.get()));
                let is_lossless = input.with(|text| {
                    output.with(|out| vkey_charset::is_lossless(text, source, out, target))
                });
                if source == target {
                    Some(ctx.t("tools.same"))
                } else {
                    (!is_lossless).then(|| ctx.t("tools.lossy"))
                }
            }}
        </p>

        <label class="section-heading" for="conv-input">
            {move || ctx.t("tools.input")}
        </label>
        <textarea
            id="conv-input"
            class="textarea textarea-tall"
            spellcheck="false"
            placeholder=move || ctx.t("tools.input_ph")
            prop:value=input
            on:input=move |ev| input.set(event_value(&ev))
        ></textarea>

        <div class="section-heading heading-row">
            <label for="conv-output">{move || ctx.t("tools.output")}</label>
            <button
                type="button"
                class="btn btn-sm"
                disabled=move || output.with(String::is_empty)
                on:click=move |_| {
                    let text = output.get_untracked();
                    spawn_local(async move {
                        if copy_text(&text).await {
                            copied_text.set(text);
                        } else {
                            ctx.fail("err.copy", String::new());
                        }
                    });
                }
            >
                {move || ctx.t(if copied.get() { "tools.copied" } else { "tools.copy" })}
            </button>
            <Announce text=Signal::derive(move || {
                if copied.get() { ctx.t("tools.copied").into() } else { String::new() }
            }) />
        </div>
        <textarea id="conv-output" class="textarea textarea-tall" readonly prop:value=output></textarea>
    }
}
