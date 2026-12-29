# Contributing to VKey

Thank you for helping. [docs/](docs/README.md) lists all documents; start with the [technical specification](docs/tech-spec.md).

## Rules

1. **Specification first.** Write down what changes in [docs/](docs/README.md), then a failing test, then the code ([steps](#develop-and-merge)).
2. **No network access from an input method.** CI enforces it ([how](docs/security.md#claims-and-how-to-check-them)).
3. **Only documented system interfaces.** No keyboard hooks, no permission needed to type, and no workarounds for single apps. What a system or app does not allow is listed in [platforms.md](docs/platforms.md).
4. **Respect the module boundaries.** They are in the [technical specification](docs/tech-spec.md#modules-and-dependencies). Typing behaviour belongs in `crates/engine` or `crates/adapter`, not in a front end.
5. **Fast.** A key takes under 50 µs in the engine (p99).
6. **Never log or store typed text.**
7. **The settings app is usable by keyboard and screen reader**, in Vietnamese and English.

## Set up

- Rust 1.92 or later, with the WebAssembly target. On a Mac, release builds also need the target of the other processor (`x86_64-apple-darwin` or `aarch64-apple-darwin`). The rest are only for `cargo xtask check-cross`, which checks other systems ([more](platforms/AGENTS.md#checking-other-systems-from-linux)):

  ```sh
  rustup target add wasm32-unknown-unknown
  rustup target add x86_64-unknown-linux-gnu x86_64-pc-windows-msvc i686-pc-windows-msvc
  ```

- [Trunk](https://trunkrs.dev/) for the settings interface:

  ```sh
  cargo install --locked trunk
  ```

- **macOS 14 or later:** Xcode Command Line Tools. **Windows:** MSVC Build Tools and, for the installer, `cargo install --locked tauri-cli`. **Linux:** `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `cmake`, `extra-cmake-modules`, `libfcitx5core-dev`, `fcitx5-modules-dev` and `dpkg-dev`.

## Commands

```sh
cargo xtask check                     # versions, formatting, Clippy, tests; before every push
cargo xtask check --fast              # the same without the English dictionary, while you work
cargo xtask check-cross               # Clippy for Linux and Windows from another system
cargo xtask verify --release          # everything, including bundles and signatures (macOS)
cargo xtask bench                     # engine speed and memory allocations
cargo xtask explain telex 'tieengs'   # what the engine does with each key; <bs> and <esc> work too
cargo xtask doubles                   # after adding an English word to the corpus

cargo xtask build-dmg --release       # packages: macOS
cargo xtask build-windows --release   #           Windows
cargo xtask build-linux --release     #           Linux

cargo xtask install-all --release     # install a local build on macOS
cargo xtask uninstall --purge         # remove it, with its settings

cargo xtask bump-version 1.2.3        # set the version in every file
```

Each test suite and how to run it is in the [test plan](docs/test-plan.md#automated-tests).

| Variable | Effect |
| --- | --- |
| `VKEY_OFFLINE=1` | Build without network access |
| `VKEY_SIGN_IDENTITY` | Sign macOS builds with this certificate instead of ad hoc |
| `VKEY_BLESS=1` | `cargo test -p vkey-engine --test golden` writes today's results into the tables. Read every changed row before you commit it |

rust-analyzer finds only the workspace at the root. To work on the settings app too, tell it about the other two, for example in `.vscode/settings.json`:

```json
{ "rust-analyzer.linkedProjects": ["Cargo.toml", "app/src-tauri/Cargo.toml", "app/ui/Cargo.toml"] }
```

## Develop and merge

1. Create a branch from `main`.
2. Write the specification first, in a commit of its own: what VKey must do in [product.md](docs/product.md), how in [tech-spec.md](docs/tech-spec.md) or [platforms.md](docs/platforms.md), and how it is confirmed in [test-plan.md](docs/test-plan.md). A choice that is hard to reverse goes into [decisions.md](docs/decisions.md). A fix that only makes the code do what is already written needs no change here.
3. Add a test that fails, then the implementation that makes it pass. For typing, the test is a row in [`tests/golden`](tests/golden/README.md). What cannot be tested automatically becomes an item of the [release checklist](docs/test-plan.md#release-checklist).
4. If the implementation shows that the specification is wrong, correct the specification before the code. A requirement counts as *Met* only with evidence, otherwise as *Unconfirmed*.
5. Try changes to a macOS or Windows front end on a real machine, and say which apps you used.
6. Explain every new dependency. If its licence has to be added to `deny.toml`, say which crate needs it.
7. List user-visible changes under *Unreleased* in `CHANGELOG.md`.
8. Run `cargo xtask check`, open a pull request and fill in the template.
9. Merge when all CI jobs pass and every conversation is resolved. GitHub does not enforce the CI result, so check it.

To undo a merged change, open a pull request with `git revert <commit>`.

## Common changes

Look for an existing example of the same kind and follow it. [Where to find it](docs/tech-spec.md#where-to-find-it) lists the files by topic.

**Fix a typing fault**

1. Reproduce it as a row in `tests/golden`, and see it fail with `cargo test -p vkey-engine --test golden`. Mind the `@` line above: it sets the method and options for the rows below. If the row passes, the engine is not at fault: look at the session, then at the front end.
2. If the [editing rules](docs/tech-spec.md#editing-rules) allow the present result, correct them first.
3. Fix `crates/engine` and run its whole suite: a rule that helps one word often breaks another.
4. If `telex_conflicts.txt` changes, update the numbers under [Accuracy](docs/test-plan.md#accuracy).

**Add a setting**

1. Describe it in [tech-spec.md](docs/tech-spec.md#settings-app), with its default.
2. `crates/config/src/schema.rs`: the field and default in `AppConfig`, and the mapping to the engine if the engine needs it. Files written before the setting existed must still load.
3. `crates/engine` or `crates/adapter`: the behaviour. For an engine option also the flag in `crates/engine/tests/golden.rs`, a table row, and `stateful.rs` next to it.
4. `app/ui/src/sections/`: the control. `app/ui/src/i18n.rs`: both languages. `app/ui/tests/harness.mjs`: the default in the fake backend.

**Change the behaviour of all systems.** Change `TypingSession` and test it there. Touch a front end only if it has to report or carry out something new, and then all four. The [notes on front ends](platforms/AGENTS.md) list the traps of each system.

**Change the macOS installation.** File operations belong in `install_ime.sh`, which has a test that also runs on Linux; calls to the system belong in `tis_bridge.m`. Read [the notes on macOS](docs/tech-spec.md#front-ends) first, and add what needs a real Mac to the release checklist.

**Update dependencies.** Latest *stable* versions only; `cargo search` can show a pre-release. Update all three lock files and the versions in `.github/workflows`, compile for every system ([how](platforms/AGENTS.md#checking-other-systems-from-linux)), and run `cargo deny check`. The [weekly updates](docs/operations.md#update-dependencies) come by themselves.

## Licence

By contributing, you agree that your contributions are licensed under MIT OR Apache-2.0.
