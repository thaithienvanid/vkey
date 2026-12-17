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
    config -. "reload on focus" .-> adapters
```

Keystrokes flow from the app through the OS input framework into a thin adapter, which asks the engine for an edit and hands text back. The settings app only writes config files; the IMEs pick up changes on their own. Nothing on the typing path touches the network or the settings app.

## Engine

The engine is a `no_std + alloc` crate that turns the keystrokes of the current word into a minimal edit. It knows nothing about any OS.

### Re-render, then diff

The engine keeps the **raw keys** of the current word and, on every key, renders the whole word again from them. It diffs the result against what is on screen and emits the smallest edit. Words are short, so a full re-render costs microseconds.

- **Free placement:** `tieengs`, `tieesng` and `tiengse` all render `tiếng`, because marks and tone position are decided at render time.
- **Undo by repeat:** typing a tone or mark key twice cancels it and keeps one letter (`uss` → `us`, `ww` → `w`, `aaa` → `aa`, `tieengss` → `tiêngs`). The rest of that word is then typed literally, so `bosss` gives `boss`. A word that already looked non-Vietnamese is left as typed (`class`).
- **English words with doubled letters:** at the end of a word, an undo that looks like English spelling gives back the keys as typed: letters followed the undo (`office`, `coffee`), or a repeated tone key ended a word that starts with a consonant and has no Vietnamese marks left (`pass`, `boss`, `less`). While typing, the word shows the undo (`pas`); the word boundary restores it. This is a rule about the word's shape, not a word list, so it has a known limit: a vowel-initial English word ending in a doubled tone key has the same shape as `uss` and keeps the undo (`off` → `of`). Telling them apart needs the English word list planned for later.
- **Restore:** Esc, or a word that fails validation, falls back to the raw keys.
- **Spelling settles at render time:** `ươ` with no final consonant is spelled `uơ` (`thuowr` → `thuở`, `huow` → `huơ`), and the horn on `u` returns when a consonant follows (`tuowng` → `tương`). A lone `đ` is a word (`100dd` → `100đ`).

### Editing semantics

- **Backspace deletes the last rendered character**, not the last raw key. `tieengs` shows `tiếng`; Backspace gives `tiến`, not `tiêng`. The engine re-derives the raw keys for the shortened word with the inverse encoder (the same one the corpus tests use), so later keys keep working on it. If the word is showing raw keys (invalid or restored), Backspace simply drops the last key.
- **Esc restores what was typed.** After a Backspace, that is the text kept on screen plus the keys typed since, never the re-derived keys (`việ` + `xyz` shows `việxyz`, not `vieejxyz`).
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
    pub fn commit(&mut self) -> Option<String>; // word boundary, focus loss
    pub fn reset(&mut self);
    pub fn preview(&self) -> &str;              // current rendered word
}

/// The engine decides which characters belong to a word: letters and the
/// method's keys do; space, punctuation, and digits outside VNI end it.
pub enum Key { Char(char), Backspace, Escape, Nav }

pub enum Outcome {
    PassThrough,                                    // not ours; let the app have it
    Update(Edit),                                   // replace the on-screen word
    Commit { text: String, edit: Edit, pass_key: bool },
}

/// The changed tail of the word: `old` is on screen, `new` replaces it.
/// Adapters count `old` in their own unit: UTF-16 code units for IMK
/// (`NSRange`) and TSF, grapheme clusters for a hook-style fallback.
pub struct Edit { pub old: String, pub new: String }
```

Macros (M4) add an expansion to `Commit`: literal text parts plus `Date` and `Clipboard` parts that the adapter resolves, because the engine has no clock and no clipboard.

The `Key` → `Outcome` API is the only contract adapters depend on, so engine internals can change freely. An IME using marked text replaces it with `preview()`; a direct-replace or hook adapter uses `Edit`.

### Input methods as data

Telex, Simple Telex and VNI are tables of key → operation rules plus flags such as "`w` alone makes ư", so the engine has no per-method branches. Today the tables are Rust constants in the engine; loading user-defined methods from `methods/*.toml` comes later (M4).

Telex is the default: it is the most widely used and keeps hands on the letter keys. Onboarding asks one question to set the method.

## macOS

