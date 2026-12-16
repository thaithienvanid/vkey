<img src="platforms/macos-imk/resources/AppIcon.png" width="96" alt="">

# vkey

A Vietnamese input method built on each operating system's own input framework.

- **One engine.** A small, pure-Rust typing engine (Telex, Simple Telex, VNI) shared by every platform.
- **Native delivery.** InputMethodKit on macOS, TSF on Windows, IBus and Fcitx5 on Linux. No keyboard hooks, no Accessibility permission, works on Wayland.
- **Private by construction.** No network, no accounts, no telemetry. Only the word you are typing is held in memory.

macOS comes first and is in early development. See [docs/design.md](docs/design.md).

## Install on macOS

Apple silicon Mac required. Download `vkey-macos` from the latest
[CI run](https://github.com/thaithienvanid/vkey/actions/workflows/ci.yml), drag **vkey**
from the DMG into Applications, open it (approve it once under **Privacy & Security → Open
Anyway**). It installs and turns on vkey by itself; the welcome screen lets you pick
Telex or VNI and try it.

**[Step-by-step install guide, typing cheat sheet and settings →](docs/install.md)**

## Build

```sh
cargo test --workspace                          # engine, config and adapter tests (any OS)
cargo run -p vkey-engine --example repl         # try the engine in a terminal
cd app/ui && trunk serve                        # settings UI in a browser (no backend)
python3 app/ui/tests/ui_test.py app/ui/dist     # settings window, end to end (after trunk build)
sh scripts/bundle-macos.sh                      # macOS: builds vkey.app, the DMG and a zip
```

## Licence

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT licence ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in vkey by you, as defined in the Apache-2.0 licence, shall be dual licensed as above, without any additional terms or conditions.
