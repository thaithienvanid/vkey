# Product

What VKey is for, what it must do, and what shows that it does. How it does it is in the [technical specification](tech-spec.md).

## Problem

Vietnamese is written with marks and tones that ordinary keyboards do not have, so people type it through an input method. Many Vietnamese input methods intercept the keyboard and send artificial Backspace presses to correct the text. That approach needs broad permissions on macOS, is not available to ordinary programs on Wayland, and can lose or double letters when an app changes the text at the same time. Input methods that use the system framework avoid this, but often show an underline under every word and change English words by mistake.

## Users

| User | Needs |
| --- | --- |
| Everyday typist | Correct Vietnamese in every app, with nothing to configure |
| Bilingual writer | Mixed Vietnamese and English without constant switching |
| Developer | Code, paths and URLs left alone; terminals and editors that work |
| Person using a screen reader or only a keyboard | Settings and mode changes that are readable and reachable |
| Administrator | Central installation, enforced settings, verifiable packages |

## Goals and success criteria

| Goal | Measured by | Checked by |
| --- | --- | --- |
| Accurate | No known lost, doubled or wrong character in the tested apps at a release | [Test plan](test-plan.md) |
| Fast | Engine time per key: p99 under 50 µs | `cargo xtask bench` |
| Quick to start | Install to first Vietnamese word in under 60 seconds | By hand, before a release |
| Light | Idle input method under 15 MB and no measurable CPU use | `tests/linux/ibus_e2e.sh` measures the memory of the IBus engine; the rest by hand |
| Private | No input method uses the network | [Security checks](security.md#claims-and-how-to-check-them) |
| Needs no tuning | A typical user changes no setting after choosing a method | Judgement; VKey has no telemetry |

## Scope

VKey covers macOS 14 and later on Apple silicon and Intel, Windows 10 and 11 on x64 (including 32-bit apps), and Linux on x86-64 and ARM64 with IBus or Fcitx5 on X11 and Wayland.

Out of scope, and why:

- **A keyboard hook.** It needs broad permissions and causes the faults described above.
- **Cloud features, accounts, telemetry, recording of typing.** An input method must not collect text.
- **Automatic accents or learning from corrections.** Text must never change by a guess the user cannot predict. A user can list words to keep instead.
- **Typing in legacy encodings.** Few current apps need them; the settings app converts text.
- **Other languages and phone keyboards.**
- **Windows on ARM**, for now ([why](platforms.md#known-limitations)).
- **A Mac App Store version.** Its sandbox does not allow installing an input method.

## Functional requirements

*Met* means that the code does it and the last column names the evidence. *Unconfirmed* means that the code is written but has not yet been tried on a real system. *Checklist* and its numbers refer to the [release checklist](test-plan.md#release-checklist).

| ID | Requirement | Accepted when | Status | Evidence |
| --- | --- | --- | --- | --- |
| FR-1 | Type Vietnamese with Telex, Simple Telex or VNI | Every well-formed syllable can be typed, with marks and tones in every natural order | Met | `golden.rs`, `corpus.rs`, `syllable_coverage.rs`, `stateful.rs`, `tests/linux` |
| FR-2 | Place tones in classic (`hòa`) or modern (`hoà`) style | The chosen style applies to every syllable; classic is the default | Met | `golden.rs`, `corpus.rs`, `syllable_coverage.rs`, `stateful.rs`, `tests/linux` |
| FR-3 | Leave words that cannot be Vietnamese as typed, and any word the user chooses | `windows`, `password` and `offer` come out unchanged | Met, except English words that are also valid Telex ([rate](test-plan.md#accuracy)) | `golden.rs`, `corpus.rs`; kept words in `engine_tests.rs` |
| FR-4 | Leave URLs, email addresses, paths and `snake_case` as typed | `https://google.com.vn` is unchanged, while `và/hoặc` keeps its accents | Met | `golden.rs`, `corpus.rs` |
| FR-5 | Let the user undo | Esc restores the typed keys; repeating a tone key types the letter; Backspace removes exactly the last visible letter, or takes back a slip that cost the word its accents, and continues the previous word after deleting the space behind it | Met; continuing a word works only where text is edited in place | `golden.rs`, `corpus.rs`, `syllable_coverage.rs`, `stateful.rs`, `tests/linux` |
| FR-6 | Expand macros, with date and clipboard | A trigger expands at the end of a word; the clipboard is read only when a macro uses it | Met | `engine_tests.rs`, `crates/adapter/src/expansion.rs` |
| FR-7 | Accept custom input methods | A valid file in `methods/` appears in the settings and is used after a reload | Met | `crates/methods/src/lib.rs`, `crates/adapter/src/state.rs` |
| FR-8 | Type without a composition underline where the app allows it | Behaves as described in [platforms.md](platforms.md#composition-underline) | Unconfirmed in real apps | `platforms/macos-imk/src/plan.rs`, `platforms/windows-tsf/src/win_core.rs`, `tests/linux`, checklist 2 |
| FR-9 | Switch between Vietnamese and English from the keyboard | A Ctrl+Shift tap switches; chords such as Ctrl+Shift+P do not; another shortcut can be chosen or the shortcut turned off | Met in unit tests and on Linux; unconfirmed on macOS and Windows | `crates/adapter/src/hotkey.rs`, `tests/linux`, checklist 6 |
| FR-10 | Change the typing method without opening the settings app | On macOS, the input menu offers Telex, Simple Telex and VNI; the choice is used from the next word and is shown in the settings app | Unconfirmed: saving and applying are tested, the menu has not been tried | `crates/adapter/src/state.rs`, checklist, macOS |
| FR-11 | Apply rules per app: start in Vietnamese or English, exclude, choose how text is inserted | A rule takes effect when the app gets focus | Met, except for apps that do not name themselves ([limits](platforms.md#known-limitations)) | `crates/config/src/apps.rs`, `crates/adapter/src/state.rs`, `tests/linux`, checklist 7 |
| FR-12 | Offer the settings app in Vietnamese and English | Every text exists in both languages | Met; a missing translation does not compile | The compiler: each text in `app/ui/src/i18n.rs` needs both languages |
| FR-13 | Apply settings without a restart | A saved change is used from the next word | Met; on Windows a changed policy waits for the app to start or a setting to change | `crates/adapter/src/state.rs` |
| FR-14 | Convert text between Unicode, TCVN3, VNI-Windows and VISCII | Vietnamese text survives a round trip, except capitals with tones in TCVN3, which has none; VISCII matches RFC 1456 | Met | `crates/charset/src/lib.rs` |
| FR-15 | Help report a typing problem | The settings app, and the macOS input menu, open a prefilled GitHub issue that the user can edit before sending. It contains no typed text | Met; the form appears once it is on the default branch | `crates/config/src/ipc.rs`, `app/ui/tests/smoke.mjs` |
| FR-16 | Install, update and remove from the settings app | One administrator prompt; a cancelled prompt leaves a working installation | Unconfirmed on macOS and Windows, where the first tries on macOS failed to enable VKey or left open apps without keys; partly checked on Linux | `app/src-tauri/src/platform/linux` in part, checklist 1, 8, 9 |
| FR-17 | Let an administrator enforce a method, exclusions and no update checks | Forced settings are locked in the app and are not written to the user's files; an unreadable policy is reported | Met | `crates/config/src/store/policy.rs`, `app/ui/tests/smoke.mjs` |

## Non-functional requirements

| ID | Requirement | Accepted when | Status | Evidence |
| --- | --- | --- | --- | --- |
| NFR-1 | No network access from an input method | The dependency rules and the checks of the built files pass | Met on Linux and macOS. The Windows check runs in CI | `deny.toml`, `cargo xtask verify`, `cargo xtask build-linux`, `tests/linux/ibus_e2e.sh`, Windows CI |
| NFR-2 | No record of what is typed | No key is written to disk or a log; the engine wipes a word with the next key or when the caret moves | Met | Code review; see [security.md](security.md) |
| NFR-3 | No special permission to type | No Accessibility, Input Monitoring or administrator prompt while typing | Unconfirmed on macOS and Windows | Checklist, macOS |
| NFR-4 | Left alone in password fields | Behaves as described in [platforms.md](platforms.md#password-fields) | Met on Linux; unconfirmed on macOS and Windows | `tests/linux`, checklist 7 |
| NFR-5 | Speed | p99 under 50 µs per key in the engine | Met | `cargo xtask bench` |
| NFR-6 | A fault in VKey never closes the user's app | No panic crosses into the host | Met by design; not fault-tested | No automated test; code review |
| NFR-7 | Settings survive damage | One broken file does not affect the others and is kept as `.bak` when settings are saved | Met | `crates/config/src/store.rs` |
| NFR-8 | Accessible settings | Usable by keyboard and screen reader; aims at WCAG 2.2 AA | Not audited | `app/ui/tests/smoke.mjs` in part, checklist, macOS |
| NFR-9 | Verifiable releases | Each release has checksums, an SBOM and build attestations | The workflow is written but has not published a release | A published release |
| NFR-10 | Trusted by the operating system | Installs without a warning | Not met: builds are neither notarised by Apple nor signed for Windows | Not met |

## Assumptions

- Apps follow their system's text input interfaces. Where they do not, VKey documents the limit instead of working around it.
- The user, or an administrator, can approve one installation prompt.
- People type words one at a time, separated by spaces or punctuation.

## Risks

| Risk | Effect | Response |
| --- | --- | --- |
| An app reports its text or caret wrongly | A key arrives without its accent | VKey checks the text before replacing it and otherwise changes nothing; per-app setting |
| Another Vietnamese input method runs at the same time | Letters are processed twice | The settings app detects known ones on macOS and Windows and offers to quit them |
| Unsigned builds are blocked or distrusted | Users cannot or will not install | Signing is ready to switch on once certificates exist ([procedure](operations.md#introduce-or-rotate-signing-certificates)) |
| macOS and Windows front ends are tested only by hand | A regression reaches a release | The [release checklist](test-plan.md#release-checklist) is required for every release |
| One maintainer | Slow answers to problems | Procedures are written down in [operations.md](operations.md) |

## Who decides

The maintainer in [CODEOWNERS](../.github/CODEOWNERS) decides on scope, releases and exceptions, openly in pull requests. Correct text comes first, then privacy, then speed; new features come after all three. The project is finished when every requirement above is met and the [release checklist](test-plan.md#release-checklist) is complete on all three systems. The project has no funding, so certificates and test machines depend on the maintainer.

### What only the maintainer can provide

| Needed | For |
| --- | --- |
| Private vulnerability reporting turned on in the repository | The [reporting channel](../SECURITY.md) to work |
| Required CI result and review on `main` | Enforced change control |
| Real macOS, Windows and Linux desktops for the checklist | The first release, `v0.1.0` |
| A paid Apple Developer account and a Windows signing certificate | NFR-10 |
| A monitored address for the Debian package's maintainer field | Contact for Linux users |
| GitHub Actions pinned to commits instead of versions | Protection against a changed action |
| A second reviewer, and a security audit by a third party | Independent confirmation of the [claims](security.md#claims-and-how-to-check-them) |