The IME is a real input source built on IMK, written in Rust with the `objc2` bindings, with the engine linked in-process.

### Why IMK

|  | IMK input source (chosen) | Event tap + synthetic backspaces |
| --- | --- | --- |
| Permissions | None | Accessibility and Input Monitoring |
| Autocomplete, fast typing | Safe: the app owns the text | Known breakage; per-app workarounds |
| Password fields | Switched to ASCII input by the OS | Blocked by secure input |
| System input menu | Yes, with native V/E icons | No; needs its own menu bar item |
| Cost | Harder to build and debug; some apps handle marked text oddly | Simpler to start |

### Processes

- **IME bundle** (`vkey.app` in `~/Library/Input Methods`): a small Rust binary that macOS launches. It runs `IMKServer`, one `IMKInputController` per client, the engine and a read-only config snapshot. No webview. Target under 15 MB.
- **Settings app**: runs only when opened and writes config.

The status indicator and quick menu come from the IME itself, through the system input menu.

### Composition

Three strategies:

1. **Direct replace** (no underline, the default). Letters go straight into the document and are corrected with `insertText:replacementRange:`, using `Edit.old` measured in UTF-16. Works where the app implements text replacement and reports its text; most editors and browsers do.
2. **Marked text** (underline). The word is marked text, committed at a word boundary. Works in every app, because every app must support marked text; vkey asks for no underline, but many apps draw one anyway.
3. **Classic mode** (no underline, opt-in per app). Corrections are sent as keystrokes: Backspaces, then the new letters, as one ordered sequence (`CGEventPost`), the method the widely used Vietnamese tools rely on. Works in any app that accepts typing, terminals included, without asking the app for its text. vkey is already the selected input source and receives the keys; it only *sends* keystrokes, which needs the Accessibility permission, asked once when a classic-mode app is first used. No event tap: nothing watches keys system-wide. Each keystroke vkey sends carries a tag (`kCGEventSourceUserData`), so it passes straight through when it comes back to the input source. A plain letter with nothing to correct, or a boundary key after a correct word, is the user's own key and goes through untouched; when a correction is needed, the boundary key (Space, Return) is held and sent after it, so it can never land first. Backspaces count characters (vkey's letters are precomposed), not UTF-16 units. Until permission is granted, a classic-mode app is underlined rather than garbled.

The rules, in order:

1. **Configured per app.** One switch, **Type without underline** (`no-underline`, on by default), applies to every app; there is no built-in list. The user can set any app apart (`[apps]`) with the same switch, plus **Classic mode** (`classic`, only without underline).
2. **Learned per field, never per app.** Each focused field is *unknown*, *reliable* (reports the text it shows) or *unreliable* (reports something else, as some terminals do), and is forgotten when focus moves.
   - Reliable: corrected in place, no underline.
   - Unreliable: classic mode, or the underline without the Accessibility permission.
   - Unknown, with the permission: in place; right after the first letter vkey reads it back, and a field that misreports goes on in classic mode with nothing lost (Backspace can fix what is on screen).
   - Unknown, without the permission: the first word is underlined while vkey checks the field, so a word is never split between strategies.
3. **Never rewrite what cannot be verified.** In place, before every edit mid-word, the text before the caret must be exactly what vkey typed. If the caret is where vkey's last edit left it, the field misreports (rule 2); otherwise the user moved and the key starts a new word.
4. **Backspace of the last letter is the app's own Backspace**, passed through: some apps ignore a replacement with no text.
5. **Password fields** are left to macOS, which switches them to an ASCII input source itself. vkey has no system-wide secure-input check: that flag can be held by any app and would stop vkey everywhere.

macOS's own automatic spelling correction can rewrite a Vietnamese word after the space (`đi` → `dì` in TextEdit); it is not part of vkey, and the install guide suggests turning it off.

### Vietnamese/English toggle

- Two input modes declared in `Info.plist` (Vietnamese, English), each with its own icon in the menu bar.
- **Default hotkey: tap ⌃⇧.** It fires only when both keys are released with no other key pressed in between, within half a second, so chords such as ⌃⇧P are unaffected. Onboarding offers alternatives. ⌃Space stays the system's input-source shortcut, and double-tap ⇧ is avoided because JetBrains IDEs use it.
- **Per-app memory:** the controller restores the last mode used in each app (e.g. English in Terminal).

