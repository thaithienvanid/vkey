# Technical specification

How VKey is built. [product.md](product.md) says what it must do, [decisions.md](decisions.md) why it is built this way, and [platforms.md](platforms.md) how it behaves on each system.

## Overview

VKey is one typing engine behind a thin front end for each system's own input framework, plus a separate settings app. The two sides share only configuration files.

```mermaid
flowchart TB
    apps["Any app with a text field"]
    subgraph ime["Input method"]
        front["Front ends<br/>macOS IMK, Windows TSF, IBus, Fcitx5"]
        session["adapter<br/>typing session, settings, shortcut, macros"]
        engine["engine<br/>keys in, edits out"]
    end
    settings["Settings app<br/>runs only when opened"]
    config["Configuration files"]

    apps <-- "keys in, text out" --> front
    front <-- "KeyInput, SessionAction" --> session
    session <-- "Key, Outcome" --> engine
    settings -- "atomic write" --> config
    config -. "watch, reload" .-> session
```

Principles:

1. **The engine is pure.** No system calls, files, clock or clipboard. It also runs in WebAssembly.
2. **The typing path is small.** No webview, no network access, bounded buffers.
3. **Types are shared.** The settings app and the input method use the same configuration types, so they cannot disagree on the format.
4. **Methods are data.** Telex, Simple Telex and VNI are TOML tables, and users can add their own.

## Modules and dependencies

The repository is modular: each module is a crate with one job, and may use only the crates listed here.

| Module | Job | May depend on |
| --- | --- | --- |
| `crates/methods` | Input method tables and their format | No other module |
| `crates/charset` | Unicode normalisation and legacy code tables | No other module |
| `crates/config` | Settings types, validation, files, managed policy, and their mapping to engine options | `engine`, `methods` |
| `crates/engine` | Typing rules, `no_std` | `methods` |
| `crates/adapter` | What all front ends share: session, live settings, shortcut detection, macro expansion | `engine`, `methods`, `config` |
| `platforms/linux-common` | What both Linux front ends share: key symbols, clipboard, text checks | `adapter`, `engine`, `config` |
| `platforms/macos-imk`, `windows-tsf` | One front end per framework | `adapter`, `engine`, `config` |
| `platforms/linux-ibus`, `linux-fcitx5` | One front end per framework | `linux-common`, `adapter`, `config` |
| `app/src-tauri` | Settings backend: files, installation, update check | `config`, `methods` |
| `app/ui` | Settings interface | `config`, `methods`, `engine`, `charset`, without their file access |
| `xtask` | Build, package and verify | No other module |

Rules:

- Dependencies point one way: front end → `adapter` → `config` → `engine` → `methods`. A front end never depends on another front end.
- Only front ends and the settings backend call the operating system's input and window interfaces. `config` and `adapter` use files; `engine`, `methods` and `charset` use nothing outside themselves.
- Typing behaviour belongs in `engine` or `adapter`. A front end holds only what its framework requires.
- `cargo-deny` rejects network crates in the input method workspace.

There are three Cargo workspaces, each with its own lock file:

| Workspace | Why it is separate |
| --- | --- |
| Repository root | The input method and `xtask`. Panics unwind, so that they can be caught before they reach the host app |
| `app/src-tauri` | Tauri brings a large dependency tree, which stays out of the input method's lock file and audit |
| `app/ui` | Builds for WebAssembly, optimised for size |

