# vkey — Design

Dec 16, 2026

## Summary

vkey is a Vietnamese input method made of **one pure-Rust typing engine** behind **thin adapters for each OS's own input framework**: InputMethodKit (IMK) on macOS, TSF on Windows, IBus and Fcitx5 on Linux. A small **settings app** (Tauri 2 + Leptos) runs only when opened and never sits in the typing path. macOS ships first.

The central bet is to use the OS input framework rather than a global keyboard hook with synthetic backspaces. It costs more up front, but it needs no Accessibility permission, works on Wayland, survives OS updates, and avoids a whole class of autocomplete and race bugs.

### Principles

1. **Engine is pure.** No OS calls, no I/O, no clocks. Keys in, edits out. It builds for native targets and for WASM.
2. **Raw keys drive rendering.** The engine re-renders the current word from its keystrokes on every key, so restore and free tone placement come for free.
3. **Typing path stays small.** The IME process holds the engine and a config snapshot. No webview, no network, bounded buffers.
4. **Rust end to end.** Engine, adapters, settings backend and UI share one typed `config` crate, so the settings app and the IME cannot disagree on a schema.
5. **Data over code.** Input methods, tone rules and macros are data, so new behaviour rarely needs a release.
6. **Private by construction.** The engine keeps only the current word. Nothing is logged. Nothing leaves the machine.
7. **Minimal surface.** Few settings, good defaults, power features one level down.

## Goals

**v1 (macOS)**

- Telex, Simple Telex and VNI, with free tone placement and old or modern tone style (hòa / hoà).
- Correct output in the apps people use: Safari, Chrome, Firefox, VS Code and other Electron apps, Terminal, iTerm2, Office, Slack, Notion, JetBrains IDEs.
- Instant Vietnamese/English toggle, shown natively in the macOS input menu.
- Restore of non-Vietnamese words, per-app mode memory, macros.
- Engine time under 50 µs per key (p99).
- No Accessibility or Input Monitoring permission.
- Any keyboard layout (QWERTY, AZERTY, Dvorak): the engine sees characters, not key codes.

**Later**

- Windows and Linux (X11 and Wayland) on the same engine.
- Legacy code-table output (TCVN3, VNI-Windows, VISCII). v1 ships only the clipboard converter.
- Optional on-device diacritic restoration for unaccented text.

**Non-goals**

- A global keyboard hook as the default delivery path.
- Cloud features, accounts, telemetry or sync servers.
- Languages other than Vietnamese in v1.
- iOS and Android keyboards.
- Mac App Store distribution.

## Architecture

```mermaid
flowchart TB
    apps["Any app with a text field"]
    subgraph adapters["Platform adapters"]
        mac["macOS (v1)<br/>IMK input source<br/>Rust + objc2"]
        win["Windows<br/>TSF text service<br/>Rust COM DLL"]
        linux["Linux<br/>IBus engine (zbus)<br/>Fcitx5 C++ shim"]
    end
    engine["engine crate<br/>pure Rust, no_std + alloc<br/>keys in, Edit out"]
    settings["Settings app<br/>Tauri 2 + Leptos<br/>runs only when opened"]
    config["Config files (TOML)<br/>typed by config crate"]

    apps <-- "keys in, text out" --> mac & win & linux
    mac & win & linux <-- "Key in, Outcome out" --> engine
    settings -- "atomic write" --> config
    config -. "watch, debounce, reload" .-> adapters
```

Keystrokes flow from the app through the OS input framework into a thin adapter, which asks the engine for an edit and hands text back. The settings app only writes config files; the IMEs pick up changes on their own. Nothing on the typing path touches the network or the settings app.

## Engine

The engine is a `no_std + alloc` crate that turns the keystrokes of the current word into a minimal edit. It knows nothing about any OS.

### Re-render, then diff