### Caret badge

On toggle, a small V/E badge appears near the caret for about 0.6 s (no animation with Reduce Motion).

- One borderless window is created at launch and reused; no window or control is created per toggle.
- If the client reports a zero or off-screen caret rect (common in Electron, JetBrains and terminals), the badge is skipped. The menu bar icon still shows the mode.

### Memory hygiene

The 15 MB idle target is checked in CI on a long scripted session that opens and closes many clients. If controllers or AppKit objects accumulate, the IME exits cleanly when idle and over a ceiling (no marked text, no key for several seconds), and macOS relaunches it on the next key.

### Install and update

macOS starts an input source itself from `~/Library/Input Methods`. When the user opens `vkey.app` from anywhere else (Downloads, a DMG), it installs instead of serving:

1. It copies itself to `~/Library/Input Methods` (no admin rights) and clears the quarantine flag on the copy.
2. It quits any older running copy, then registers and enables the source with `TISRegisterInputSource` and `TISEnableInputSource`.
3. An alert says it is ready. If macOS has not listed the source yet, the alert points to System Settings → Keyboard → Input Sources.

The vkey app (the settings app) carries the input source **zipped** in `Contents/Resources/InputMethod.zip`, so macOS never sees a second launchable copy with the same bundle ID. Opening the app installs it with no clicks: unzip into `~/Library/Input Methods`, clear quarantine, `vkey --register` (register, enable, select), then re-check for a few seconds while macOS lists it. The manual Input Sources route appears only if that fails. Updating replaces the bundle and quits the running copy; macOS relaunches it on the next key.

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

A Tauri 2 shell with a Leptos front end compiled to WASM (client-side rendering, built with Trunk). It is the app users install (**vkey** in Applications), opens from the IME's input menu (**vkey Settings…**) or Spotlight, and quits when its window closes. It needs a newer Rust (1.92) than the engine and input sources (1.85); the minimum-Rust check covers those core crates.

- **One language.** The UI imports the same `config` crate as the IME, so forms are typed against the real schema.
- **Live preview.** The engine compiles to WASM, so a "Try it" box runs the user's exact config in the window.
- **Replaceable.** The app only reads and writes config files, so its UI stack can change later without touching the IME.

### Screens

One window, sidebar on the left, following system appearance. Few settings, plain words, safe defaults: a typical user changes nothing after the welcome screen. On/off settings are switches in macOS-style rows (label and one-line description on the left, control on the right); the window title names the pane, and the window reopens on the last pane used.

| Section | Contents | Status |
| --- | --- | --- |
| Welcome | Shown only while vkey is not ready: install and turn on (automatic), choose Telex/VNI/Simple Telex, try it | Built |
| Typing | Method, "Try it" box, Type without underline, Keep English words, Switch with Control-Shift, tone mark position | Built |
| Apps | Remember language per app (off by default: one V/E state everywhere, as the menu bar shows); exceptions list with a no-underline switch and a classic-mode switch per app (no built-in entries), apps added by name from a searchable picker | Built |
| About | Versions, status, language, update/reinstall, show welcome, settings folder | Built |
| Smart | English word list, auto-capitalise, Quick Telex | M4 |
| Macros | Searchable shortcut → expansion table, import/export | M4 |
| Tools | Clipboard converter between Unicode and legacy code tables | M4 |

The app opens on **Get started** until the input source is installed and turned on.

### Guidelines

- Styled with the **Aurora** design system, app surface with a whisper-level glow: **Ember** in dark mode (its warm glow matches the vkey icon) and **Daybreak** in light mode with a vkey brand override (red accent, warm glow), following the OS appearance. Geist and Geist Mono are bundled (SIL OFL 1.1) so the app never fetches fonts from the network.
- Every setting saves immediately; no Apply button.
- Advanced options behind a disclosure.
- Vietnamese UI when the system language is Vietnamese, English otherwise, with an override in About (`ui-language`). Strings live in one Rust struct per language, so a missing translation fails the build. The input source's mode names, menu and alerts follow the same setting.
- Full keyboard use; the page title takes focus on navigation; the page `lang` follows the UI language; switches use `role="switch"`, choices `aria-pressed`, the sidebar `aria-current`; install progress is announced (`aria-live`); Reduce Motion, Reduce Transparency and Increase Contrast are respected.