The reasons are in [decisions.md](decisions.md#one-repository-three-cargo-workspaces-one-shared-typing-session).

### Where to find it

A key enters through `handleEvent` in `VKeyIMKBridge.m` (macOS), `tsf.rs` (Windows), `process_key_event` in `dbus.rs` (IBus) or `vkey_fcitx5.cpp` (Fcitx5), goes through `TypingSession` in `crates/adapter/src/session.rs` to `Engine::process` in `crates/engine/src/lib.rs`, and comes back as a `SessionAction`.

| Topic | File | Look for |
| --- | --- | --- |
| Which key means what | `crates/methods/data/*.toml` | |
| Valid Vietnamese syllables, tone placement | `crates/engine/src/syllable.rs` | `parse_and_validate` |
| Repeated keys, double letters | `crates/engine/src/lib.rs`, `english.rs`; `crates/engine/examples/doubles.rs` generates the list | `read_undo` |
| Backspace inside a word | `crates/engine/src/inverse.rs`; after a slip `lib.rs` | `take_back_slip` |
| Addresses, paths and amounts | `crates/engine/src/lib.rs` | `joins_token`, `is_amount` |
| Ctrl+Shift and other shortcuts | `crates/adapter/src/hotkey.rs` | `ModifierTapDetector` |
| Macros, dates, clipboard | `crates/engine/src/expansion.rs`, `crates/adapter/src/expansion.rs` | |
| Reloading settings and policy | `crates/adapter/src/state.rs` | `run_config_watcher` |
| Settings files, defaults, app lists | `crates/config/src`: `schema.rs`, `apps.rs`, `store.rs`, `store/policy.rs` | `AppConfig`, `AppsConfig`, `MdmPolicy` |
| Old encodings | `crates/charset/src/lib.rs` | |
| macOS: compose or edit in place | `platforms/macos-imk/src/plan.rs`, `controller.rs` | `probe_length`, `probed`, `CARET_APPS`; leaving a composition: `shows_composition` in `session.rs` |
| macOS input menu | `VKeyIMKBridge.m`, `crates/adapter/src/state.rs` | `menu`, `choose_method` |
| Installation | `app/src-tauri/src/platform/` | `install_ime`, `query_ime_status`; on macOS `select_if_engine_starts` |
| macOS input sources | `app/src-tauri/objc/tis_bridge.m`, `app/src-tauri/src/platform/install_ime.sh` | `vkey_tis_*` |
| Setup steps on screen | `app/ui/src/onboarding.rs` | `current_step` |
| Texts of the interface | `app/ui/src/i18n.rs` | |
| Packages and release checks | `xtask/src/main.rs` | `build_*`, `verify_all` |
| CI, release, Homebrew cask | `.github/workflows`; `linux-packages.yml` is shared by CI and release | `update_cask` in `xtask` |

## Engine

### Rendering

The engine keeps the raw keys of the current word, renders the whole word again on every key, and returns the smallest edit from what is on screen ([why](decisions.md#render-every-word-again-from-its-raw-keys)). The steps are:

1. **Method.** Map the key to an operation: Telex `s` is the acute tone, `w` the horn or breve; VNI uses digits.
2. **Parse.** Split the word into onset, glide, nucleus and coda.
3. **Validate.** Check Vietnamese spelling: which onsets and vowels combine, which vowels take a coda, which tones a stop coda allows. At the end of a word, also check that the syllable is complete, so `raw`, `keep` and `diets` are restored. Words the user chose to keep skip all of this.
4. **Place the tone** in classic or modern style.
5. **Render** precomposed Unicode (NFC).
6. **Post-process.** Capitalise sentences, expand Quick Telex, and expand macros at the end of a word.

A word that fails validation shows its raw keys ([why](decisions.md#recognise-vietnamese-by-its-spelling-rules-not-with-an-english-dictionary)).

### Editing rules

- **Free order.** `tieengs`, `tiesng` and `tiengs` all give `tiếng`.
- **Undo by repeating.** `tesst` gives `test`. The rule holds in the middle of a word too: `reffine` is `refine` and `awwful` is `awful`. Only the same key counts: a capital after a small letter begins the next word of a name in code, so `asString` keeps all its letters. English spells some words with a double letter, so a generated list of their beginnings holds the exceptions, such as `message` and `offer` ([why](decisions.md#a-repeated-key-is-an-undo-list-only-the-english-doubles)). At the end of a word, a repeat after another tone key (`express`) or where the single letter changed nothing (`password`) is spelling. Only a mark or tone that is on screen can be undone. Where it is not, the key types its letter: `eww`, `meoww`, `dedad`, `WSW`, and `main11` in VNI.
- **Backspace** removes the last visible letter, not the last key: `tiếng` becomes `tiến`. The engine derives raw keys for the shorter word, so typing continues normally. Marks stay on the letters before it, also where a finished word could not end like that: `thước` becomes `thướ`. One case is different: directly after a key that broke a word with `â ê ô ă ơ ư đ` and turned it back into its keys, Backspace takes back that key and shows the word as before, so `tieengsb` becomes `tiếng`. It does so only then, and not for a repeated key, because erasing an English word should take one press for each letter. For that reason a tone alone does not count either: `cart` becomes `car`.
- **Esc** restores the raw keys of a changed word, but keeps a capital that VKey added at the start of a sentence. A word restored this way expands no macro. In an unchanged or already restored word, it finishes the word and goes on to the app, so dialogs and Vim still receive it.
- **Joined tokens** stay raw: text joined by `.`, `/`, `\`, `@`, `_` or `:` is treated as a URL, address, path or identifier, and so is everything that starts with `www`. After a Vietnamese word, `/` and `:` are punctuation: `và/hoặc`, `Tên:Nguyễn`. So is `/` after an amount: `200k/tháng`, `30.000/tháng`, `1.000.000.000/tháng`, but not `2024/`, `2024/09/`, `192.168.100.200/` or `127.0.0.1:8080/`. Four groups of digits are an address unless one of them is above 255 or begins with a zero.
- **Going back.** The engine remembers the last finished word until the caret moves. When Backspace deletes the separator after it, the front end can ask the engine to continue that word.
- **Limit.** A word holds at most 64 keys. After that, the engine commits it, and what follows up to the next space stays as typed.

### Interface

```rust
pub enum Key { Char(char), Backspace, Escape, Boundary(char), Nav }

pub enum Outcome {
    PassThrough,                          // not ours: the app gets the key
    Update(Edit),                         // the word on screen changes
    Commit { edit: Edit, expansion: Option<Expansion>, pass_key: bool },
}

pub struct Edit { pub old: SmolStr, pub new: SmolStr }

pub struct Expansion { pub parts: Vec<Part> }
pub enum Part { Text(SmolStr), Date(SmolStr), Clipboard }
```

`Edit` is the changed end of the word: `old` is on screen and `new` replaces it. Dates and the clipboard are filled in outside the engine, which has access to neither.

## Typing session

`TypingSession`, in the `session` module of `crates/adapter`, is the one implementation of typing behaviour above the engine. It owns the engine, the Vietnamese/English mode, the insertion strategy, shortcut detection, and picking up changed settings. New settings apply from the next word, never in the middle of one.

A front end turns a system event into a `KeyInput` and carries out the `SessionAction` it gets back:

| Action | The front end must |
| --- | --- |
| `PassThrough` | Let the app handle the key |
| `Compose` | Show the word as marked text |
| `Edit` with `Commit` | Insert finished text in place of the marked text, if any. The word may still go on |
| `Edit` with `Replace` | Replace the end of the word in place |
| `Toggled` | Show the new mode |

A switch changes the mode of every app. Where a rule sets the mode of an app, a switch in it lasts until the app is left and changes no other.

For in-place editing, the front end implements the `TextField` trait, which answers whether the text before the caret is still the current word. Nothing is replaced if it is not. A word that is finished because the focus moves is replaced as a whole, so that the check covers all of it. The trait also reports selected text, such as an inline completion, because Backspace then deletes the selection and no letter. Each framework counts text in its own unit: UTF-16 code units in IMK and TSF, characters in IBus and Fcitx5.

When a space or one of `.,;:!?` ends a word that needs an edit, the character is part of that edit, and the app does not get the key. The end of the word is then drawn once, and the app cannot handle the two in the wrong order. All other keys that end a word reach the app after the edit, because it may act on them: Enter, Tab, `/`, `@`.

The keys that finish a dead key (`´`, then `e`) or a Compose sequence belong to the system and reach the app untouched.

The insertion strategy is chosen per app, by default as described in [platforms.md](platforms.md#composition-underline) ([why](decisions.md#edit-in-place-first-compose-as-a-fallback)).

The shortcut tap (Ctrl+Shift, or ⌃⇧) counts when both keys are released in time and no other key was pressed. The limit is one second on macOS, where a click also ends the tap, and 400 ms on the other systems, which do not report clicks. Holding a shortcut with a letter (⌥Z) switches once; Linux does not report repeats, so there it can switch again. Changing the mode never changes the system's input source ([why](decisions.md#one-macos-input-source-with-an-internal-mode)).

## Front ends

| | Component | Specifics |
| --- | --- | --- |
| macOS | `vkey-ime.app` in `/Library/Input Methods`, bundle ID `dev.vkey.inputmethod.vkey` | A Rust binary with an Objective-C `IMKInputController`. The choice of strategy is plain Rust in `plan.rs` |
| Windows | `vkey_tsf.dll` and `vkey_tsf_x86.dll` in `%ProgramFiles%\VKey` | A COM text service that Windows loads into apps. The underline is a TSF display attribute; a global compartment shares the mode between apps. TSF does not report clicks, so the text service compares the text before the caret with the word before every key. No text before the caret means that the app does not show any, and VKey composes until the focus changes. Only right after the app has shown the word does it mean that the caret went to the start of a field. An indicator in the taskbar shows the mode; a click switches it, a right click opens a menu |
| IBus | `vkey-ibus` in `/usr/lib/vkey` | A separate Rust process that talks D-Bus. The preedit is sent in commit mode, so a word is committed exactly once when focus moves |
| Fcitx5 | `vkey.so` in the Fcitx5 addon folder | A small C++ addon around a Rust static library, loaded by the Fcitx5 daemon when an input field first uses VKey. A macro gets the clipboard from Fcitx5's own clipboard addon; if that has no text, and always under IBus, VKey runs `xclip`, `xsel` or `wl-paste`, for at most 400 ms |

### macOS details that are easy to break

**Replacing and composing text**

- Text is edited in place only where the app returns the text in front of the caret, because that text is what confirms each replacement. A position alone proves nothing: terminals ignore the range to replace and append the new text. libghostty, for example, reports a position only for a mouse selection. An app therefore proves its caret with a position after 0, no selection, and the text before it. Everything else is composed. The text is read with `attributedSubstringFromRange:` of `IMKTextInput`, or `stringFromRange:actualRange:` if that gives nothing.
- Some apps always report the caret at `{0, 0}`, which looks like an empty field. Position 0, or a selection, therefore counts only in an app that has proved its caret before. The input method keeps the bundle IDs of these apps in its own preferences (`dev.vkey.inputmethod.vkey`), at most the last 512, so that the first words after a login are not composed. An edit that fails for lack of a caret or text makes the app prove itself again, except where a word is only being finished: the caret may already be in another field then. A missing caret before a word affects only that word.
- The app is asked right before a key that can begin a word. After Space, Enter, Backspace or an arrow key it may still be handling the key before, and its answer would be out of date by the next word.
- A word that starts composed is not composed longer than necessary. Before each further letter the app is asked again. If it reports the composed word directly before its caret, with nothing selected, the word is committed as it reads after that letter and continues in place. Qt leaves the caret at the start of the marked text, so there the end of the marked text counts as the caret.
- Reporting a composed word is not yet the proof that is remembered, because an app may report marked text only. That takes the finished word, asked for at the next letter. Where an edit has failed, VKey composes until the field reports finished text before the caret, also after the focus was elsewhere.
- Qt ignores a replacement whose new text is just what the key types, and inserts the key instead: `ww` would give `ưw`. In that case the whole word is replaced by marked text, which every framework carries out, and goes on in place at the next letter as above.
- An app may store accents as separate characters. The text before the caret is compared letter by letter, whichever way it is stored, and the length to replace is that of the app's text.
- A key press without characters is a dead key: AppKit documents that, and it includes ⌥E on the U.S. layout. It counts as no shortcut, although Option is held.
- A click can move the caret inside a word. The system's click counters, which need no permission, reveal it, and a new word starts.
- When composing without an underline, the front end asks for `NSUnderlineStyleSingle` in exactly `NSColor.clearColor`. WebKit draws other colours as solid black, and without the attribute AppKit draws its own underline. Chromium draws exactly this colour like the text. No colour hides the underline in both ([why](decisions.md#edit-in-place-first-compose-as-a-fallback)). With *Show underline while typing*, the colour is `secondaryLabelColor`.

**Input sources and the input menu**

- The input method and its mode are two input sources, and both must be enabled. The mode reports itself as enabled as soon as it is registered, so only its presence in the list of added sources counts. `TISEnableInputSource` can answer `noErr` without enabling anything, because recent versions of macOS leave the decision to the user.
- Recent versions of macOS list third-party input methods in `com.apple.inputsources`, not under `AppleEnabledInputSources` in `com.apple.HIToolbox`. Ask Text Input Sources instead of reading either.
- System Settings, the switcher and sandboxed apps keep their own copies of the list of input sources. After registering, the settings app closes the first two and deletes the cache of the *Add* dialog. `vkey-ime --register-input-source`, run as root by the installation script, refreshes the third. Otherwise VKey appears only after the next login.
- The input menu offers Telex, Simple Telex and VNI, and shows a custom method while it is in use. Each item has its own action, because InputMethodKit does not promise to pass on data attached to an item. The items are disabled when a policy fixes the method.
- After a switch, a V or E badge appears near the caret, or near the bottom of the screen if the app does not report one. VoiceOver announces the mode, by the name that it has in the input menu, also when the badge is turned off.

**Installing and running**

- `install_ime.sh` replaces the files inside the installed bundle. macOS can drop an input method whose folder was exchanged. Links inside it are removed first, so that no file is written outside it.
- Uninstalling removes the files first, and only then VKey from the input menu. A dismissed prompt so changes nothing: macOS might not add VKey again without the user.
- Never stop `imklaunchagent`. It connects apps to input methods, and apps that were open before receive no keys from VKey until the next login. Stopping `vkey-ime` is enough for an update.
- `imklaunchagent` can refuse to start a copy whose folder is new, for example after removing and installing VKey in one login session. Whenever the settings app selects VKey, it therefore waits up to ten seconds for `vkey-ime` to run. If it does not, the app selects the previous input source again and asks for a new login. *Reinstall* restarts the engine and checks it in the same way.
- `Info.plist` has no `InputMethodConnectionName`; `cargo xtask verify` checks this.
- The input method quits when it uses more than 64 MiB, provided that nothing is being composed, macOS says that another input source is selected, and it has been idle for five minutes. macOS starts it again when needed.

## Settings app

A Tauri 2 window with a Leptos interface compiled to WebAssembly ([why](decisions.md#keep-the-settings-app-out-of-the-typing-path)). It ends when its window closes, and a second launch brings the open window to the front. Every change is saved at once.

| Section | Contents |
| --- | --- |
| Typing | Method, tone style, shortcut and underline, with examples, and a *Try it* box that runs the real engine |
| Smart | Restoring words, words to keep as typed, capitalisation, Quick Telex, per-app memory, English first in terminals, editors and games |
| Apps | Mode, exclusion and insertion strategy per app; one `*` wildcard at the start or end |
| Macros | Short words and their replacements, buttons for `{date:…}` and `{clipboard}`, all on or off, import and export |
| Tools | Converter between Unicode, TCVN3, VNI-Windows and VISCII |
| About | Version, updates, problem reports, installation, settings folder, language, licence |

The interface reaches the system only through these backend commands:

- **Settings:** `get_config`, `set_config`, `config_issues`, `managed_policy`, `list_custom_methods`, `clear_app_memory`
- **Input method:** `ime_status`, `install_ime`, `select_ime`, `uninstall_ime`, `quit_conflicting_imes`, `open_input_sources_settings`
- **Other:** `list_running_apps`, `check_update`, `open_external_url` (three fixed addresses), `report_problem` (an issue form that the backend fills in), `open_settings_folder` (takes no path), `show_window`, `close_window`

Some behaviours are easy to get wrong:

- **Installing as administrator (macOS, Linux).** The files to install belong to the user until the prompt is approved, so another program could exchange them while it is open. The command that the user approves therefore contains the SHA-256 digest of the files. It copies them into a folder that only root can change, compares the digest, and only then installs or runs anything. On Windows, the source is already in a folder that only administrators can change. Release builds never take an engine from a build folder.
- **Setup.** *Enable automatically* asks for administrator rights only if something has to be copied or registered. An engine that is installed but not registered with macOS or Windows counts as not installed.
- **Start.** The window is created hidden, in the background colour of the system's light or dark theme, and shown when the interface asks for it, so that it does not flash white. If the interface does not ask within three seconds, the backend shows the window anyway.
- **Undo.** *Undo* is withdrawn when the settings were changed elsewhere in the meantime, because it would revert that change too.

The *Try it* box treats Enter and Tab as the end of a word, and Backspace continues the previous word, as in an app that VKey edits in place. Below, it shows the keys of the last word and what they became, and says so if a macro was inserted, a word was restored, or a word is on the user's list of words to keep. If the keys became something else, a button adds them to that list.

Of two macros with the same short word, only the first one that is on is used; the list marks the others. Macro lists can be imported from UniKey, EVKey and OpenKey, as `short = full text` lines, or from a `macros.toml`; a macro that is off there stays off.

Below a width of 680 px the sidebar becomes a bar at the top. This also happens when the text is enlarged.

The reasons for the way it installs are in [decisions.md](decisions.md#install-for-the-whole-machine).

## Configuration

| File | Holds | Written by |
| --- | --- | --- |
| `config.toml` | Method, tone style, shortcut and options | Settings app; on macOS the input menu changes the method, and leaves a broken file alone |
| `apps.toml` | Rules per app | Settings app |
| `macros.toml` | Macros | Settings app |
| `state.toml` | Remembered mode per app, at most 512 | Input method; *Clear history* in the settings app resets it |
| `methods/*.toml` | Custom input methods, found by the `id` in the file and not by its name. Keys are letters and digits. A key has one tone or marks, never both | User |

| System | Settings | Managed policy |
| --- | --- | --- |
| macOS | `~/Library/Application Support/vkey` | `/Library/Managed Preferences/dev.vkey.app.plist` |
| Windows | `%APPDATA%\vkey` | Registry key `HKLM\Software\Policies\VKey` |
| Linux | `$XDG_CONFIG_HOME/vkey`, usually `~/.config/vkey` | `/etc/vkey/policy.toml` |

- **Writing.** To a temporary file, flushed to disk, then renamed over the old one. A link is kept, and the file behind it written, also when that file does not exist yet. Changes to that file are followed, also when the link was made while VKey was running. The settings app writes only what was changed in its window, so a method chosen in the input menu or a file edited by hand meanwhile is not lost. On macOS and Linux, folders have mode `0700` and files `0600`.
- **App rules.** The most specific rule sets the mode and the insertion strategy of an app: first its exact name, then a name that differs only in case, then the pattern with the most characters besides `*`.
- **Remembered modes.** The thread that watches the files also writes `state.toml`, so that a switch never waits for the disk. It adds the new modes to what the file holds by then, because on Windows every app runs its own input method.
- **Reloading.** The input method watches the folder, and the managed policy on macOS and Linux, waits 100 ms for changes to settle, then loads the files again.
- **Broken files.** A file that cannot be read or is not valid keeps its last good values, does not affect the others, and is reported in the settings app. The next save moves it to `<name>.bak`, or copies it there if it is a link; a custom method is never moved. A managed policy that breaks also stays in force until the input method restarts; from then on it does not apply until it is repaired.
- **Versions.** Files carry `version = 1`. A newer version is rejected. There are no migrations yet; the first change of format has to add one.
- **Policy.** Forced values override the user's settings and are not written into them. An app is excluded if any matching rule excludes it, so no rule of the user can lift an exclusion. Each key is read on its own: one that is unknown, or has a value of the wrong kind, is reported, and all others apply. Until that is repaired or the input method restarts, a restriction that was in force before and is now missing stays in force, because it may be the one that is misspelt. A key that is there and restricts nothing, such as `excluded_apps = []`, always lifts it. The keys are in [operations.md](operations.md#deploy-in-an-organisation).

Security controls, the threats they answer and how to check them are in [security.md](security.md).
