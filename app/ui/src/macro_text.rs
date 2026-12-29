//! Plain-text import and export of macro lists.

use smol_str::SmolStr;
use vkey_config::MacroEntry;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportError {
    pub line: usize,
    /// Translation key describing the problem.
    pub reason: &'static str,
}

/// Adds `entry`, or replaces the first one with the same trigger, which is the one that is used.
pub fn upsert(entries: &mut Vec<MacroEntry>, entry: MacroEntry) {
    match entries.iter_mut().find(|m| m.trigger == entry.trigger) {
        Some(existing) => *existing = entry,
        None => entries.push(entry),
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
pub fn import(input: &str) -> Result<Vec<MacroEntry>, ImportError> {
    let input = input.trim_start_matches('\u{feff}');
    let is_toml = |l: &str| l.trim_start().starts_with("[[entries]]");
    let entries = if input.lines().any(is_toml) {
        import_toml(input)?
    } else {
        import_lines(input)?
    };
    // The last definition of a trigger wins, as it would when applied one by one.
    let mut unique = Vec::with_capacity(entries.len());
    for entry in entries {
        upsert(&mut unique, entry);
    }
    Ok(unique)
}

fn import_lines(input: &str) -> Result<Vec<MacroEntry>, ImportError> {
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

/// The format of VKey's own file, read by the same library as in the input method.
fn import_toml(input: &str) -> Result<Vec<MacroEntry>, ImportError> {
    #[derive(serde::Deserialize)]
    struct File {
        entries: Vec<toml::Spanned<MacroEntry>>,
    }
    let line_at = |byte: usize| input[..byte].matches('\n').count() + 1;
    let file: File = toml::from_str(input).map_err(|e| ImportError {
        line: line_at(e.span().map_or(0, |span| span.start)),
        reason: "macros.err_toml",
    })?;
    file.entries
        .into_iter()
        .map(|entry| {
            let line = line_at(entry.span().start);
            let entry = entry.into_inner();
            Ok(MacroEntry {
                enabled: entry.enabled,
                ..checked(&entry.trigger, &entry.expansion, line)?
            })
        })
        .collect()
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

fn checked(trigger: &str, expansion: &str, line: usize) -> Result<MacroEntry, ImportError> {
    let reason = if trigger.is_empty() {
        "macros.err_trigger"
    } else if trigger.chars().any(char::is_whitespace) {
        "macros.err_trigger_space"
    } else if expansion.is_empty() {
        "macros.err_expansion"
    } else {
        return Ok(MacroEntry {
            trigger: SmolStr::new(trigger),
            expansion: SmolStr::new(expansion),
            enabled: true,
        });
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
            .map(|e| (e.trigger.to_string(), e.expansion.to_string()))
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
    fn imports_what_toml_allows() {
        let src = r#"[[entries]] # mine
trigger = "vn" # a comment
expansion = "Vi\u1EC7t # Nam"
enabled = false
[[entries]]
expansion = """
a
b"""
trigger = 'c:\d'
"#;
        let entries = import(src).unwrap();
        assert_eq!(entries[0].expansion, "Việt # Nam");
        assert!(!entries[0].enabled, "a macro that is off stays off");
        assert_eq!(entries[1].trigger, r"c:\d");
        assert_eq!(entries[1].expansion, "a\nb");
        assert!(entries[1].enabled);
    }

    #[test]
    fn reports_faults_in_toml() {
        for (src, line, reason) in [
            (
                "[[entries]]\ntrigger = \"a\"\nexpansion = b\n",
                3,
                "macros.err_toml",
            ),
            ("\n[[entries]]\ntrigger = \"a\"\n", 2, "macros.err_toml"),
            (
                "\n[[entries]]\ntrigger = \"a b\"\nexpansion = \"c\"\n",
                2,
                "macros.err_trigger_space",
            ),
        ] {
            assert_eq!(import(src), Err(ImportError { line, reason }), "{src}");
        }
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
