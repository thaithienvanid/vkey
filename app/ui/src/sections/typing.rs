use crate::components::{PageHeader, Row, Segmented, Select, ToggleRow};
use crate::playground::Playground;
use crate::state::use_ctx;
use leptos::prelude::*;
use smol_str::SmolStr;
use vkey_config::{ToggleHotkey, ToneStyle};

const HOTKEYS: [(&str, ToggleHotkey); 4] = [
    ("ctrl_shift_tap", ToggleHotkey::CtrlShiftTap),
    ("option_z", ToggleHotkey::OptionZ),
    ("ctrl_option_v", ToggleHotkey::CtrlOptionV),
    ("disabled", ToggleHotkey::Disabled),
];

#[component]
pub fn TypingPage() -> impl IntoView {
    let ctx = use_ctx();
    let config = move |read: fn(&vkey_config::AppConfig) -> bool| {
        Signal::derive(move || ctx.snapshot.with(|s| read(&s.config)))
    };
    let method_locked = Signal::derive(move || ctx.policy.with(|p| p.locked_method.is_some()));

    let methods = Signal::derive(move || {
        let mut all = vec![
            ("telex".to_string(), "Telex".to_string()),
            ("simple_telex".to_string(), "Simple Telex".to_string()),
            ("vni".to_string(), "VNI".to_string()),
        ];
        ctx.custom_methods.with(|custom| {
            all.extend(
                custom
                    .iter()
                    .map(|m| (m.id.to_string(), m.name.to_string())),
            );
        });
        all
    });

    let hotkey = move || ctx.snapshot.with(|s| s.config.toggle_hotkey);
    let hotkey_desc = Signal::derive(move || {
        let current = hotkey();
        let label = ctx.hotkey_label(current);
        // Without the symbols, the name reads naturally inside a sentence.
        let name = label.split(" (").next().unwrap_or(label);
        let key = match current {
            ToggleHotkey::CtrlShiftTap => "typing.hotkey_desc_tap",
            ToggleHotkey::Disabled => "typing.hotkey_desc_off",
            _ => "typing.hotkey_desc_chord",
        };
        ctx.tf(key, &[("{x}", name)])
    });

    view! {
        <PageHeader title=ctx.s("nav.typing") />
        <div class="group">
            <Row
                title=ctx.s("typing.method")
                desc=Signal::derive(move || {
                    ctx.t(if method_locked.get() { "common.managed" } else { "typing.method_desc" })
                        .to_string()
                })
            >
                <Segmented
                    label=ctx.s("typing.method")
                    options=methods
                    value=Signal::derive(move || ctx.snapshot.with(|s| s.config.method.to_string()))
                    disabled=method_locked
                    on_change=move |id: String| ctx.update(|s| s.config.method = SmolStr::new(id))
                />
            </Row>
            <Row title=ctx.s("typing.tone") desc=ctx.s("typing.tone_desc")>
                <Segmented
                    label=ctx.s("typing.tone")
                    options=Signal::derive(move || {
                        vec![
                            ("old".to_string(), ctx.t("typing.tone_old").to_string()),
                            ("modern".to_string(), ctx.t("typing.tone_modern").to_string()),
                        ]
                    })
                    value=Signal::derive(move || {
                        match ctx.snapshot.with(|s| s.config.tone_style) {
                            ToneStyle::Old => "old".to_string(),
                            ToneStyle::Modern => "modern".to_string(),
                        }
                    })
                    on_change=move |id: String| {
                        ctx.update(|s| {
                            s.config.tone_style = if id == "modern" {
                                ToneStyle::Modern
                            } else {
                                ToneStyle::Old
                            };
                        })
                    }
                />
            </Row>
            <div class="row examples">
                {[
                    (ToneStyle::Old, "typing.tone_old", "hòa · thúy · khỏe"),
                    (ToneStyle::Modern, "typing.tone_modern", "hoà · thuý · khoẻ"),
                ]
                    .map(|(style, name, words)| {
                        let is_chosen = move || {
                            ctx.snapshot.with(|s| s.config.tone_style == style)
                        };
                        view! {
                            <div class="example" class:active=is_chosen>
                                <span class="row-desc">{move || ctx.t(name)}</span>
                                <span class="example-words" lang="vi">
                                    {words}
                                </span>
                            </div>
                        }
                    })}
            </div>
            <Row title=ctx.s("typing.hotkey") desc=hotkey_desc>
                <Select
                    label=ctx.s("typing.hotkey")
                    options=Signal::derive(move || {
                        HOTKEYS
                            .iter()
                            .map(|(id, hk)| (id.to_string(), ctx.hotkey_label(*hk).to_string()))
                            .collect()
                    })
                    value=Signal::derive(move || {
                        let current = hotkey();
                        HOTKEYS
                            .iter()
                            .find(|(_, hk)| *hk == current)
                            .map_or(String::new(), |(id, _)| id.to_string())
                    })
                    on_change=move |id| {
                        if let Some((_, hk)) = HOTKEYS.iter().find(|(own, _)| *own == id) {
                            ctx.update(|s| s.config.toggle_hotkey = *hk);
                        }
                    }
                />
            </Row>
        </div>

        <Playground />

        <details class="disclosure">
            <summary>{move || ctx.t("typing.advanced")}</summary>
            <div class="group">
                <ToggleRow
                    title=ctx.s("typing.free_tone")
                    desc=ctx.s("typing.free_tone_desc")
                    checked=config(|c| c.free_tone_placement)
                    on_toggle=move |v| ctx.update(|s| s.config.free_tone_placement = v)
                />
                <ToggleRow
                    title=ctx.s("typing.brackets")
                    desc=ctx.s("typing.brackets_desc")
                    checked=config(|c| c.bracket_shortcuts)
                    on_toggle=move |v| ctx.update(|s| s.config.bracket_shortcuts = v)
                />
                <ToggleRow
                    title=ctx.s("typing.caret_badge")
                    desc=ctx.s("typing.caret_badge_desc")
                    checked=config(|c| c.show_caret_badge)
                    on_toggle=move |v| ctx.update(|s| s.config.show_caret_badge = v)
                />
                <ToggleRow
                    title=ctx.s("typing.underline")
                    desc=ctx.s("typing.underline_desc")
                    checked=config(|c| c.show_underline)
                    on_toggle=move |v| ctx.update(|s| s.config.show_underline = v)
                >
                    <span class="example-words" aria-hidden="true" lang="vi">
                        "xin "
                        <span class:underlined=config(|c| c.show_underline)>"chào"</span>
                        <span class="caret"></span>
                    </span>
                </ToggleRow>
            </div>
        </details>
    }
}
