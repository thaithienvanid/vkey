# Golden tables

Each file lists keys and the text they must produce. `crates/engine/tests/golden.rs` runs every `.txt` file here and reports all failures as `file:line`.

```text
@ method=telex style=old,modern     options for the rows below, until the next @ line
tieengs -> tiếng                    keys -> text on screen after the last word is finished
hoanf<bs> -> hòa                    <bs>, <esc> and <nav> (arrow keys, a click) are key presses
# comment
```

- Every row starts in an empty field. Spaces inside keys are typed; spaces around ` -> ` are not.
- `style` takes one or both of `old` and `modern`; a row then runs once per style. The default is both.
- Flags switch options from their defaults: `quick_telex`, `auto_capitalise`, `bracket_shortcuts`, `no_free_tone`, `no_restore`.
- Expected text follows Vietnamese spelling and the rules in [tech-spec.md](../../docs/tech-spec.md), not what the engine does today.