The engine keeps the **raw keys** of the current word and, on every key, renders the whole word again from them. It diffs the result against what is on screen and emits the smallest edit. Words are short, so a full re-render costs microseconds.

- **Free tone placement:** `tieengs`, `tiesng` and `tiengs` all render `tiếng`, because tone position is decided at render time.
- **Undo by repeat:** `ss` gives a literal `s`, as a render rule rather than special state.
- **Restore:** Esc, or a word that fails validation, falls back to the raw keys.

### Editing semantics

- **Backspace deletes the last rendered character**, not the last raw key. `tieengs` shows `tiếng`; Backspace gives `tiến`, not `tiêng`. The engine re-derives the raw keys for the shortened word with the inverse encoder (the same one the corpus tests use), so later keys keep working on it. If the word is showing raw keys (invalid or restored), Backspace simply drops the last key.
- **Esc restores the current raw keys**, meaning the keys as they stand after any Backspace pruning.
- **Buffer cap.** The word buffer holds at most 64 keys. On reaching the cap the engine commits the word and starts a new one, so long URLs or pasted runs never grow memory.

### Pipeline

1. **Method** (data): maps keys to operations, e.g. Telex `s` → acute, `aa` → â, `w` → horn/breve, `dd` → đ; VNI `1`–`9`.
2. **Syllable parse:** onset, glide, nucleus, coda (e.g. `ngh` + `i` + `ê` + `n`).
3. **Validate:** Vietnamese phonotactics, including tone limits on stop codas (only sắc/nặng after -p, -t, -c, -ch).
4. **Place tone:** old or modern style.
5. **Render:** precomposed Unicode (NFC).
6. **Post-process:** auto-capitalise, Quick Telex expansions, macros at word end.

If a word fails validation, the engine stops transforming it and shows the raw keys (`text` stays `text`, not `tẽt`). An optional English word list (a few hundred KB, compressed) catches English words that happen to look like valid Vietnamese.

Legacy encodings live in a separate `charset` crate used only by the converter.

### API

```rust
pub struct Engine { /* config + current word */ }

impl Engine {
    pub fn new(cfg: EngineConfig) -> Self;
    pub fn process(&mut self, key: Key) -> Outcome;
    pub fn commit(&mut self) -> Option<Commit>; // word boundary, focus loss
    pub fn reset(&mut self);
    pub fn preview(&self) -> &str;              // current rendered word
}

pub enum Key { Char(char), Backspace, Escape, Boundary(char), Nav }

pub enum Outcome {
    PassThrough,                                 // not ours; let the app have it
    Update(Edit),                                // replace the on-screen word
    Commit { edit: Edit, expansion: Option<Expansion>, pass_key: bool },
}

/// The changed tail of the word: `old` is on screen, `new` replaces it.
/// Adapters count `old` in their own unit: UTF-16 code units for IMK
/// (`NSRange`) and TSF, grapheme clusters for a hook-style fallback.
pub struct Edit { pub old: SmolStr, pub new: SmolStr }

/// A macro expansion. Text parts are literal; other parts are resolved by
/// the adapter, because the engine has no clock and no clipboard.
pub struct Expansion { pub parts: Vec<Part> }
pub enum Part { Text(SmolStr), Date(SmolStr /* format */), Clipboard }
```

The `Key` → `Outcome` API is the only contract adapters depend on, so engine internals can change freely. An IME using marked text replaces it with `preview()`; a direct-replace or hook adapter uses `Edit`.

### Input methods as data

Telex, Simple Telex and VNI ship as small TOML tables compiled into the binary, and users can add their own. A method file lists key → operation rules plus flags such as "`w` alone makes ư", so the engine has no per-method branches.

Telex is the default: it is the most widely used and keeps hands on the letter keys. Onboarding asks one question to set the method.

## macOS

The IME is a real input source built on IMK, written in Rust with the `objc2` bindings, with the engine linked in-process.

### Why IMK

