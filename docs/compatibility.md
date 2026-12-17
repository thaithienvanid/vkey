# App compatibility

Every app must type Vietnamese correctly: no lost, doubled or misplaced letters. This
page is the checklist for testing that on a real Mac, and the record of the results.

## How to test an app

With vkey selected (**V** in the menu bar) and default settings:

1. Click into a text field and type `Tooi yeeu tieengs Vieetj.` and Space. Expected:
   **Tôi yêu tiếng Việt.**
2. Type `Hoom nay trowif ddepj quas.` Expected: **Hôm nay trời đẹp quá.**
3. Type `Tooi dungf Google Chrome vaf Visual Studio Code.` Expected: **Tôi dùng Google Chrome
   và Visual Studio Code.** (English words stay as typed.)
4. Type `Gox nhaafm: tieengs`, press **Backspace** once, then Space. Expected: **Gõ nhầm: tiến**
5. Type `Bor daaus: uss ww` and Space. Expected: **Bỏ dấu: us w** (a repeated key undoes it).
6. Type `Ddi hocj`, click somewhere else in the text, then type `a`. Expected: **Đi học** is
   untouched and **a** appears where you clicked.
7. In a password field in the app (if it has one), type `matkhau1`. Expected: exactly
   `matkhau1`; vkey never changes passwords.
8. Note whether words are underlined while you type, and what ⌘Z does after a sentence.

The same sentences run automatically on every change, in TextEdit and Terminal on a Mac
(`tests/e2e/macos/drive.swift` in CI).

Then send the result and the matching lines from the log:

```sh
grep -E "activate app=|direct:" ~/Library/Logs/vkey.log | tail -20
```

## Results

| App | Bundle ID | Steps 1–5 | Underline | Undo (step 6) | Password | Tested with |
| --- | --- | --- | --- | --- | --- | --- |
| Notes | com.apple.Notes | Pass | None | | | 0.1.0, macOS 27 |
| TextEdit | com.apple.TextEdit | | | | | |
| Safari | com.apple.Safari | | | | | |
| Mail | com.apple.mail | | | | | |
| Messages | com.apple.MobileSMS | | | | | |
| Google Chrome | com.google.Chrome | | Shown (before the redesign) | | | |
| Firefox | org.mozilla.firefox | | | | | |
| Visual Studio Code | com.microsoft.VSCode | | Shown (before the redesign) | | | |
| Slack | com.tinyspeck.slackmacgap | | | | | |
| Microsoft Word | com.microsoft.Word | | | | | |
| JetBrains IDEs | com.jetbrains.* | | | | | |
| Terminal | com.apple.Terminal | | | | | |
| iTerm | com.googlecode.iterm2 | | | | | |
| Ghostty | com.mitchellh.ghostty | `ww` gave ưư (to retest) | | | | 0.1.0, macOS 27 |
| Rex | com.superlogical.rex | `ww` gave ưư: reports text that differs from the screen (to retest with per-field fallback) | | | | 0.1.0, macOS 27 |

vkey has no built-in list of apps: an app that fails steps 1–5 without underline is a bug
to fix in vkey's general rules (see "Composition" in the design), not an entry to add.
