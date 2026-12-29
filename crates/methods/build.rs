//! Turns `data/*.toml` into Rust code, so that the engine needs no TOML parser.

extern crate alloc;

#[path = "src/parse.rs"]
mod parse;
#[path = "src/spec.rs"]
mod spec;

use spec::MethodSpec;
use std::path::Path;
use std::{env, fs};

fn emit_method(fn_name: &str, method: &MethodSpec) -> String {
    let marks = &method.marks;
    let tones: Vec<String> = method
        .tones
        .iter()
        .map(|(key, op)| format!("({key:?}, ToneOp::{op:?})"))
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
            circumflex_same_key: alloc::vec!{cfx_same:?},
            circumflex_keys: alloc::vec!{cfx_keys:?},
            horn_keys: alloc::vec!{horn_keys:?},
            breve_keys: alloc::vec!{breve_keys:?},
            stroke_same_key: {stroke_same},
            stroke_keys: alloc::vec!{stroke_keys:?},
        }},
    }}
}}
"#,
        id = method.id.as_str(),
        name = method.name.as_str(),
        standalone_w = method.standalone_w_to_u_horn,
        brackets = method.bracket_shortcuts,
        tones = tones.join(", "),
        cfx_same = marks.circumflex_same_key,
        cfx_keys = marks.circumflex_keys,
        horn_keys = marks.horn_keys,
        breve_keys = marks.breve_keys,
        stroke_same = marks.stroke_same_key,
        stroke_keys = marks.stroke_keys,
    )
}

fn main() {
    let generated: String = ["telex", "simple_telex", "vni"]
        .iter()
        .map(|name| {
            let path = format!("data/{name}.toml");
            println!("cargo:rerun-if-changed={path}");
            let source = fs::read_to_string(&path).expect("failed to read method toml");
            let method = MethodSpec::from_toml(&source).expect("invalid method toml");
            emit_method(name, &method) + "\n"
        })
        .collect();
    for file in ["src/parse.rs", "src/spec.rs"] {
        println!("cargo:rerun-if-changed={file}");
    }
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("builtin_methods.rs");
    fs::write(out, generated).unwrap();
}
