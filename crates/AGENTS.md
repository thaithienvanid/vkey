# crates/: typing, settings and shared behaviour

Read the root [AGENTS.md](../AGENTS.md) first. The allowed dependencies are in the [technical specification](../docs/tech-spec.md#modules-and-dependencies).

- `engine` is `no_std` and pure: no files, clock, clipboard or system calls. It also runs in WebAssembly.
- Everything here except `config` and `adapter` must work without files.
- Behaviour that all systems share goes into `adapter`, never into one front end.
- A typing fault starts as a row in [`tests/golden`](../tests/golden/README.md) that fails. The expected text follows Vietnamese spelling, not what the engine does today.
- `engine/data/doubled.txt` holds the exceptions to one rule: a repeated key is an undo ([why](../docs/decisions.md#a-repeated-key-is-an-undo-list-only-the-english-doubles)). It is generated: never edit it. Add the word to `tests/corpus/english_words.txt` and run `cargo xtask doubles`.
- Compare paths with file events only after resolving links: macOS reports `/private/etc`, not `/etc`.

```sh
cargo test -p vkey-engine                  # golden tables, corpus, random typing
cargo test -p vkey-adapter -p vkey-config  # shortcut, session, settings, watcher
cargo xtask bench                          # after any change to the engine
```
