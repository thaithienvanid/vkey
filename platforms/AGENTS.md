# platforms/: one front end per input framework

Read the root [AGENTS.md](../AGENTS.md) first, then [platforms.md](../docs/platforms.md) and the [front end notes](../docs/tech-spec.md#front-ends).

A front end turns system events into `KeyInput` and carries out the `SessionAction` it gets back. If you are about to add a typing rule here, it belongs in `crates/adapter` or `crates/engine`.

- No network, no keyboard hook, no workaround for a single app.
- Never let a panic cross into the host: wrap every entry point in `catch_unwind`.
- Never replace text without confirming that it is still the current word.
- Do not swallow changes of modifier keys, or the app thinks that a key is held.
- Offsets are UTF-16 units on macOS and Windows, characters on Linux.

| Folder | Watch out for |
| --- | --- |
| `macos-imk` | Objective-C only gathers what the system reports; decisions are in Rust, where they can be tested. `main` handles `--register-input-source` before anything else, because the installer runs that as root |
| `windows-tsf` | The DLL runs inside other apps, on one apartment thread. COM objects use `Agile = false`. Never hold a `RefCell` borrow across a COM call |
| `linux-ibus` | Calls must be answered in order (`spawn = false`), also changes of properties (`EngineProperties`). Only local sockets |
| `linux-fcitx5` | C++ stays a thin layer over the Rust library |

```sh
cargo test --workspace
cargo build -p vkey-linux-ibus -p vkey-linux-fcitx5 && tests/linux/ibus_e2e.sh && tests/linux/fcitx5_e2e.sh
```

## macOS

The [notes in the specification](../docs/tech-spec.md#front-ends) come first; they say what is easy to break. In addition:

- The client of an input method conforms to `IMKTextInput`, not to `NSTextInputClient`: its text comes from `attributedSubstringFromRange:`. With the similar name of the other protocol, `respondsToSelector:` said no for every app, so VKey composed everywhere and it looked like a limit of the apps. Keep clients typed as `VKeyClient`, and suspect the call before the app.
- Text that reads back correctly does not mean that the app used it: xterm.js forwards only what is added to its hidden field. Do not try to recognise it by timing ([why](../docs/decisions.md#edit-in-place-first-compose-as-a-fallback)).

## Windows

- In current versions of the `windows` crate, COM objects must be `Send` and `Sync`. Ours live on one apartment thread, which is why the `unsafe impl` lines are sound. Do not give such an object to another thread.
- Git can check text files out with CRLF. A search in an embedded word list counted on one byte per line end and never finished, which froze the app. `.gitattributes` now asks for LF, but code must not depend on it. Such a fault does not show when you build for Windows from Linux.
- Many functions need the feature of *every* type in their signature. An "unresolved import" is often a missing feature.

## Linux

- IBus sends keys without waiting for the answer. Anything that lets calls overtake each other scrambles fast typing.
- zbus handles `Properties.Set` on a task of its own, whatever the interface says about order. VKey therefore answers the properties of an engine itself. A test that fails once in ten runs can be such a fault: repeat it under load before calling it chance.
- An object path disappears from D-Bus together with its last child.
- Trunk downloads a `wasm-bindgen` for ARM64 that needs a newer glibc than Ubuntu 22.04, where packages are built. An ARM64 runner with a newer Ubuntu does not show it.

## Checking other systems from Linux

This finds compile errors, not faults in behaviour. `cargo xtask check-cross` covers part of it; the commands below also reach the settings app and macOS. They need the targets from [CONTRIBUTING.md](../CONTRIBUTING.md#set-up) and `rustup target add aarch64-apple-darwin`.

**Windows.** The settings app needs `app/ui/dist` first (`trunk build`).

```sh
cargo clippy -p vkey-windows-tsf --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo clippy --manifest-path app/src-tauri/Cargo.toml --target x86_64-pc-windows-msvc -- -D warnings
```

**macOS.** Only the Rust part. The build scripts want Apple's compiler for the Objective-C files; give them two scripts that create empty output files, through `CC_aarch64_apple_darwin` and `AR_aarch64_apple_darwin`. The Objective-C code is first compiled by the macOS job in CI, so say that it is unchecked until then.
