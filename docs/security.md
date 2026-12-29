# Security and privacy assurance

An input method sees everything you type, so its claims should be checkable. This document states what VKey claims, what backs each claim, and how you can test it. **Nothing here has been verified by a third party.** To report a vulnerability, see [SECURITY.md](../SECURITY.md).

## Claims and how to check them

| Claim | Backed by | Evidence |
| --- | --- | --- |
| The input method never uses the network | Banned crates; local sockets only under IBus; a check of every built input method file; a check of the running IBus engine | [deny.toml](../deny.toml), [xtask](../xtask/src/main.rs), [CI](../.github/workflows/ci.yml), [tests/linux](../tests/linux) |
| Keys are not recorded | The engine wipes the buffers that hold words; the only system log lines are connection and app errors | [engine](../crates/engine/src/lib.rs), [macOS bridge](../platforms/macos-imk/objc/VKeyIMKBridge.m) |
| Typing needs no special permission | Only the systems' input frameworks are used | [Decision](decisions.md#use-the-systems-input-frameworks-not-keyboard-hooks) |
| Settings are private to the user | Folders `0700`, files `0600` on macOS and Linux | [config](../crates/config/src/store.rs) and its tests |
| Only the settings app connects, and only if allowed | `check_update` stops unless the option is on and no policy forbids it. It uses the system's `curl`, HTTPS only, and accepts at most 1 MiB | [settings backend](../app/src-tauri/src/main.rs) |
| Packages come from this repository's workflow | Build attestations | [release.yml](../.github/workflows/release.yml) |

### Inspect the installed files

Look for network libraries (`CFNetwork`, `Network.framework`, `libcurl`, `libssl`, `ws2_32.dll`, `winhttp.dll`, `wininet.dll`). There should be none. Functions that look up host names, such as `getaddrinfo`, should be missing too, with one exception: `vkey-ibus` contains a general D-Bus library that could also use TCP. VKey never lets it: it opens the local socket itself and [refuses every other address](../platforms/linux-ibus/src/dbus.rs), which a unit test covers and the running engine is checked for. The process behind that socket must also belong to the same user.

macOS:

```sh
otool -L "/Library/Input Methods/vkey-ime.app/Contents/MacOS/vkey-ime"
nm -u "/Library/Input Methods/vkey-ime.app/Contents/MacOS/vkey-ime" | grep -E 'NSURLSession|_connect$|_sendto$|_getaddrinfo$'
```

Linux. The second command is for the Fcitx5 addon, whose folder can differ:

```sh
readelf -W --dynamic /usr/lib/vkey/vkey-ibus | grep NEEDED
readelf -W --dyn-syms /usr/lib/x86_64-linux-gnu/fcitx5/vkey.so | grep -E 'getaddrinfo|gethostbyname|res_query'
```

Windows, in a Visual Studio developer prompt:

```bat
dumpbin /dependents "%ProgramFiles%\VKey\vkey_tsf.dll"
```

### Watch it run

Type for a while, then list the network connections of the input method. The output should be empty.

macOS:

```sh
lsof -nP -a -i -p "$(pgrep -x vkey-ime)"
```

Linux, with IBus:

```sh
lsof -nP -a -i -p "$(pgrep -x vkey-ibus)"
```

To see every socket the Linux engine opens while you type, trace it. Only `AF_UNIX` should appear:

```sh
sudo strace -f -e trace=socket,connect -p "$(pgrep -x vkey-ibus)"
```

On Windows and with Fcitx5, VKey runs inside another process, so a connection there does not show who made it. Inspect the file instead.

### Check the settings files

```sh
ls -la ~/.config/vkey                              # Linux
ls -la ~/Library/Application\ Support/vkey         # macOS
```

The folder should show `drwx------` and each file written by VKey `-rw-------`. All files are plain text.

### Check a download

These steps need a published release.

```sh
sha256sum --check --ignore-missing SHA256SUMS                    # Linux
shasum -a 256 --check --ignore-missing SHA256SUMS                # macOS
gh attestation verify VKey-X.Y.Z-macos-universal.dmg --repo thaithienvanid/vkey
jq -r '.components[] | "\(.name) \(.version)"' VKey-sbom.cdx.json
```

The checksum shows that the file is complete, the attestation that this repository's workflow built it. The SBOM lists the Rust crates that the packages contain, on any system, with their checksums, and the word list.

### Repeat the project's own checks