|  | IMK input source (chosen) | Event tap + synthetic backspaces |
| --- | --- | --- |
| Permissions | None | Accessibility and Input Monitoring |
| Autocomplete, fast typing | Safe: the app owns the text | Known breakage; per-app workarounds |
| Password fields | Skipped by the OS | Blocked by secure input |
| System input menu | Yes, with native V/E icons | No; needs its own menu bar item |
| Cost | Harder to build and debug; some apps handle marked text oddly | Simpler to start |

### Processes

- **IME bundle** (`vkey.app` in `~/Library/Input Methods`): a small Rust binary that macOS launches. It runs `IMKServer`, one `IMKInputController` per client, the engine and a read-only config snapshot. No webview. Target under 15 MB.
- **Settings app**: runs only when opened and writes config.

The status indicator and quick menu come from the IME itself, through the system input menu.

### Composition

Two strategies, chosen per app:

1. **Hidden preedit** (default for unverified apps). The word is marked text with the underline removed, committed at a word boundary. This follows the IMK contract and is the most robust.
2. **Direct replace.** Text is inserted at once and corrected with `insertText:replacementRange:`, using `Edit.old` measured in UTF-16. Used only for apps the compatibility table marks as verified.

A built-in table sets the strategy per bundle ID; users can override it. Spotlight, address bars and terminals are tested first.

### Vietnamese/English toggle

- Two input modes declared in `Info.plist` (Vietnamese, English), each with its own icon in the menu bar.
- **Default hotkey: tap ⌃⇧.** It fires only when both keys are released with no other key pressed in between, within about 300 ms, so chords such as ⌃⇧P are unaffected. Onboarding offers alternatives. ⌃Space stays the system's input-source shortcut, and double-tap ⇧ is avoided because JetBrains IDEs use it.
- **Per-app memory:** the controller restores the last mode used in each app (e.g. English in Terminal).

### Caret badge

On toggle, a small V/E badge appears near the caret for about 0.6 s (no animation with Reduce Motion).

- One borderless window is created at launch and reused; no window or control is created per toggle.
- If the client reports a zero or off-screen caret rect (common in Electron, JetBrains and terminals), the badge is skipped. The menu bar icon still shows the mode.

### Memory hygiene

The 15 MB idle target is checked in CI on a long scripted session that opens and closes many clients. If controllers or AppKit objects accumulate, the IME exits cleanly when idle and over a ceiling (no marked text, no key for several seconds), and macOS relaunches it on the next key.

### Install and update

1. The settings app embeds the IME bundle and copies it to `~/Library/Input Methods` (no admin rights).
2. It registers and enables the source with `TISRegisterInputSource` and `TISEnableInputSource`.
3. If macOS still requires it, a short guided step opens System Settings → Keyboard → Input Sources.
4. A test field confirms typing works.

Updating replaces the bundle and asks the running IME to quit; macOS relaunches it on the next key.

## Windows and Linux

Both follow the macOS pattern: a thin framework adapter in Rust, the same engine, the same settings app.

| Platform | Adapter | Notes |
| --- | --- | --- |
| Linux (IBus) | Rust IBus engine over D-Bus via `zbus` | Works on X11 and Wayland; default on GNOME. Ships first on Linux. |
| Linux (Fcitx5) | C++ addon shim (via `cxx`) calling the engine | Default on KDE and many distros. Shim stays under ~300 lines. |
| Windows | TSF text service, Rust COM DLL via the `windows` crate | Loads into every app, so it must be tiny and crash-proof. |
| Windows (fallback) | Low-level hook + `SendInput` | Optional compatibility mode, driven by the same `Edit`. |

Config paths: `%APPDATA%\vkey` on Windows, `$XDG_CONFIG_HOME/vkey` on Linux. Packaging: signed MSI/MSIX on Windows; deb, rpm, AUR, Flatpak (settings app only) and a Nix flake on Linux.

## Settings app

