# Test plan

How VKey is tested and what must be true before a release. Which test shows which requirement is in [product.md](product.md#functional-requirements).

## Scope

In scope: typing rules, settings files, the four front ends, the settings app, packages and installation. Out of scope: the input frameworks themselves, and apps that do not follow them ([known limitations](platforms.md#known-limitations)).

## Automated tests

| Suite | What it covers | Run it with |
| --- | --- | --- |
| [golden.rs](../crates/engine/tests/golden.rs) | [Tables](../tests/golden/README.md) of keys and expected text for each method, tone style and option, including URLs, Backspace and Esc | `cargo test -p vkey-engine` |
| [corpus.rs](../crates/engine/tests/corpus.rs) | [Vietnamese sentences and English words](../tests/corpus/README.md) typed letter by letter, and with every unwanted mark undone ([results](#accuracy)) | same |
| [engine_tests.rs](../crates/engine/tests/engine_tests.rs) | What is passed to the app, macros, kept words, continuing a word | same |
| [syllable_coverage.rs](../crates/engine/tests/syllable_coverage.rs) | Every well-formed syllable in Telex, Simple Telex and VNI, with marks and tones in every natural order | same |
| [stateful.rs](../crates/engine/tests/stateful.rs) | Random typing with random options: each edit must match the screen, Backspace must remove exactly one letter. Also every combination of up to four keys that carry marks and tones, because random typing rarely hits a particular short word, and a search through all words of up to four letters for a letter key that does nothing | same; raise `PROPTEST_CASES` for a longer run |
| Speed | p99 per key over 50,000 keys, limit 50 µs | `cargo xtask bench` |
| [config](../crates/config/src/lib.rs), [adapter](../crates/adapter/src), [methods](../crates/methods/src/lib.rs), [charset](../crates/charset/src/lib.rs) | Settings files, policy, reloading, shortcut detection, macros, code tables | `cargo test --workspace` |
| Front ends, in `platforms/*/src` | Every decision that does not need the system: key mapping, strategy, commits. On macOS also whole sentences in models of an editor, a libghostty terminal and an xterm.js terminal | `cargo test --workspace` |
| [Settings backend](../app/src-tauri/src/platform) | The macOS installation script, run in a temporary folder; parsing of the Linux settings | `cargo test --manifest-path app/src-tauri/Cargo.toml` |
| [tests/linux](../tests/linux) | Typing through real IBus and Fcitx5 daemons: commits, focus changes, password fields, app rules, in-place editing. The IBus test also checks that the running engine opens only local sockets | `cargo build -p vkey-linux-ibus -p vkey-linux-fcitx5`, then `tests/linux/ibus_e2e.sh` and `tests/linux/fcitx5_e2e.sh` |
| [Settings app](../app/ui/tests/smoke.mjs) | Every section in a browser against a fake backend: accessibility, keyboard use, setup, errors, managed settings | In `app/ui`: `trunk build`, then `node tests/smoke.mjs` (needs Playwright) |
| Packages | Property lists, icons, signatures and network libraries | `cargo xtask verify` on macOS; `cargo xtask build-linux` on Linux |

## Accuracy

Measured by `corpus.rs`, which fails if a result changes.

| Text | Result |
| --- | --- |
| Vietnamese words and sentences in Telex, Simple Telex and VNI, both tone styles, three orders of typing marks | All exact |
| 2,209 English words in VNI | All stay as typed |
| 2,209 English words in Telex, repeating a key whenever a mark appears | All correct except `desert`, which becomes `dessert` |
| 64,152 words, with a whole dictionary, in Telex, both ways of typing | The result is the word, a Vietnamese syllable, or in 63 cases another English word with the same keys ([why](decisions.md#a-repeated-key-is-an-undo-list-only-the-english-doubles)) |
| The same English words in Telex, typed straight through | 2,098 (95.0%) stay as typed |

The English list was compiled for this project and is not weighted by how often words are used. The [111 words that change](../tests/corpus/telex_conflicts.txt) include very common ones such as `is`, `of` and `was`, so the rate in running English text is lower. Nearly all of them spell a Vietnamese syllable in Telex, which rules alone cannot tell apart. Users have three answers: English mode, Esc, and their own list of words to keep.

## Environments

| Where | What runs |
| --- | --- |
| Developer machine | `cargo xtask check`: versions, formatting, Clippy and workspace tests |
| CI, macOS 15 on Apple silicon | `cargo deny check`, `cargo xtask verify --release`, speed test |
| CI, Ubuntu 24.04 | Clippy, workspace and settings backend tests, settings app in a browser, IBus and Fcitx5 tests |
| CI, Ubuntu 22.04 on x86-64 and ARM64 | Workspace tests and packages, by the same workflow that builds a release |
| CI, Windows Server 2022 | Clippy, workspace tests, packages, network library check of the text service, registration of both DLLs |
| Real desktops | The [release checklist](#release-checklist) |

## Known gaps

- The macOS and Windows front ends are never typed through end to end in CI. Their system calls are covered only by the checklist, which has not yet been completed for a release.
- How macOS registers and enables an input method is not tested in CI: it needs a login session and the consent of the user.
- The settings app is tested against a fake backend, so real installation is not automated.
- Memory use, idle CPU use, window opening time and install time are not measured.
- Accessibility has not been audited with a screen reader.
- In CI, typing on Linux is tested on one distribution and x86-64 only, with test clients instead of real apps.

## Defect severity

| Severity | Meaning | Response |
| --- | --- | --- |
| 1 | Text lost, doubled or wrong in ordinary typing; a crash of the host app; typed text exposed | Fix before anything else; blocks a release |
| 2 | VKey cannot be installed, removed or switched, or fails in a listed app | Blocks a release |
| 3 | A feature is wrong but can be worked around | Fix when possible, or document it |
| 4 | Appearance or wording | Fix when possible |

A typing defect is closed only with a test that failed before the fix, where the fault can be reproduced without the system.

## Entry and exit criteria

Start release testing when CI passes on `main` and the changelog lists every user-visible change.

Release when:

- CI passes on the exact commit;
- the checklist is complete on every supported system, and the systems and apps used are written in the release pull request;
- no defect of severity 1 or 2 is open;
- known limits are listed in [platforms.md](platforms.md#known-limitations).

## Release checklist

CI types through real IBus and Fcitx5 daemons. Everything below needs a person and a real desktop.

**Every system**

1. Install from the built package, then upgrade over the previous version while apps are open.
2. Type `tieengs vieejt`, `ddaats nuwowcs`, `password`, `https://google.com.vn` in each app below, with the underline option off and on.
3. Press Backspace until a word is gone. Type a word and press Esc twice. Type `viet`, a space, Backspace, then `ej`: it must become `việt` where text is edited in place.
4. Type part of a word, click elsewhere, then press a tone key: the old word must not change.
5. Type part of a word, then switch windows: the word must appear exactly once.
6. Switch with the shortcut, once quickly and once holding the keys for half a second (macOS). Check that Ctrl+Shift+P and other chords do not switch, and that no modifier feels stuck.
7. Check a password field, an excluded app and an app pinned to English.
8. Dismiss the administrator prompt during install and uninstall: typing must keep working.
9. Uninstall and confirm that VKey is gone from the input menu.

**Apps**

- macOS: Safari, Chrome (page and address bar), Firefox, Notes, Spotlight, VS Code, Excel, IntelliJ IDEA, Slack, Telegram (the Mac App Store app and Telegram Desktop), Terminal, iTerm2, a terminal based on libghostty (Ghostty or Rex), Orca, and the terminal of VS Code set to *Compose, then insert*.
- Windows: with VKey selected, type `1234567890[]` in English and Vietnamese mode first: the same characters must appear. Then Notepad, Word, Edge or Chrome, Firefox, VS Code, Windows Terminal, one Store app, one 32-bit app.
- Linux: GNOME and KDE, on Wayland and X11: Firefox, Chrome, LibreOffice, VS Code, a GTK app, a Qt app, a terminal. Install the ARM64 package on one ARM64 system.

**macOS, typing**

- In each app, start in an empty field and type `ww`, `aa` and `as` quickly: `w`, `â`, `á`, never `ưw`.
- In terminals, also type a second word after a space, after Enter, after Tab, and with some output selected.
- End composed words with a space and with `?` and watch the underline: it must go away in one step, without a flash. Type `keep` and a space: `keep`.
- With the underline option on, it is thin and grey (black in Safari).
- Choose VNI in the input menu: the next word uses it, and the settings app shows it.
- No permission prompt may ever appear while typing. Turn on VoiceOver and switch modes.

**macOS, apps that VKey does not know yet**

Run `defaults delete dev.vkey.inputmethod.vkey AppsReportingCaret` and stop `vkey-ime`.

- In an empty field, an underline may show under the first letter and must be gone by the third.
- In a chat, type `hello`, then Enter, several times: each message must be sent, no line may be added, and no placeholder may stay behind the text.
- In a Google Docs document, type a few words with accents: none may be lost or doubled after the first.

**macOS, installation**

- On a Mac or user account that never had VKey, install and add it *without logging out*: VKey must appear under + → Vietnamese at once, and *Enable automatically* must not ask for the password again.
- Update over an older version while apps are open: VKey must stay in the input menu, and those apps must still receive keys.
- Uninstall and install again without logging out: either the open apps receive keys, or the settings app asks for a new login and the previous input source is selected.
- After the release is published, run `brew upgrade --cask vkey`.