```sh
cargo deny check                    # licences, sources, advisories, banned crates
cargo xtask verify --release        # macOS: tests, linked libraries, signatures
cargo xtask build-linux --release   # Linux: packages and the check of both files
tests/linux/ibus_e2e.sh             # Linux: a real daemon, including open sockets
```

## Threat model

**Assets:** typed text, the clipboard, personal macros and app rules, and the ability to run code in other apps, which every input method has on Windows.

**Actors:** a remote attacker, another program running as the same user, someone who tampers with a download or a dependency, and a contributor who makes a mistake or acts in bad faith.

**Not defended against:** an administrator or malware with administrator rights, a compromised operating system, and what an app does with text after it has received it.

**Trust boundaries**

```mermaid
flowchart LR
    app["Apps"] <--> ime["Input method<br/>no network access"]
    files["Settings files<br/>writable by the user"] --> ime
    policy["Managed policy<br/>writable by administrators"] --> ime
    ui["Settings app"] --> files
    ui -. "only if turned on" .-> gh["GitHub"]
    build["CI build"] --> pkg["Package"] --> ime
```

| Threat | Control | What remains |
| --- | --- | --- |
| Typed text leaves the computer | The input method never uses the network | On Linux, Fcitx5 has its own process and connections. VKey only adds a library to it |
| Typed text is stored | The current word and the one before it are held in memory, and wiped with the next key or when the caret moves; no key is logged; `vkey-ibus` turns off its core dumps | On Linux, the text around the caret, until the app reports other text; short-lived copies made while a word is rendered, and copies made by the system or the app. They can end up in the swap space, or in a crash dump of the app where VKey runs inside it (Windows, Fcitx5) |
| Passwords are processed | Password fields are skipped | Fields that the app does not mark ([details](platforms.md#password-fields)) |
| The clipboard is read without need | It is read only to expand a macro that uses it, and adds at most 64 KiB to it, however often the macro names it | |
| Another program replaces the input method | Only administrators can write where it is installed. On macOS and Linux the command that you approve contains a digest of the engine, so files exchanged while the prompt is open are refused | On macOS, the settings app copies the engine it contains and runs it once as root, to register it. A program that can change `VKey.app` before the prompt appears gains the same rights |
| Another program edits the settings | Files are readable and writable by the user only (macOS, Linux); size limit of 1 MiB; values are validated | A program running as the same user can change macros or methods |
| A fault takes other apps down | Panics are caught before they reach another language | Faults in `unsafe` code; no fuzzing of the front ends |
| The settings window loads remote content | Local-only content security policy without inline code; the window can open only three fixed addresses and the report form | |
| A download is altered | HTTPS, `SHA256SUMS`, build attestations | Builds are not notarised by Apple or signed for Windows |
| A dependency is malicious | Lock files, allowed sources and licences, a ban on network crates, SBOM | CI actions are pinned to versions, not commits |
| A harmful change is merged | Pull requests are required on `main`; CI | No second reviewer and no enforced CI result |

## Safe defaults

These are the defaults for a new user, from [`crates/config`](../crates/config/src/schema.rs).

| Setting | Default | Why |
| --- | --- | --- |
| `check_updates_opt_in` | Off | VKey makes no connection unless you allow it |
| `per_app_memory` | Off | VKey does not keep a list of the apps you use |
| `context_hints` | Off | The current app does not change how VKey behaves |
| Example macros | Off | No macro runs until you turn it on or add one |

There is no telemetry, crash reporting or account, so there is nothing to turn off. VKey stores only your settings, app rules, macros, custom methods and, if you turn on per-app memory, the mode of each app. On macOS it also keeps the IDs of apps in which text can be edited in place. Uninstalling with `brew uninstall --cask --zap vkey` removes them; on other systems, delete the [settings folder](tech-spec.md#configuration).

*Report a problem* in the settings app opens a GitHub form in your browser with the VKey version, the system and the input method settings filled in. The same item in the macOS input menu adds the identifier of the app you are using. It contains nothing you typed, and it becomes public only if you submit it.

## SOC 2

**VKey has no SOC 2 report and must not claim one, or call itself "SOC 2 certified" or "compliant".** SOC 2 is an independent auditor's report on the controls of an *organisation* that provides a service, not a certificate for software. An organisation that ships VKey can use this document and the [procedures](operations.md) as evidence in its own audit. It would still need what is listed in [product.md](product.md#what-only-the-maintainer-can-provide), and access reviews, incident records, a dated risk assessment, a review of suppliers such as GitHub, and copies of CI runs and reviews, because GitHub deletes logs after a while.
