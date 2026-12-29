//! Shows what the engine does with each key: `cargo xtask explain telex 'tieengs<bs>'`.

use vkey_engine::{
    Engine, EngineConfig, Key, Outcome,
    syllable::{self, Letter},
    unicode::{self, Tone},
};
use vkey_methods::MethodSpec;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [method, keys] = &args[..] else {
        return Err("usage: explain <telex|simple_telex|vni> <keys, with <bs> and <esc>>".into());
    };
    let mut engine = Engine::new(EngineConfig {
        method: MethodSpec::builtin(method).ok_or(format!("unknown method {method}"))?,
        ..EngineConfig::default()
    });
    println!("{:<8}{:<24}{:<20}syllable", "key", "edit", "word");
    for (name, key) in parse(keys) {
        let outcome = engine.process(key);
        let edit = match &outcome {
            Outcome::PassThrough => "to the app".to_string(),
            Outcome::Update(edit) => format!("{:?} -> {:?}", edit.old, edit.new),
            Outcome::Commit { edit, .. } if edit.is_empty() => "finish".to_string(),
            Outcome::Commit { edit, .. } => format!("finish, {:?} -> {:?}", edit.old, edit.new),
        };
        let word = engine.preview();
        println!("{name:<8}{edit:<24}{word:<20}{}", describe(word));
    }
    if let Some(end) = engine.commit() {
        let edit = end.edit;
        if edit.is_empty() {
            println!("A space leaves the word as it is.");
        } else {
            println!("A space changes {:?} to {:?}.", edit.old, edit.new);
        }
    }
    Ok(())
}

fn parse(mut keys: &str) -> Vec<(String, Key)> {
    let named = [("<bs>", Key::Backspace), ("<esc>", Key::Escape)];
    let mut out = Vec::new();
    while let Some(ch) = keys.chars().next() {
        if let Some((name, key)) = named.iter().find(|(name, _)| keys.starts_with(name)) {
            out.push((name.to_string(), *key));
            keys = &keys[name.len()..];
        } else {
            out.push((ch.to_string(), Key::Char(ch)));
            keys = &keys[ch.len_utf8()..];
        }
    }
    out
}

/// The parts of the word on screen, as the spelling rules see them.
fn describe(word: &str) -> String {
    let mut tone = Tone::None;
    let mut letters = Vec::new();
    for ch in word.chars() {
        let Some(part) = unicode::decompose(ch) else {
            return "not only letters".into();
        };
        if part.tone != Tone::None {
            tone = part.tone;
        }
        letters.push(Letter {
            base: part.base,
            upper: part.upper,
            mark: part.mark,
            stroked_d: part.stroked_d,
            from_standalone_w: false,
        });
    }
    let Some(parsed) = syllable::parse_and_validate(&letters, tone) else {
        return "no Vietnamese syllable".into();
    };
    let text =
        |from: usize, to: usize| -> String { word.chars().skip(from).take(to - from).collect() };
    let complete = if syllable::is_complete_syllable(&letters, tone) {
        ""
    } else {
        ", incomplete"
    };
    format!(
        "{}|{}|{} {tone:?}{complete}",
        text(0, parsed.vowel_start),
        text(parsed.vowel_start, parsed.vowel_end),
        text(parsed.coda_start, letters.len()),
    )
}
