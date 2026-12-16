# App compatibility

Every app must type Vietnamese correctly: no lost, doubled or misplaced letters. This
page is the checklist for testing that on a real Mac, and the record of the results.

## How to test an app

With vkey selected (**V** in the menu bar) and default settings:

1. Click into a text field and type `tieengs vieetj ddaays laf mootj caau.` followed by
   Return. Expected: **tiếng việt đấy là một câu.**
2. Type `uss ww class ` . Expected: **us w class**.
3. Type `tieengs`, press **Backspace** once, then Space. Expected: **tiến**.
4. Type `vieetj`, then click somewhere else in the text and type `a`. Expected: the earlier
   word is untouched and **a** appears where you clicked.
5. Type `tieengs`, press **Esc**. Expected: **tieengs**.
6. Type `vieetj ` and press **⌘Z**. Note what the undo does.
7. In a password field in the app (if it has one), type `abc1 dd`. Expected: exactly
   `abc1 dd`; vkey never changes passwords.
8. Note whether the word is underlined while you type.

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
| Terminal | com.apple.Terminal | | Shown (by design) | | | |
| iTerm | com.googlecode.iterm2 | | Shown (by design) | | | |
| Ghostty | com.mitchellh.ghostty | `ww` gave ưư (investigating) | Shown (by design) | | | 0.1.0, macOS 27 |
| Rex | com.superlogical.rex | `ww` gave ưư: the app reports text that differs from the screen; vkey now falls back to underline | Shown (after fallback) | | | 0.1.0, macOS 27 |

An app that fails steps 1–5 without underline goes into vkey's built-in list of apps that
keep the underline (`UNDERLINE_APPS` in `crates/config`) until it is fixed.
