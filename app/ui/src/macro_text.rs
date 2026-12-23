//! Plain-text import and export of macro lists.

use smol_str::SmolStr;
use vkey_config::MacroEntry;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportError {
    pub line: usize,
    /// Translation key describing the problem.
    pub reason: &'static str,
}

type Pair = (SmolStr, SmolStr);

pub fn upsert(entries: &mut Vec<MacroEntry>, trigger: SmolStr, expansion: SmolStr) {
    if let Some(existing) = entries.iter_mut().find(|m| m.trigger == trigger) {
        existing.expansion = expansion;
        existing.enabled = true;
    } else {
        entries.push(MacroEntry {
            trigger,
            expansion,
            enabled: true,
        });
    }
}

/// One `trigger = expansion` line per macro. Values that a plain line cannot carry are quoted.
pub fn export(entries: &[MacroEntry]) -> String {
    let mut out = String::from("# VKey macros: short = full text\n");
    for entry in entries {
        let trigger = &entry.trigger;
        if trigger.contains(['=', '"']) || trigger.starts_with(['#', ';', '\'']) {
            out.push_str(&quote(trigger));
        } else {
            out.push_str(trigger);
        }
        out.push_str(" = ");
        let expansion = &entry.expansion;
        if expansion.contains(['\n', '\r'])
            || expansion.trim() != expansion.as_str()
            || expansion.starts_with(['"', '\''])
        {
            out.push_str(&quote(expansion));
        } else {
            out.push_str(expansion);
        }
        out.push('\n');
    }
    out
}

/// Accepts VKey lines (`vn = Việt Nam`), UniKey/EVKey/OpenKey exports (`vn:Việt Nam`) and the
/// entries of a `macros.toml`.
pub fn import(input: &str) -> Result<Vec<Pair>, ImportError> {
    let input = input.trim_start_matches('\u{feff}');
    let pairs = if input.lines().any(|l| l.trim() == "[[entries]]") {
        import_toml(input)?
    } else {
        import_lines(input)?
    };
    // The last definition of a trigger wins, as it would when applied one by one.
    let mut unique: Vec<Pair> = Vec::with_capacity(pairs.len());
    for (trigger, expansion) in pairs {
        match unique.iter_mut().find(|(t, _)| *t == trigger) {
            Some(existing) => existing.1 = expansion,
            None => unique.push((trigger, expansion)),
        }
    }
    Ok(unique)
}

fn import_lines(input: &str) -> Result<Vec<Pair>, ImportError> {
    let mut pairs = Vec::new();
    // UniKey-family files start with a `;` header and always separate with a colon, so a `=`
    // inside their text is content.
    let colon_only = input
        .lines()
        .find(|l| !l.trim().is_empty())
        .is_some_and(|l| l.trim_start().starts_with(';'));
    for (idx, raw) in input.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        let split = if colon_only {
            line.split_once(':')
        } else {
            split_quoted(line)
                .or_else(|| line.split_once('='))
                .or_else(|| line.split_once(':'))
        };
        let (left, right) = split.ok_or(ImportError {
            line: idx + 1,
            reason: "macros.err_format",
        })?;
        pairs.push(if colon_only {
            checked(left.trim(), right.trim(), idx + 1)?
        } else {
            checked(&unquote(left), &unquote(right), idx + 1)?
        });
    }
    Ok(pairs)
}

fn import_toml(input: &str) -> Result<Vec<Pair>, ImportError> {
    let mut pairs = Vec::new();
    let mut trigger: Option<String> = None;
    let mut expansion: Option<String> = None;
    let last = input.lines().count();
    for (idx, raw) in input.lines().enumerate() {
        let line = raw.trim();
        if line == "[[entries]]" {
            if let (Some(t), Some(e)) = (trigger.take(), expansion.take()) {
                pairs.push(checked(&t, &e, idx)?);
            }
        } else if !line.starts_with('#')
            && let Some((key, value)) = line.split_once('=')
        {
            match key.trim() {
                "trigger" => trigger = Some(unquote(value)),
                "expansion" => expansion = Some(unquote(value)),
                _ => {}
            }
        }
    }
    if let (Some(t), Some(e)) = (trigger, expansion) {
        pairs.push(checked(&t, &e, last)?);
    }
    Ok(pairs)
}

/// Split `"a=b" = text` after its closing quote.
fn split_quoted(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix('"')?;
    let mut escaped = false;
    for (i, c) in rest.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => {
                let (left, right) = line.split_at(i + 2);
                return Some((left, right.trim_start().strip_prefix('=')?));
            }
            _ => {}
        }
    }
    None
}

fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        return s[1..s.len() - 1].to_string();
    }
    if s.len() < 2 || !s.starts_with('"') || !s.ends_with('"') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut chars = s[1..s.len() - 1].chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

fn checked(trigger: &str, expansion: &str, line: usize) -> Result<Pair, ImportError> {
    let reason = if trigger.is_empty() {
        "macros.err_trigger"
    } else if trigger.chars().any(char::is_whitespace) {
        "macros.err_trigger_space"
    } else if expansion.is_empty() {
        "macros.err_expansion"
    } else {
        return Ok((SmolStr::new(trigger), SmolStr::new(expansion)));
    };
    Err(ImportError { line, reason })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(input: &str) -> Vec<(String, String)> {
        import(input)
            .unwrap()
            .into_iter()
            .map(|(t, e)| (t.to_string(), e.to_string()))
            .collect()
    }

    #[test]
    fn export_round_trips_awkward_values() {
        let entries: Vec<MacroEntry> = [
            ("vn", "Việt Nam"),
            ("a=b", "x = y"),
            ("#tag", "hash"),
            ("sig", "Trân trọng,\n\"Bình\"  "),
            ("path", "C:\\new"),
        ]
        .into_iter()
        .map(|(t, e)| MacroEntry {
            trigger: t.into(),
            expansion: e.into(),
            enabled: true,
        })
        .collect();
        let expected: Vec<_> = entries
            .iter()
            .map(|e| (e.trigger.to_string(), e.expansion.to_string()))
            .collect();
        assert_eq!(pairs(&export(&entries)), expected);
    }

    #[test]
    fn imports_unikey_files() {
        let src = "\u{feff};DO NOT DELETE THIS LINE*** version=1 ***\nvn:Việt Nam\r\nurl:https://a.vn/?x=1\n";
        assert_eq!(
            pairs(src),
            [
                ("vn".to_string(), "Việt Nam".to_string()),
                ("url".to_string(), "https://a.vn/?x=1".to_string()),
            ]
        );
    }

    #[test]
    fn imports_toml_and_keeps_the_last_duplicate() {
        let src = "version = 1\n[[entries]]\ntrigger = \"a\"\nexpansion = \"1\"\n[[entries]]\ntrigger = \"a\"\nexpansion = \"2\"\n";
        assert_eq!(pairs(src), [("a".to_string(), "2".to_string())]);
    }

    #[test]
    fn reports_the_failing_line() {
        assert_eq!(
            import("vn = Việt Nam\n\nnonsense"),
            Err(ImportError {
                line: 3,
                reason: "macros.err_format"
            })
        );
        assert_eq!(
            import("a b = c").unwrap_err().reason,
            "macros.err_trigger_space"
        );
        assert_eq!(import("a =").unwrap_err().reason, "macros.err_expansion");
    }
}
