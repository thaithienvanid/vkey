# Changelog

Notable changes to VKey. Versions follow [Semantic Versioning](https://semver.org).

## Unreleased

Nothing has been released yet. This is what the first version contains.

### Typing

- Telex, Simple Telex, VNI and custom methods. Marks and tones in any order give the same word.
- English words, URLs, email addresses and paths stay as typed, and so do words you list yourself.
- Repeating a key undoes its mark, also in the middle of a word: `reffine` gives `refine`, while `message` keeps both letters.
- Names such as `Bắc Kạn` and `Hồng Kông`, and amounts such as `200k/tháng`.
- Repeating a key never swallows a letter where there is no mark to undo: `eww`, `meoww`, `WSW` and `wwwroot` stay as typed.
- Backspace removes exactly the last visible letter, brings the accents back after a slip (`tieengsb`), and continues the previous word where text is edited in place. Esc gives back the typed keys.
- Classic or modern tone placement, Quick Telex, capitals at the start of a sentence, and macros with the date or the clipboard.
- No underline while typing, wherever the app allows it. On macOS that is where it shows VKey the text before the caret; elsewhere the word is composed. VKey remembers these apps after a restart. In an app that it does not know yet, only the first letter or so is composed, so that Enter sends a chat message of one word. Password fields are left alone.
- A space or punctuation mark arrives together with the word it finishes, without a flicker.

### Systems

- One typing session for all systems, so shortcuts, app rules and Backspace behave the same everywhere.
- macOS 14 or later, on Apple silicon and Intel: the input menu shows the mode and switches between Telex, Simple Telex and VNI, and VoiceOver announces a switch.
- Windows 10 and 11: 32-bit and 64-bit apps share one mode, shown in the taskbar.
- Linux: IBus and Fcitx5, with packages for Ubuntu 22.04, Debian 12 and later, on x86-64 and ARM64.

### Settings app

- In Vietnamese and English, with a box to try the settings.
- Installs, updates and removes the input method with one administrator prompt, then guides you through enabling it. Apps that are open during an update on macOS keep receiving keys.
- Changes apply from the next word. Changes made elsewhere meanwhile are kept. A broken settings file is reported, kept as `.bak`, and does not affect the others.
- Rules per app, a converter for old encodings, and problem reports that contain nothing you typed.

### Administration

- Managed policy for the method, excluded apps and update checks.
- Every release comes with checksums, a CycloneDX SBOM and build attestations.
