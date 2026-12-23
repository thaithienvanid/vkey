# app/: the settings app

Read the root [AGENTS.md](../AGENTS.md) first. `src-tauri` is the backend (files, installation, update check), `ui` the interface in Leptos. Both are Cargo workspaces of their own, so `cargo … --workspace` at the root does not cover them.

- Every text needs English and Vietnamese in `ui/src/i18n.rs`; it does not compile otherwise.
- Everything must work by keyboard and screen reader. `ui/tests/smoke.mjs` checks this.
- `ImeErrorCode` exists twice, in `src-tauri/src/main.rs` and `ui/src/tauri_bridge.rs`. Change both.
- Installation reports what the system really did. Never return success because no call failed; query the status again. On macOS, select VKey only through `select_if_engine_starts`.
- On macOS, `TISEnableInputSource` can return `noErr` without effect, and it can open System Settings, so do not call it to find out the state. Text Input Source calls must run on the main thread, and the news arrives through its run loop: wait on another thread.
- Do not write to the preference files of macOS to add VKey. The formats are not documented, and it goes around the consent of the user.
- Never stop `imklaunchagent`, and replace the files inside the installed bundle, not the bundle ([why](../docs/tech-spec.md#macos-details-that-are-easy-to-break)).
- Dismissing the administrator prompt is a choice, not an error, and must leave a working installation.
- Never show that prompt, or close another program, unless the user clicked something that needs it.

```sh
cd app/ui && trunk build                   # first: the backend embeds the result
cargo test --manifest-path app/src-tauri/Cargo.toml
cargo test --manifest-path app/ui/Cargo.toml
cargo clippy --manifest-path app/ui/Cargo.toml --target wasm32-unknown-unknown -- -D warnings
cd app/ui && node tests/smoke.mjs          # needs Playwright
```

Each line starts at the top of the repository.
