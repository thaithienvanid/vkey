# VKey

[Tiếng Việt](README.vi.md)

A Vietnamese keyboard for macOS, Windows and Linux, built on each system's own input framework.

- **Accurate.** Telex, Simple Telex, VNI, or your own method. Type marks and tones in any order; English words, URLs, email addresses and file paths stay as typed.
- **No underline** while you type, wherever the app allows it ([details](docs/platforms.md#composition-underline)).
- **Private.** The input method never uses the network. No accounts, no telemetry. Typing needs no special permission.
- **Yours to adjust.** Per-app rules, macros with `{date}` and `{clipboard}`, classic or modern tone placement, and a converter for old encodings.

## Install

Installing asks once for an administrator password, because every system keeps shared input methods in a protected folder.

### macOS 14 or later

```sh
brew tap thaithienvanid/vkey https://github.com/thaithienvanid/vkey
brew install --cask vkey
```

Or download the `.dmg` from [Releases](https://github.com/thaithienvanid/vkey/releases) and drag **VKey** to **Applications**. Then open **VKey** and click **Install VKey**.

**VKey** then guides you through enabling it. If macOS leaves that step to you, open **System Settings → Keyboard → Input Sources → Edit… → + → Vietnamese** and add **VKey**. You should not need to log out. If an app receives no keys from VKey, for example after `brew upgrade`, log out and back in once ([help](docs/platforms.md#macos-setup)).

To uninstall, run `brew uninstall --cask vkey`. Add `--zap` to remove your settings and macros too.

### Windows 10 or 11, x64

Download the `-setup.exe` from [Releases](https://github.com/thaithienvanid/vkey/releases) and run it. It opens **VKey** at the end, which helps you add the keyboard.

### Linux, with IBus or Fcitx5

On Ubuntu 22.04, Debian 12 or later, download the `.deb` from [Releases](https://github.com/thaithienvanid/vkey/releases) and install it:

```sh
sudo apt install ./vkey_*_amd64.deb   # arm64 on ARM
```

On other distributions with IBus, extract the `.tar.gz` at the root of the file system. For Fcitx5 there, [build the addon](docs/platforms.md#linux-setup).

```sh
sudo tar -xzf VKey-*-linux-x86_64.tar.gz -C /   # aarch64 on ARM
```

Log out and back in, open **VKey** and click **Enable automatically**, or add **VKey** to your input sources yourself. KDE Plasma on Wayland needs [one more step](docs/platforms.md#linux-setup).

## Use

| | |
| --- | --- |
| Switch between Vietnamese and English | Tap Ctrl + Shift (⌃⇧), or choose another shortcut in the settings |
| Undo the marks in a word | Esc |
| Type a tone key as a letter | Press it twice and go on: `tesst` → `test`, `ressearch` → `research` |
| Always keep a word as typed | Add it in the settings, under **Smart** |

## Documentation

- [Platform behaviour](docs/platforms.md): underline, permissions, known limitations
- [Security and privacy](docs/security.md): what VKey claims and how to check it
- [Deploying in an organisation](docs/operations.md#deploy-in-an-organisation): unattended installation and managed settings
- [All documents](docs/README.md), [Contributing](CONTRIBUTING.md), [Changelog](CHANGELOG.md)

## Links

- Source & issues: [github.com/thaithienvanid/vkey](https://github.com/thaithienvanid/vkey)
- Support development: [ko-fi.com/thaithienvanid](https://ko-fi.com/thaithienvanid)

## Licence

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT licence ([LICENSE-MIT](LICENSE-MIT))

at your option.

The list of English words with double letters comes from SCOWL, which has [its own licence](tests/corpus/dictionary-LICENCE.txt).

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in VKey by you, as defined in the Apache-2.0 licence, shall be dual licensed as above, without any additional terms or conditions.
