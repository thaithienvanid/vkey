//! Try the engine in a terminal: type a line, see what vkey would produce.
//!
//!     cargo run -p vkey-engine --example repl            # Telex
//!     cargo run -p vkey-engine --example repl -- vni     # VNI
//!
//! In the input, `<` stands for Backspace and `~` for Esc.

use std::io::{self, BufRead, Write};
use vkey_engine::{Engine, EngineConfig, Key, MethodKind, Outcome};

fn main() {
    let method = match std::env::args().nth(1).as_deref() {
        Some("vni") => MethodKind::Vni,
        Some("simple") => MethodKind::SimpleTelex,
        _ => MethodKind::Telex,
    };
    let mut engine = Engine::new(EngineConfig {
        method,
        ..EngineConfig::default()
    });
    println!("vkey {method:?}. Type a line; `<` is Backspace, `~` is Esc. Ctrl-D quits.");
    let stdin = io::stdin();
    loop {
        print!("> ");
        io::stdout().flush().ok();
        let mut line = String::new();
        if stdin.lock().read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let mut out = String::new();
        for c in line.trim_end_matches('\n').chars() {
            let key = match c {
                '<' => Key::Backspace,
                '~' => Key::Escape,
                c => Key::Char(c),
            };
            match engine.process(key) {
                Outcome::PassThrough => match key {
                    Key::Char(c) => out.push(c),
                    Key::Backspace => {
                        out.pop();
                    }
                    _ => {}
                },
                Outcome::Update(_) => {}
                Outcome::Commit { text, pass_key, .. } => {
                    out.push_str(&text);
                    if let (true, Key::Char(c)) = (pass_key, key) {
                        out.push(c);
                    }
                }
            }
        }
        if let Some(word) = engine.commit() {
            out.push_str(&word);
        }
        println!("{out}");
    }
}
