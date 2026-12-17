# Installing vkey on macOS

vkey needs a Mac with Apple silicon (M1 or later). Installing takes about a minute.

## 1. Get vkey

Download `vkey-macos` from the latest successful
[CI run](https://github.com/thaithienvanid/vkey/actions/workflows/ci.yml)
(open the run, scroll to **Artifacts**) and unzip it. Open `vkey-macos.dmg` and drag
**vkey** into **Applications**.

## 2. Open vkey and follow the setup

Open **vkey** from Applications.

vkey is not notarised by Apple yet (that needs a paid Apple Developer ID), so the first
time macOS says *“Apple could not verify ‘vkey’ is free of malware…”*. This is expected:

1. Click **Done** (not Move to Trash).
2. Open **System Settings → Privacy & Security** and scroll to the bottom.
3. Next to *“vkey was blocked to protect your Mac”*, click **Open Anyway** and confirm.
   The button only shows for about an hour after the warning.
4. Open **vkey** again.

Prefer Terminal? This clears the “downloaded from the internet” flag, after which vkey
opens without the warning:

```sh
xattr -dr com.apple.quarantine /Applications/vkey.app
```

vkey installs its input source and asks macOS to turn it on. macOS asks you twice, in
System Settings: **“Allow “vkey” to enable “vkey – Vietnamese”?”**, then the same for
English. Click **Allow** both times. The window turns green, vkey – Vietnamese is selected and the menu bar shows a **V**; no log-out needed.
If no dialog appears, click **Open Input Sources**, then **+**, search `vkey`, choose
**vkey – Vietnamese** and click **Add**.

**Tip:** macOS's own spelling correction can change Vietnamese words after you type a space
(for example *đi* into *dì*). Turn it off in System Settings → Keyboard → Text Input →
**Edit…** → **Correct spelling automatically**. It also lets you
choose **Telex or VNI** and **try it** in a test box. The window is in Vietnamese when your Mac
is, and you can change the language under **About**.

## 3. Switch to vkey

Click the input menu in the menu bar (the icon near the clock: a flag, “ABC” or “EN”) and
choose **vkey – Vietnamese**. The icon becomes a **V** in a box.

**No input menu in the menu bar?** System Settings → Keyboard → Input Sources → **Edit…**,
then turn on **Show Input menu in menu bar**.

**vkey not in the input menu?** In that same Input Sources window, click **+**, type
`vkey` in the search box, select **vkey – Vietnamese** and click **Add**. If vkey is not
listed at all, open the vkey app once (it installs vkey), then try again.

## 4. Type

Open Notes or TextEdit and type `tieengs vieetj` followed by a space: you get **tiếng việt**.

| You want | Telex | VNI |
| --- | --- | --- |
| á à ả ã ạ | `as` `af` `ar` `ax` `aj` | `a1` `a2` `a3` `a4` `a5` |
| â ê ô | `aa` `ee` `oo` | `a6` `e6` `o6` |
| ă ơ ư | `aw` `ow` `uw` (or just `w` for ư) | `a8` `o7` `u7` |
| đ | `dd` | `d9` |
| Remove the tone | `z` | `0` |

- Marks and tones can go anywhere in the word: `tieengs`, `tieesng` and `tiengse` all give *tiếng*.
- **Typed a mark by mistake?** Press the key again: `uss` → *us*, `ww` → *w*. English words
  with double letters still come out right: *pass*, *coffee*, *office*.
- **Esc** puts back exactly what you typed. **Backspace** deletes one letter (*tiếng* → *tiến*).
- English words that are not Vietnamese stay as typed: *text*, *class*, *windows*.
- **Tap Control and Shift together** (press both, release, nothing else) to switch
  between Vietnamese (**V**) and English (**E**). It applies to every app; to have each
  app remember its own, turn on **Remember language per app** under Apps.

Letters go straight into the text with no underline, in every app. A text field that
can't take corrections in place shows the word underlined until you finish it.

**Terminals and other apps that can't correct in place** are found by vkey on its own, field
by field: it switches them to **Classic mode**, fixing each word by sending Backspace and the
new letters, which works in any app. Classic mode needs your permission once: when macOS
asks, allow vkey (under Privacy & Security → Accessibility, or Device Control and Data
Access on newer macOS). Until then, those fields show the underline instead. To force
classic mode for an app, add it under vkey → **Apps**.

vkey is not signed with an Apple Developer ID yet, so after each **update** macOS may
treat it as a new app: if classic mode stops working, remove vkey from the Accessibility
list (select, **−**) and allow it again.

To keep the underline in an app instead, turn its **Without underline** switch off.

## Settings

Open **vkey** from Applications, or choose **vkey Settings…** from the input menu while
vkey is selected. Every change saves immediately and applies the next time you click into
a text field. Settings live in `~/Library/Application Support/vkey/config.toml`, which you
can also edit by hand:

```toml
version = 1
method = "telex"          # "telex", "simple-telex" or "vni"
tone-style = "old"        # "old" (hòa) or "modern" (hoà)
restore-invalid = true    # keep words that are not Vietnamese as typed
toggle = "ctrl-shift"     # or "off"
per-app-mode = false      # remember Vietnamese/English per app
no-underline = true       # type straight into the text where the app allows it
ui-language = "auto"      # "auto", "en" or "vi"

[apps]                    # exceptions to no-underline, by bundle ID
"com.google.Chrome" = { no-underline = false }
```

## Checking what macOS knows

```sh
~/Library/Input\ Methods/vkey.app/Contents/MacOS/vkey --status
```

prints the installed version and whether each vkey input mode is registered, enabled and
selected. Running it can switch your input back to ABC when it finishes (macOS sees a copy
of vkey quit); the vkey app's **About** shows the same status without that. vkey also keeps a small diagnostic log at `~/Library/Logs/vkey.log` (which app,
which mode, what kind of key and what vkey did, any crash; never the letters you type).
Please include both when reporting a problem. To check a particular app, follow
[the compatibility checklist](compatibility.md).

**Keys stop working after choosing vkey?** Switch back with Control+Space or the input menu
(choose ABC), then send `--status` and the log.

## Updating

Replace **vkey** in Applications with the new one and open it. It updates its input source
by itself.

## Uninstalling

This one line removes vkey completely: the input source, the app, your settings and the log.

```sh
"$HOME/Library/Input Methods/vkey.app/Contents/MacOS/vkey" --unregister; pkill -x vkey; pkill -x vkey-settings; rm -rf ~/Library/Input\ Methods/vkey.app /Applications/vkey.app ~/Library/Application\ Support/vkey ~/Library/Logs/vkey.log; echo "vkey removed"
```

`--unregister` switches vkey off in macOS first, so a later reinstall starts clean.

If vkey still shows in the input menu afterwards, remove it in System Settings → Keyboard
→ Input Sources → **Edit…** (select it, click **−**).
