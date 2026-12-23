# Decisions

Decisions that are expensive to reverse: what was chosen, why, and what was turned down. The maintainer took them in December 2026. When one changes, change its entry here; Git keeps the old text.

## How VKey reaches apps

### Use the systems' input frameworks, not keyboard hooks

A Vietnamese input method changes letters that are already on screen. VKey does it only through InputMethodKit on macOS, the Text Services Framework on Windows, and IBus and Fcitx5 on Linux.

- **Why:** typing needs no Accessibility or Input Monitoring permission, it works on Wayland, and corrections do not race with autocomplete.
- **Price:** four front ends, each with [limits](platforms.md#known-limitations) that VKey cannot remove.
- **Turned down:** a keyboard hook that sends artificial Backspace presses, even as a fallback. It needs broad permissions, does not work on Wayland, and breaks when an app edits the text itself.

### Edit in place first, compose as a fallback

Frameworks let an input method compose a word as *marked* text, which most apps underline. Whether that underline can be hidden is up to the app.

- On macOS and Windows, letters are inserted as ordinary text, and the end of the word is replaced when it changes. VKey composes only in terminals and where the app does not support replacing.
- On Linux, VKey composes, and edits in place only where the user asks for it, because it depends on the app reporting its text correctly.
- Before replacing, VKey confirms that the text before the caret is still the current word. If not, it changes nothing. An app that does not return that text gets composition.
- A composition ends as soon as the app shows that it returns the text, also in the middle of a word. In a chat, every message starts in an empty field, and the app would otherwise take Enter for the end of the composition instead of sending.
- The underline is hidden in the documented way only: no browser detection, no almost invisible colours.

**Price:** an app that VKey does not know yet shows a composition for a letter or so. An app that reports its text late can receive a key without its accent, instead of having the wrong text replaced. A terminal drawn by a web page looks like an ordinary text field, so typing there goes wrong until the user chooses *Compose, then insert*, unless the app is on the built-in list of terminals.

**Turned down:**

- **Always compose.** The simplest way, and the only one that every terminal supports, but with an underline in many apps.
- **Guess which fields are terminals.** The hidden field of xterm.js answers an input method exactly as an editor does. Rules built on the position or timing of its answers would fail in ordinary fields too.
- **Replace text in web terminals in another way.** Tried in Chromium with xterm.js 6.0 and the version in Orca: the field ends up right, but the terminal keeps the old letter or loses the new ones.
- **Style tricks for each browser engine.** No colour works in both, according to their source in December 2026. WebKit (`compositionUnderlines` in `WebViewImpl.mm`) hides only what equals `clearColor` and draws the rest in solid black; Blink (`StyleableMarker::UseTextColor`) draws exactly the transparent colour like the text.

### One macOS input source with an internal mode

VKey registers one input source, keeps Vietnamese and English as a mode inside it, and never asks macOS to change the input source while typing.

- **Why:** switching is immediate and works in sandboxed apps.
- **Price:** the menu bar icon is the same in both modes. The input menu and a badge near the caret show the mode.
- **Turned down:** two input sources. Switching between them failed in sandboxed apps, which fell back to ABC, and it cluttered the input menu.

## How it understands typing

### Render every word again from its raw keys

The engine keeps the raw keys of the word. On every key it renders the whole word again and sends only the difference from what is on screen.

- **Why:** marks and tones in any order, undo and restore all follow from one set of rules.
- **Price:** Backspace removes the last *visible* letter, so the engine also has to find keys for the shortened word. Work per key grows with the word, which is limited to 64 keys.
- **Turned down:** editing the visible word step by step. Less work per key, but every case above becomes a special one.

### Recognise Vietnamese by its spelling rules, not with an English dictionary

A word that cannot be a Vietnamese syllable is shown as typed.

- **Why:** it works for names, code and every other language, there is no list to maintain, and no Vietnamese word is lost because it looks English.
- **Price:** English words that are also valid Telex change: `test` becomes `tét`. Repeating the tone key, Esc, or the user's list of kept words gives the English word.
- **Turned down:** an English dictionary. It would have to choose between two valid readings for the user. The one list that VKey has is for repeated keys only ([why](#a-repeated-key-is-an-undo-list-only-the-english-doubles)).

### A repeated key is an undo; list only the English doubles

Repeating a key undoes its mark, but English also doubles letters: `ress` can begin `research` with the tone taken back, or be part of a word like `message`. No rule about the letters before can tell the two apart. Single letters are far more common, so a repeated key is an undo in every word, except in the English words that are spelled with the double letter.

- `cargo xtask doubles` generates the list of how these words begin from a dictionary and our [corpus](../tests/corpus/README.md); nobody maintains it. It is consulted only after a repeated key undid a mark, and never for a Vietnamese word.
- Each entry ends at the letter that tells the word from all words with a single letter: `offe` for `offer`, but `messag` because of `mesa`. An entry that ends in the double letter (`miss`) or a full stop (`barrel.`) stands for that word alone, because longer words have a single letter: `mistake`, `barely`.
- Some keys spell two words: `d e s s e r t` is `dessert`, and also `desert` with a repeated `s`. Then the double letter wins, so that nobody loses a letter. The exceptions, such as `of` over `off`, are written down in the generator.

**Price:** a word in neither source follows the rule, so its double letter can get lost when it is typed straight through. For 63 of 64,152 words the keys spell another word, and a few such as `trousseau` read as a different one halfway through. The program grows by 14 KB, the repository by the 600 KB dictionary, whose licence has to be kept with copies.

**Turned down:**

- **Rules without a list.** `pass`, `less`, `offer` and `message` would lose a letter.
- **A list written by hand.** An earlier one held 1,600 common words and failed for every other: `reffine`, `himsself`, `inffluence`.
- **Shipping the dictionary.** The same results for 40 times the size.

## How it is built

### One repository, three Cargo workspaces, one shared typing session

The input method, the settings backend and the settings interface are separate workspaces in one repository. Everything that all front ends share is one typing session in `crates/adapter`.

- **Why:** written four times, that logic had drifted apart, and the same faults were fixed several times. Now a fix reaches every system and can be tested on any.
- **Price:** three lock files to keep current.
- **Turned down:** one workspace, because the interface builds only for WebAssembly and Tauri would enter the input method's lock file and audit; several repositories, because versions would have to be coordinated.

### Keep the settings app out of the typing path

The settings app is a separate program in Tauri 2 and Leptos. It runs only while it is open and shares the settings types and the engine with the input method.

- **Why:** the input method has no webview and no network access, and the *Try it* box runs the real engine as WebAssembly.
- **Price:** Tauri and Leptos change quickly, so upgrades need work.
- **Turned down:** a native interface, written three times; a JavaScript framework, with the settings types defined twice.

### Keep settings in TOML files with one owner each

The settings app writes the settings. The input method writes the remembered modes in `state.toml`. Writes are atomic, and the input method watches the folder.

- **Why:** the two are separate processes, and on Windows and with Fcitx5 the input method runs inside other programs. Files need no protocol, port or service, and users can read, back up and edit them.
- **Price:** a file can be broken by hand, so each is read separately and keeps its last good value. Ownership has two exceptions: the settings app resets `state.toml` with *Clear history*, and the input menu changes the method in `config.toml`, which the settings app reads again when its window gets the focus.
- **Turned down:** the systems' settings stores, with a different format each; a local service, with one more process and interface to secure.

## How it reaches users

### Install for the whole machine

VKey installs to `/Library/Input Methods`, `%ProgramFiles%\VKey` or `/usr`, with one administrator prompt that never appears unasked.

- **Why:** sandboxed Mac apps cannot open an input method in the user's folder, IBus reads engines only from the system directory, and registering a Windows text service needs an administrator. Other programs of the user also cannot replace a file that is loaded into every app.
- **Price:** people without administrator rights need someone else to install it. On macOS the installation runs the engine once as root, with only the task of refreshing the list that sandboxed apps read.
- **Turned down:** installing for one user. No prompt, but it failed as described.

### Sign ad hoc until certificates exist

macOS builds are signed ad hoc unless `VKEY_SIGN_IDENTITY` is set, and Windows builds are not signed. Every release has checksums and build attestations.

- **Why:** Apple silicon runs only signed code, but certificates cost money before the first user. Anyone can build and install VKey without an account.
- **Price:** both systems warn about downloaded builds. The Homebrew cask removes the quarantine mark, so its users do not see the macOS warning.
- **Turned down:** requiring certificates from the start. [What is left to do](operations.md#introduce-or-rotate-signing-certificates).
