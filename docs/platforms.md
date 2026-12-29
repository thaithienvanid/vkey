# Platform behaviour

How VKey behaves on each system and what it cannot do. What to try by hand before a release is in the [test plan](test-plan.md#release-checklist).

## Permissions

| | To install | To type |
| --- | --- | --- |
| macOS | Administrator password, once per install or update | None (no Accessibility or Input Monitoring) |
| Windows | Administrator approval, once per install or update | None |
| Linux | Administrator password, once per install or update | None |

Text services must be installed for the whole machine on every system: sandboxed Mac apps and Windows Store apps cannot load them from a user's folder, and IBus only looks in the system directory.

## macOS setup

The settings app installs VKey, makes it known to macOS and asks macOS to enable it. Recent versions of macOS may ask you first, or leave the step to you. *This has not been confirmed on every version of macOS.*

| If | Do this |
| --- | --- |
| The settings app stays at *Enable* | Click **Open settings…**, then Input Sources → Edit… → **+** → Vietnamese → **VKey**. The settings app notices it by itself |
| VKey is not in that list | Close System Settings, click **Enable automatically** in VKey, and look again. This does not ask for the password again |
| It is still missing | Log out and in once, and please [report it](https://github.com/thaithienvanid/vkey/issues) with your version of macOS |
| Apps receive no keys while VKey is selected | Select ABC to go on typing, then log out and in once. This can happen after removing and installing VKey without a new login |
| The shortcut does nothing | Check that VKey is selected in the input menu. Press Control and Shift together and release both within a second |

## Linux setup

| | |
| --- | --- |
| Packages | For x86-64 and ARM64. `.deb` for Ubuntu 22.04, Debian 12 and later, with IBus and Fcitx5. `.tar.gz` for other systems with glibc 2.35 or later, with IBus only |
| Fcitx5 on other distributions | Build the addon: `cargo build --release -p vkey-linux-fcitx5`, then CMake in `platforms/linux-fcitx5` |
| KDE Plasma on Wayland | Plasma must start the input method itself. Quit Fcitx5 if it is running, open System Settings → Keyboard → Virtual Keyboard, and choose *Fcitx 5* or *IBus Wayland* ([more](https://wiki.archlinux.org/title/Fcitx5)). The settings app opens this page for you |
| Settings with Fcitx5 | In the menu of the input method (*VKey Settings*), or from the application menu; not in Fcitx5's own configuration tool |

## Composition underline

Input methods can put a word on screen in two ways.

- **In-place editing** (`direct_replace`): each letter is ordinary text, and VKey replaces the end of the word when a tone or mark changes it. There is no composition, so there is nothing to underline.
- **Composition** (`hidden_preedit`): the word stays "marked" until it is finished. VKey asks for no underline, but the app decides what to draw.

| | Auto uses | When composing, the underline is hidden in | It stays visible in |
| --- | --- | --- | --- |
| macOS | In-place editing, except in terminals, in apps that do not report the caret and the text before it, and for the first letter or so in an empty field until the app has shown that it reports one | AppKit and WebKit (Safari, Mail) | Chromium and Electron, Firefox, terminals that draw their own |
| Windows | In-place editing, except in terminals and contexts that do not allow it | Apps that honour TSF display attributes, including Chromium and Electron | Apps that draw their own composition style |
| Linux | Composition | GTK and Qt | Chromium and Electron; apps using GNOME's Wayland text input |

Under Fcitx5, some older apps, such as X11 terminals and games, cannot show a composition at all. The word then appears in a small window of Fcitx5 until it is finished.

On Linux, in-place editing is available per app under **Apps**. It needs an app that reports the text around the caret; otherwise VKey composes the word as usual.

Before replacing anything, VKey checks that the text in front of the caret is still the word being typed. If it is not, for example after a click elsewhere, nothing is changed.

To show the underline everywhere it is supported, turn on **Show underline while typing**.

## Password fields

- **macOS** switches to a plain keyboard in secure fields, so VKey never sees them.
- **Windows** and **IBus**: VKey passes every key through when the app marks the field as a password or PIN.
- **Fcitx5** does not send password fields to input methods by default, and VKey ignores them if it is set to.

An app that does not mark its password field cannot be recognised.

## Known limitations

**Every system**

- English words that are also valid Telex change: `test` becomes `tét` ([how often](test-plan.md#accuracy)). Type the tone key twice (`tesst`), press Esc, or add the word under **Smart** to keep it always.
- Backspace continues the previous word only where text is edited in place. When composing, a tone key typed there is a letter.
- Words in other languages of Vietnam, such as `Krông`, cannot be typed with accents where Vietnamese spelling does not allow them, unless you turn off restoring words under **Smart**. Names such as `Bắc Kạn` and `Hồng Kông` work.
- Repeating a key to undo a mark can be mistaken for an English double letter, or the other way round: `mousse` becomes `mouse`. Press the key a third time or Esc, or add the word under **Smart**. Common words are [told apart by a list](decisions.md#a-repeated-key-is-an-undo-list-only-the-english-doubles).
- VKey does not type in legacy encodings. The settings app converts text to and from them. TCVN3 has no capitals with tones (`CỘNG` becomes `CộNG`), and symbols that an encoding lacks, such as `×` or `ñ`, can turn into letters. The converter warns about both.

**macOS**

- An app that reports its caret late during very fast typing can receive a key without its accent.
- In an app where VKey has never been used, a word in an empty field starts composed, with an underline in Chromium. As soon as the app shows that it reports the word, usually at the second letter, VKey goes on in place, and later also begins there in place, after a restart too.
- While a word is composed, some apps treat Enter as part of the composition: a chat can start a new line instead of sending. Some also draw their placeholder text over the word. VKey cannot change either, so it composes as little as possible. An app that never reports its text is always composed.
- A field that hides its text as soon as it is typed can cost the first word its accents. VKey then composes in that field.
- When VKey composes in Chromium and Electron, the underline cannot be hidden ([why](decisions.md#edit-in-place-first-compose-as-a-fallback)).
- Terminals inside web-based and Java apps (VS Code, Cursor, JetBrains IDEs) cannot be told apart from the editors next to them. Replaced text does not reach the terminal, so `ww` can give `ưw`. If you type there, set the app to *Compose, then insert* under **Apps** ([why](decisions.md#edit-in-place-first-compose-as-a-fallback)).
- Apps that are mainly a terminal, such as Hyper, Tabby and Orca, are composed everywhere, also in their other text fields. This can be changed under **Apps**.
- The shortcut works only while VKey is the selected input source, and not in excluded apps.
- Release builds are signed ad hoc and not notarised, so macOS asks for confirmation the first time.

**Windows**

- Builds are not signed, so SmartScreen can warn about them.
- ARM64 builds are not provided, and the x64 build does not work in native ARM64 apps, which cannot load its text service. Both kinds of app share one registry entry for it, so a second DLL is not enough: support needs an ARM64X build, an installer for it, and an ARM64 PC to test on.
- Windows Store apps may not be allowed to read the settings of the user. VKey would then use the defaults there: Telex and no rules of the user. This has not been tried on Windows.
- Ctrl+Shift+click within 0.4 seconds counts as a tap of the shortcut, because Windows does not report clicks to VKey. The same is true on Linux.

**Linux**

- Per-app rules need an app that tells the input framework its name. Under IBus, GNOME Shell on Wayland, Qt and XIM clients do not.
- In an empty field, the first word is composed even when in-place editing is on, because IBus does not report empty text.
- On GNOME with Wayland, clicking elsewhere in the middle of a composed word has not been tried on a real desktop.
- Fcitx5 remembers only copied text. After you copy a picture, a clipboard macro inserts the text copied before it.
- There is no package repository, so updates are installed by hand. Removing the package leaves VKey in each user's list of input methods.