A Tauri 2 shell with a Leptos front end compiled to WASM (client-side rendering, built with Trunk). It opens from the IME's input menu or from Spotlight and quits when its window closes.

- **One language.** The UI imports the same `config` crate as the IME, so forms are typed against the real schema.
- **Live preview.** The engine compiles to WASM, so a "Try it" box runs the user's exact config in the window.
- **Replaceable.** The app only reads and writes config files, so its UI stack can change later without touching the IME.

### Screens

One window (about 680 × 480), sidebar on the left, following system appearance.

| Section | Contents |
| --- | --- |
| Typing | Method, tone style, toggle hotkey, "Try it" box |
| Smart | Restore non-Vietnamese words, English word list, auto-capitalise, Quick Telex |
| Apps | Per-app remembered mode, composition strategy override, exclusions |
| Macros | Searchable shortcut → expansion table, import/export |
| Tools | Clipboard converter between Unicode and legacy code tables |
| About | Version, opt-in update check, install health check, licences |

First run is three steps: install the input source, pick a method, try it.

### Guidelines

- System font, one accent colour, native menus, ⌘, to open and ⌘W to close.
- Every setting saves immediately; no Apply button.
- Advanced options behind a disclosure.
- Vietnamese UI when the system language is Vietnamese, English otherwise (Fluent `.ftl` files).
- Full keyboard use, VoiceOver labels, Reduce Motion and Increase Contrast respected.

### Backend commands

`get_config`, `set_config` (validated, atomic write), `install_ime`, `ime_status`, `list_running_apps`, `convert_text`, `check_update`. Tauri capabilities restrict the webview to exactly these.

## UX targets

Typing Vietnamese should feel exactly like typing English: nothing to notice, nothing to fix, nothing to configure.

| Measure | Target |
| --- | --- |
| Engine time per key | p99 under 50 µs |
| Wrong or doubled characters in target apps | Zero known at each release |
| Install to first Vietnamese word | Under 60 seconds |
| Settings window open | Under 300 ms |
| IME at idle | 0% CPU, under 15 MB |
| Settings a typical user changes after onboarding | Zero |

- **No underline by default.** Direct replace where verified, hidden preedit elsewhere. "Show underline while typing" is an advanced option.
- **Never fight the user.** Esc restores, a doubled tone key undoes, an English word stays English.
- **Correctness first.** A lost or doubled character is a severity-1 bug, ahead of any new feature.
- **Feedback without telemetry.** "Report a typing problem" in the input menu builds a prefilled GitHub issue (app bundle ID, OS and vkey versions, a sample the user types). The user sees all of it before anything is sent.
- **Usability tests** from M3: five people per milestone (student, office worker, developer, writer, someone over 55) install cold and type a set paragraph.

## Configuration

Plain TOML, written by the settings app and read by the IME. The IME writes only its own state file.

| File | Holds | Written by |
| --- | --- | --- |
| `config.toml` | Method, tone style, hotkey, smart options | Settings app |
| `apps.toml` | Per-app pinned mode, strategy override, exclusions | Settings app |
| `macros.toml` | Shortcut → expansion | Settings app |
| `state.toml` | Remembered per-app mode | IME |
| `methods/*.toml` | Custom input methods | User or settings app |

On macOS they live in `~/Library/Application Support/vkey/`.

- **Versioned.** Every file starts with `version = N`; the `config` crate holds migrations.
- **Atomic writes.** Write a temp file, then rename.
- **Reload.** The IME watches the folder (FSEvents via `notify`), debounces events for 100 ms, then parses and swaps in a new snapshot. Invalid config is rejected and the last good one kept.
- **One writer per file.** The two processes never write the same file.

## Security and privacy

vkey holds no user data: no servers, no accounts, no telemetry.

