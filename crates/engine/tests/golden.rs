//! Runs every table in `tests/golden`; the format is described in its README. With `VKEY_BLESS=1` it
//! writes today's results into the tables instead of comparing them.

mod common;

use common::{Field, data_lines, report, split_row};
use std::path::Path;
use vkey_engine::{Engine, EngineConfig, Key, ToneStyle};
use vkey_methods::MethodSpec;

/// One engine configuration per tone style named on an `@` line.
fn configs(options: &str) -> Result<Vec<EngineConfig>, String> {
    let mut cfg = EngineConfig::default();
    let mut styles = vec![ToneStyle::Old, ToneStyle::Modern];
    for option in options.split_whitespace() {
        match option.split_once('=') {
            Some(("method", id)) => {
                cfg.method = MethodSpec::builtin(id).ok_or(format!("unknown method {id}"))?;
            }
            Some(("style", names)) => {
                styles = names
                    .split(',')
                    .map(|name| match name {
                        "old" => Ok(ToneStyle::Old),
                        "modern" => Ok(ToneStyle::Modern),
                        _ => Err(format!("unknown style {name}")),
                    })
                    .collect::<Result<_, _>>()?;
            }
            None if option == "quick_telex" => cfg.quick_telex = true,
            None if option == "auto_capitalise" => cfg.auto_capitalise = true,
            None if option == "bracket_shortcuts" => cfg.bracket_shortcuts = true,
            None if option == "no_free_tone" => cfg.free_tone_placement = false,
            None if option == "no_restore" => cfg.restore_non_vietnamese = false,
            _ => return Err(format!("unknown option {option}")),
        }
    }
    Ok(styles
        .into_iter()
        .map(|tone_style| EngineConfig {
            tone_style,
            ..cfg.clone()
        })
        .collect())
}

fn parse_keys(mut keys: &str) -> Vec<Key> {
    let named = [
        ("<bs>", Key::Backspace),
        ("<esc>", Key::Escape),
        ("<nav>", Key::Nav),
    ];
    let mut out = Vec::new();
    while let Some(ch) = keys.chars().next() {
        if let Some((name, key)) = named.iter().find(|(name, _)| keys.starts_with(name)) {
            out.push(*key);
            keys = &keys[name.len()..];
        } else {
            out.push(Key::Char(ch));
            keys = &keys[ch.len_utf8()..];
        }
    }
    out
}

#[test]
fn golden_tables() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "txt"))
        .collect();
    files.sort();

    let bless = std::env::var("VKEY_BLESS").is_ok_and(|value| value == "1");
    let mut checked = 0;
    let mut failures = Vec::new();
    for path in &files {
        let name = path.file_name().unwrap().to_string_lossy();
        let mut engines: Vec<Engine> = Vec::new();
        let table = std::fs::read_to_string(path).unwrap();
        let mut blessed: Vec<String> = table.lines().map(String::from).collect();
        for (line_no, line) in data_lines(&table) {
            let at = format!("tests/golden/{name}:{line_no}");
            if let Some(options) = line.strip_prefix("@ ") {
                engines = configs(options)
                    .unwrap_or_else(|e| panic!("{at}: {e}"))
                    .into_iter()
                    .map(Engine::new)
                    .collect();
                continue;
            }
            let (keys, expected) =
                split_row(line).unwrap_or_else(|| panic!("{at}: expected `keys -> text`"));
            assert!(!engines.is_empty(), "{at}: no `@` line above this row");
            let mut results = Vec::new();
            for engine in &mut engines {
                engine.reset();
                let mut field = Field::default();
                for key in parse_keys(keys) {
                    field.press(engine, key);
                }
                field.finish(engine);
                checked += 1;
                if bless {
                    results.push(field.text);
                    continue;
                }
                if field.text != expected {
                    failures.push(format!(
                        "{at}: {keys} -> {} (want {expected}, {:?} style)",
                        field.text,
                        engine.config().tone_style
                    ));
                }
            }
            results.dedup();
            match &results[..] {
                [] => {}
                [result] if result.is_empty() => blessed[line_no - 1] = format!("{keys} ->"),
                [result] => blessed[line_no - 1] = format!("{keys} -> {result}"),
                _ => failures.push(format!("{at}: {keys} differs between the tone styles")),
            }
        }
        if bless {
            std::fs::write(path, blessed.join("\n") + "\n").unwrap();
        }
    }
    report("golden rows", checked, &failures);
    assert!(checked > 400, "only {checked} golden rows ran");
}
