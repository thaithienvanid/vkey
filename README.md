# vkey

A Vietnamese input method built on each operating system's own input framework.

- **One engine.** A small, pure-Rust typing engine (Telex, Simple Telex, VNI) shared by every platform.
- **Native delivery.** InputMethodKit on macOS, TSF on Windows, IBus and Fcitx5 on Linux. No keyboard hooks, no Accessibility permission, works on Wayland.
- **Private by construction.** No network, no accounts, no telemetry. Only the word you are typing is held in memory.

macOS ships first. vkey is in the design stage; see [docs/design.md](docs/design.md).

## Licence

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT licence ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in vkey by you, as defined in the Apache-2.0 licence, shall be dual licensed as above, without any additional terms or conditions.
