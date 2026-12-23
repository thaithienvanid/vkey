use serde::Deserialize;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::Path;

#[derive(Deserialize)]
struct RawMethod {
    id: String,
    name: String,
    #[serde(default)]
    standalone_w_to_u_horn: bool,
    #[serde(default)]
    bracket_shortcuts: bool,
    tones: BTreeMap<String, String>,
    marks: RawMarks,
}

#[derive(Deserialize)]
struct RawMarks {
    #[serde(default)]
    circumflex_same_key: Vec<String>,
    #[serde(default)]
    circumflex_keys: Vec<String>,
    #[serde(default)]
    horn_keys: Vec<String>,
    #[serde(default)]
    breve_keys: Vec<String>,
    #[serde(default)]
    stroke_same_key: bool,
    #[serde(default)]
    stroke_keys: Vec<String>,
}

fn char_lit(s: &str) -> char {
    let mut chars = s.chars();
    let c = chars.next().expect("key must be a single character");
    assert!(
        chars.next().is_none(),
        "key must be a single character: {s}"
    );
    c
}

fn tone_variant(s: &str) -> &'static str {
    match s {
        "acute" => "ToneOp::Acute",
        "grave" => "ToneOp::Grave",
        "hook" => "ToneOp::Hook",
        "tilde" => "ToneOp::Tilde",
        "dot" => "ToneOp::Dot",
        "clear" => "ToneOp::Clear",
        other => panic!("unknown tone op: {other}"),
    }
}

fn emit_chars(list: &[String]) -> String {
    let items: Vec<String> = list.iter().map(|s| format!("{:?}", char_lit(s))).collect();
    format!("alloc::vec![{}]", items.join(", "))
}

fn emit_method(fn_name: &str, raw: &RawMethod) -> String {
    let tones: Vec<String> = raw
        .tones
        .iter()
        .map(|(k, v)| format!("({:?}, {})", char_lit(k), tone_variant(v)))
        .collect();

    format!(
        r#"pub fn {fn_name}() -> MethodSpec {{
    MethodSpec {{
        id: smol_str::SmolStr::new_static({id:?}),
        name: smol_str::SmolStr::new_static({name:?}),
        standalone_w_to_u_horn: {standalone_w},
        bracket_shortcuts: {brackets},
        tones: alloc::vec![{tones}],
        marks: MarkRules {{
            circumflex_same_key: {cfx_same},
            circumflex_keys: {cfx_keys},
            horn_keys: {horn_keys},
            breve_keys: {breve_keys},
            stroke_same_key: {stroke_same},
            stroke_keys: {stroke_keys},
        }},
    }}
}}
"#,
        id = raw.id,
        name = raw.name,
        standalone_w = raw.standalone_w_to_u_horn,
        brackets = raw.bracket_shortcuts,
        tones = tones.join(", "),
        cfx_same = emit_chars(&raw.marks.circumflex_same_key),
        cfx_keys = emit_chars(&raw.marks.circumflex_keys),
        horn_keys = emit_chars(&raw.marks.horn_keys),
        breve_keys = emit_chars(&raw.marks.breve_keys),
        stroke_same = raw.marks.stroke_same_key,
        stroke_keys = emit_chars(&raw.marks.stroke_keys),
    )
}

fn main() {
    let out_dir = env::var("OUT_DIR").unwrap();
    let dest_path = Path::new(&out_dir).join("builtin_methods.rs");

    let files = [
        ("telex", "data/telex.toml"),
        ("simple_telex", "data/simple_telex.toml"),
        ("vni", "data/vni.toml"),
    ];

    let mut generated = String::new();
    for (fn_name, path) in files {
        println!("cargo:rerun-if-changed={path}");
        let content = fs::read_to_string(path).expect("failed to read method toml");
        let raw: RawMethod = toml::from_str(&content).expect("invalid method toml");
        generated.push_str(&emit_method(fn_name, &raw));
        generated.push('\n');
    }

    fs::write(&dest_path, generated).unwrap();
}