### Backend commands

`get_config`, `set_config` (validated, atomic write), `list_apps` (installed apps with their Finder names, plus apps from `state.toml` and per-app settings), `set_title`, `ime_status`, `install_ime`, `open_input_sources`, `open_config_folder`. `convert_text` and `check_update` come with M4 and M5. The webview gets only `core:default` plus these commands, and a strict CSP. On macOS, `ime_status` asks Text Input Sources directly (shared `vkey-macos-tis` crate) and reads the build version from the input source's Info.plist; it never starts the input source binary, because macOS treats that copy quitting as vkey quitting and switches to ABC. `install_ime` copies the input source, then turns it on from the app process itself: registers it if macOS has not listed it, enables every input mode that is off, and selects Vietnamese. macOS can list a new input source a moment late, so the app retries (`turn_on_ime`). macOS holds each mode of a third-party input method until the user approves it: `TISEnableInputSource` answers success and marks the mode on, but only shows a dialog in System Settings, “Allow “vkey” to enable “vkey – Vietnamese”?”, and a new request replaces a dialog still open. So the app asks for one mode at a time, Vietnamese first, each once per run, and judges “on” by macOS's saved input-source list (the input menu), never by the mode's flag. The welcome screen tells the user to click Allow; the app checks every 2 seconds (about 2 minutes), asks for English once Vietnamese is allowed, and selects Vietnamese as soon as it is in the menu. vkey never writes macOS's saved input-source list (`AppleEnabledInputSources`) itself: the input switcher keeps its own copy and overwrites the file, and never restarts macOS's input helpers. A half-enabled install is repaired on launch. An update swaps the files and re-selects vkey if it was selected.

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

- **No underline by default.** Direct replace in every app that allows it, checked on every edit; marked text only where it is needed.
- **Never fight the user.** Esc restores, a doubled tone or mark key undoes (`uss` → `us`), an English word stays English.
- **Correctness first.** A lost or doubled character is a severity-1 bug, ahead of any new feature.
- **Feedback without telemetry.** "Report a typing problem" in the input menu builds a prefilled GitHub issue (app bundle ID, OS and vkey versions, a sample the user types). The user sees all of it before anything is sent.
- **Usability tests** from M3: five people per milestone (student, office worker, developer, writer, someone over 55) install cold and type a set paragraph.

## Configuration

Plain TOML, written by the settings app and read by the IME. The IME writes only its own state file.

| File | Holds | Written by |
| --- | --- | --- |
| `config.toml` | Method, tone style, toggle, restore, per-app mode, no-underline and per-app exceptions (`[apps]`), UI language | Settings app (or by hand) |
| `state.toml` | Remembered per-app mode | IME |
| `macros.toml` | Shortcut → expansion (M4) | Settings app |
| `methods/*.toml` | Custom input methods (M4) | User or settings app |

On macOS they live in `~/Library/Application Support/vkey/`.

- **Versioned.** Every file starts with `version = N`; the `config` crate holds migrations.
- **Atomic writes.** Write a temp file, then rename.
- **Reload.** Whenever a text field gains focus, the IME checks `config.toml`'s modification time and, if it changed, parses it and swaps in a new snapshot. This needs no watcher thread and naturally coalesces bursts of saves. Invalid config is rejected and the last good one kept.
- **One writer per file.** The two processes never write the same file.

## Security and privacy

vkey holds no user data: no servers, no accounts, no telemetry.