| Area | Control |
| --- | --- |
| Data minimisation | The engine zeroes its own key buffer at each word boundary (`zeroize`). Copies made by AppKit or the client app are outside vkey's control. Password fields never reach the IME. |
| Clipboard | Read only to resolve a `{clipboard}` macro the user typed, by the adapter. macOS may show a pasteboard-access prompt for this. |
| No egress | The IME links no network code. |
| No telemetry | No analytics. Debug traces record key types, never characters. Crash logs stay on disk until the user shares them. |
| Updates | Opt-in check against a signed manifest; only signed updates install; no identifiers sent. |
| Signing | Developer ID, hardened runtime, notarisation on every release. |
| Supply chain | `cargo-deny`, `cargo-audit`, `cargo-vet`, pinned dependencies, CycloneDX SBOM per release. |
| Build integrity | Reproducible builds; GitHub artifact attestations (SLSA provenance). |
| Managed Macs | MDM profile can lock the method, disable the update check and exclude apps. |
| Disclosure | `SECURITY.md` with a private reporting channel. |

Team practice: branch protection, reviewed merges, signed commits, signing keys in hardware-backed storage, and a written threat model (malicious config, crafted key streams, update tampering) reviewed each major release. A formal audit such as SOC 2 is deferred until vkey runs a service that handles user data or an enterprise customer requires one.

## Smart features

Each is a pipeline stage that can be switched off.

**v1**

- Restore non-Vietnamese words, using validation plus the optional English word list.
- Per-app Vietnamese/English memory.
- Context hints: start in English in URL bars, terminals, and fields marked as email or URL, where IMK exposes that.
- Macros of any length, with `{date}` and `{clipboard}` variables resolved by the adapter.

**Later**

| Feature | How it fits |
| --- | --- |
| Diacritic restoration (`tieng viet` → `tiếng Việt`) | Optional on-device model after commit; offers a candidate, never replaces silently |
| Candidates (suggestions, homophones) | Engine gains `candidates()`. On macOS 26+, `IMKCandidates` can be hard to read over dark content, so a custom panel (reusing the badge window approach) may be needed |
| Learn from corrections | When the user restores with Esc, remember the word as "keep raw", locally |
| Settings sync | Config is plain files; users can keep the folder in iCloud Drive or a dotfiles repo |

## Testing

The engine is pure, so most correctness testing needs no OS.

- **Golden tables:** thousands of `keys → expected` rows per method in plain text.
- **Corpus round trip:** generate Telex and VNI keystrokes for every word of a large Vietnamese corpus with the inverse encoder, type them through the engine, require the original text back.
- **Property tests** (`proptest`): Backspace after any word equals the word minus its last rendered character; Esc returns the current raw keys; output is always NFC; the buffer never exceeds its cap.
- **Fuzzing** (`cargo-fuzz`): random key streams never panic, and every `Edit.old` matches what is on screen.
- **Benchmarks** (`criterion`): p99 under 50 µs per key on an M1; CI fails on a 20% regression.
- **macOS compatibility matrix:** Safari, Chrome, Firefox, VS Code, Terminal, iTerm2, Word, Excel, Slack, Notion, IntelliJ, Spotlight, Messages, each with a scripted typing test (XCUITest or AppleScript) before every release.
- **Memory soak:** long scripted session; idle footprint must stay under 15 MB.
- **Settings app:** components tested with `wasm-bindgen-test`; the "Try it" box doubles as a config → engine end-to-end check.

## Repository and release

One Cargo workspace; a single `cargo test` covers engine, config and adapters.

```text
vkey/
├─ crates/
│  ├─ engine/        # pure no_std typing engine
│  ├─ charset/       # legacy code tables + converter
│  ├─ config/        # serde types, schema versions, migrations
│  └─ methods/       # Telex, VNI ... as TOML, embedded at build time
├─ platforms/
│  ├─ macos-imk/     # Rust + objc2 IME bundle
│  ├─ linux-ibus/    # Rust + zbus engine
│  ├─ linux-fcitx5/  # C++ shim + Rust
│  └─ windows-tsf/   # Rust COM DLL
├─ app/
│  ├─ src-tauri/     # Tauri 2 backend
│  └─ ui/            # Leptos (CSR, Trunk)
├─ tests/
│  ├─ golden/        # keys → expected tables
│  └─ corpus/        # round-trip corpus
└─ xtask/            # build, bundle, sign, notarise
```

**macOS release**

1. Build for Apple silicon (arm64) on the two latest macOS majors, currently 26 and 27. macOS 27 runs only on Apple silicon, so Intel Macs are not targeted.
2. Embed the IME bundle in the settings app's `Resources`.
3. Sign both with Developer ID and hardened runtime; notarise and staple.
4. Ship a DMG on GitHub Releases and a Homebrew cask.
5. The Tauri updater updates the settings app, which then replaces the IME bundle and restarts it.

**CI:** GitHub Actions on macOS, Windows and Linux: format, Clippy, tests, golden and corpus suites, benchmark gate, memory soak, signed release builds on tags.

## Roadmap

Each milestone ends with something usable and an exit check. Durations assume one or two people part time.

1. **M0 — Engine (3–4 weeks).** Methods, validation, tone styles, Backspace and Esc semantics, buffer cap, golden and corpus tests, a terminal REPL. *Exit:* corpus round trip at 100%.
2. **M1 — IMK spike (1–2 weeks, overlaps M0).** Minimal Rust IME that types fixed text into the target apps with both strategies and reports caret rects. *Exit:* compatibility matrix filled in; default strategy confirmed.
3. **M2 — macOS IME MVP (3 weeks).** Engine in the IME, V/E modes, hotkey, caret badge, debounced config reload, memory soak. *Exit:* the team uses it daily for a week.
4. **M3 — Settings app (3 weeks).** Onboarding and installer, "Try it" box, all v1 settings. *Exit:* a new user types Vietnamese within 60 seconds of install.
5. **M4 — Smart features (2–3 weeks).** Restore with English list, per-app memory, context hints, macros, converter. *Exit:* fewer toggles per hour in dogfooding.
6. **M5 — Public beta (2 weeks).** Signing, notarisation, updater, Homebrew cask, docs. *Exit:* 100 beta users, no data-loss or stuck-input bugs open.
7. **M6 — Linux.** IBus first, then Fcitx5.
8. **M7 — Windows.** TSF, then the optional hook mode.

## Risks

| Risk | Impact | Mitigation |
| --- | --- | --- |
| Apps mishandle marked text or replacement ranges (Electron, JetBrains, terminals) | Wrong or doubled characters | M1 spike first; per-app strategy table; `Edit` keeps a hook-style mode possible |
| `objc2` IMK bindings are less travelled than Objective-C | Slower debugging | Keep the Objective-C surface tiny; fall back to a thin Obj-C shim if blocked |
| AppKit object or controller build-up in a long-lived IME | Idle memory over target | Reused windows, memory soak in CI, clean idle self-exit |
| Another Vietnamese input method enabled at the same time | Double processing | Onboarding detects other Vietnamese input sources and suggests disabling them |
| Underline removal ignored by some apps | Cosmetic | Accept, or switch those apps to direct replace |
| Tauri and Leptos move fast | Upgrade churn | Settings app is small and off the typing path; pin versions, upgrade quarterly |

## Decisions

| Question | Decision |
| --- | --- |
| Licence | MIT OR Apache-2.0 for the whole repository |
| Default toggle | Tap ⌃⇧ (release-only rule above); alternatives in onboarding |
| CPU architectures | Apple silicon only |
| Legacy code tables in v1 | Converter only; typed output later |
| Distribution | DMG and Homebrew cask; no Mac App Store, because the sandbox blocks self-install to `~/Library/Input Methods` and the shared config folder |

### Open

- [ ] Bundle ID, and which Apple Developer account signs and notarises.