| Area | Control |
| --- | --- |
| Data minimisation | The engine zeroes its own key buffer at each word boundary (`zeroize`). Copies made by AppKit or the client app are outside vkey's control. Password fields never reach the IME. |
| Clipboard | Read only to resolve a `{clipboard}` macro the user typed, by the adapter. macOS may show a pasteboard-access prompt for this. |
| No egress | The IME links no network code. |
| No telemetry | No analytics. A local diagnostic log (`~/Library/Logs/vkey.log`, capped at 256 KB) records events, key kinds and panics, never characters, and stays on disk until the user shares it. |
| Updates | Opt-in check against a signed manifest; only signed updates install; no identifiers sent. |
| Signing | Hardened runtime on every build. Ad-hoc signatures until a Developer ID is in place, then Developer ID and notarisation on every release. |
| Supply chain | `cargo-deny` in CI (licences, RustSec advisories, sources, wildcard bans) and a locked dependency graph. `cargo-vet` and a CycloneDX SBOM per release come with M5. |
| Build integrity | CI-built artifacts only. Reproducible builds and GitHub artifact attestations (SLSA provenance) come with M5 releases. |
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
- **Backspace** on every corpus word leaves the word minus its last rendered character.
- **Property tests** (`proptest`): random key streams never panic, output is always NFC, every `Edit.old` matches what is on screen, the buffer stays within its cap, and Esc shows the typed keys. Coverage-guided fuzzing (`cargo-fuzz`) is planned.
- **Latency gate:** a dependency-free bench types the corpus and worst-case words; CI fails if p99 exceeds 50 µs per key on the macOS runner.
- **Adapter logic** (strategy choice, what to send the app for each outcome, hotkey, key mapping) is pure Rust and tested on any OS; only the thin AppKit glue needs a Mac.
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
│  └─ config/        # serde types, schema versions, migrations
├─ platforms/
│  ├─ macos-imk/     # Rust + objc2 IME bundle
│  ├─ linux-ibus/    # Rust + zbus engine
│  ├─ linux-fcitx5/  # C++ shim + Rust
│  └─ windows-tsf/   # Rust COM DLL
├─ app/
│  ├─ src-tauri/     # Tauri 2 backend
│  ├─ ui/            # Leptos (CSR, Trunk)
│  └─ macos/         # Info.plist for the vkey app
├─ tests/
│  ├─ golden/        # keys → expected tables
│  └─ corpus/        # round-trip corpus
└─ scripts/          # bundle and install (macOS)
```

**macOS release**

1. Build for Apple silicon (arm64) on the two latest macOS majors, currently 26 and 27. macOS 27 runs only on Apple silicon, so Intel Macs are not targeted.
2. Build the UI with Trunk and the Tauri binary with the UI embedded; assemble `vkey.app` with the IME bundle in `Resources/InputMethod`.
3. Sign with hardened runtime: ad hoc for now, Developer ID once enrolled; then notarise and staple.
4. Package `vkey-macos.dmg` (drag to Applications) and a zip; ship on GitHub Releases (see Distribution below).
5. The Tauri updater updates the settings app, which then replaces the IME bundle and restarts it.

**Distribution**

Notarisation needs a Developer ID, which comes with the Apple Developer Program (99 USD a year). Gatekeeper blocks downloaded apps that are not notarised until the user approves them, and Homebrew disables casks that fail Gatekeeper checks from September 2026. So distribution comes in two stages:

| Stage | How users install | First-run friction |
| --- | --- | --- |
| Now, no Developer ID | Ad-hoc-signed DMG from GitHub Releases: drag vkey to Applications, approve it once in System Settings → Privacy & Security → **Open Anyway**, and its setup installs the input source. Developers can build from source, which is never quarantined. A Homebrew tap *formula* that builds from source works too, since nothing it builds is quarantined | One approval |
| With a Developer ID | Notarised DMG on GitHub Releases and a cask in the official Homebrew tap | None |

**CI:** GitHub Actions on Linux and macOS: format, Clippy, tests (golden, corpus, property, adapter), rustdoc, Rust 1.85 minimum, cargo-deny, latency gate, and an ad-hoc-signed `vkey.app` artifact. Windows runners, the memory soak and release builds on tags come with their milestones.

## Status

As of this document's date. "PR" means in review, not yet on `main`.

| Area | Status |
| --- | --- |
| Engine: Telex, Simple Telex, VNI, free placement, validation, tone styles, Backspace/Esc, undo by repeat, buffer cap | Built |
| Engine tests: golden, corpus round trip, property tests, latency gate | Built |
| macOS: IMK input source, V/E modes and icons, tap ⌃⇧, per-app mode memory, reload on focus | Built (PR) |
| macOS: no underline in every app by default; per-field learning (in place, classic mode, or underline); per-app override; end-to-end test in TextEdit and Terminal on CI | Built (PR), needs the compatibility matrix on real Macs ([checklist](compatibility.md)) |
| macOS: `--register`, `--status`, diagnostic log | Built (PR) |
| Settings app (Tauri + Leptos): welcome, Typing, Apps (app picker), About, Try-it box; DMG with the input source inside | Built (PR) |
| Settings app: English and Vietnamese UI, automatic first-run install, accessibility | Built (PR) |
| Settings app: Smart, Macros, Tools | Planned (M4) |
| Caret badge, memory soak, idle self-exit | Planned (M2) |
| English word list, context hints, macros, auto-capitalise, Quick Telex, user methods | Planned (M4) |
| Clipboard converter and `charset` crate | Planned (M4) |
| "Report a typing problem" | Planned (M5) |
| Updater, releases, Developer ID and notarisation, SBOM, attestations | Planned (M5) |
| Linux (IBus, Fcitx5), Windows (TSF) | Planned (M6, M7) |

## Roadmap

Each milestone ends with something usable and an exit check. Durations assume one or two people part time.

1. **M0 — Engine (3–4 weeks).** Methods, validation, tone styles, Backspace and Esc semantics, buffer cap, golden and corpus tests, a terminal REPL. *Exit:* corpus round trip at 100%.
2. **M1 — IMK spike (1–2 weeks, overlaps M0).** Minimal Rust IME that types fixed text into the target apps with both strategies and reports caret rects. *Exit:* compatibility matrix filled in; default strategy confirmed.
3. **M2 — macOS IME MVP (3 weeks).** Engine in the IME, V/E modes, hotkey, caret badge, config reload, memory soak. *Exit:* the team uses it daily for a week.
4. **M3 — Settings app (3 weeks).** Onboarding and installer, "Try it" box, all v1 settings. *Exit:* a new user types Vietnamese within 60 seconds of install.
5. **M4 — Smart features (2–3 weeks).** Restore with English list, per-app memory, context hints, macros, converter. *Exit:* fewer toggles per hour in dogfooding.
6. **M5 — Public beta (2 weeks).** Updater, docs, GitHub Releases; Developer ID, notarisation and Homebrew cask once enrolled. *Exit:* 100 beta users, no data-loss or stuck-input bugs open.
7. **M6 — Linux.** IBus first, then Fcitx5.
8. **M7 — Windows.** TSF, then the optional hook mode.

## Risks

| Risk | Impact | Mitigation |
| --- | --- | --- |
| Apps mishandle marked text or replacement ranges (Electron, JetBrains, terminals) | Wrong or doubled characters | M1 spike first; per-app strategy table; `Edit` keeps a hook-style mode possible |
| `objc2` IMK bindings are less travelled than Objective-C | Slower debugging | Keep the Objective-C surface tiny; fall back to a thin Obj-C shim if blocked |
| AppKit object or controller build-up in a long-lived IME | Idle memory over target | Reused windows, memory soak in CI, clean idle self-exit |
| Another Vietnamese input method enabled at the same time | Double processing | Onboarding detects other Vietnamese input sources and suggests disabling them |
| Underline removal ignored by many apps | Visible underline while typing | Direct replace by default, checked on every edit, with per-word and per-field fallback |
| Tauri and Leptos move fast | Upgrade churn | Settings app is small and off the typing path; pin versions, upgrade quarterly |

## Decisions

| Question | Decision |
| --- | --- |
| Licence | MIT OR Apache-2.0 for the whole repository |
| Default toggle | Tap ⌃⇧ (release-only rule above); alternatives in onboarding |
| CPU architectures | Apple silicon only |
| Legacy code tables in v1 | Converter only; typed output later |
| Distribution | GitHub Releases with the self-installing app now; notarised DMG and Homebrew cask after enrolling in the Apple Developer Program. No Mac App Store, because the sandbox blocks self-install to `~/Library/Input Methods` and the shared config folder |
| Bundle ID | `io.github.thaithienvanid.inputmethod.vkey` (IMK requires `inputmethod` in the ID); modes add `.vi` and `.en` |

### Open

- [ ] Whether and when to enrol in the Apple Developer Program (99 USD a year) for Developer ID and notarisation, and under which account.
