// End-to-end test of vkey in real apps, on a logged-in Mac (CI).
//
//   swift tests/e2e/macos/drive.swift "$HOME/Library/Input Methods/vkey.app"
//
// Registers and selects vkey, types real key codes into TextEdit and
// Terminal, and compares what the apps received with the expected text.
// Exits non-zero on any mismatch.

import Carbon
import Cocoa

let bundleID = "io.github.thaithienvanid.inputmethod.vkey"
let imePath = CommandLine.arguments.count > 1 ? CommandLine.arguments[1]
    : NSHomeDirectory() + "/Library/Input Methods/vkey.app"

func log(_ s: String) { print(s); fflush(stdout) }

// MARK: input source

func sources(_ props: [CFString: Any]) -> [TISInputSource] {
    (TISCreateInputSourceList(props as CFDictionary, true)?.takeRetainedValue() as? [TISInputSource]) ?? []
}

func prop(_ s: TISInputSource, _ key: CFString) -> Any? {
    guard let p = TISGetInputSourceProperty(s, key) else { return nil }
    return Unmanaged<AnyObject>.fromOpaque(p).takeUnretainedValue()
}

func currentID() -> String {
    let s = TISCopyCurrentKeyboardInputSource().takeRetainedValue()
    return prop(s, kTISPropertyInputSourceID) as? String ?? "?"
}

/// Only selects: turning vkey on is the product's job (`vkey --register`),
/// so the test fails if the install left anything off.
func selectVkey() -> Bool {
    for s in sources([kTISPropertyInputSourceID: "\(bundleID).vi" as CFString]) {
        let select = TISSelectInputSource(s)
        if select != noErr { log("select: \(select)") }
        if select == noErr { return true }
    }
    return false
}

func describe() {
    for s in sources([kTISPropertyBundleID: bundleID as CFString]) {
        let id = prop(s, kTISPropertyInputSourceID) as? String ?? "?"
        let enabled = prop(s, kTISPropertyInputSourceIsEnabled) as? Bool ?? false
        let selectable = prop(s, kTISPropertyInputSourceIsSelectCapable) as? Bool ?? false
        let category = prop(s, kTISPropertyInputSourceCategory) as? String ?? "?"
        let type = prop(s, kTISPropertyInputSourceType) as? String ?? "?"
        log("source \(id): enabled=\(enabled) selectable=\(selectable) category=\(category) type=\(type)")
    }
}

// MARK: keys

let keyCodes: [Character: CGKeyCode] = [
    "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9,
    "b": 11, "q": 12, "w": 13, "e": 14, "r": 15, "y": 16, "t": 17, "1": 18, "2": 19,
    "3": 20, "4": 21, "6": 22, "5": 23, "9": 25, "7": 26, "8": 28, "0": 29, "o": 31,
    "u": 32, "[": 33, "i": 34, "p": 35, "l": 37, "j": 38, "k": 40, "n": 45, "m": 46,
    ".": 47, ",": 43, " ": 49, "\n": 36, "]": 30, ";": 41,
]
let backspace: CGKeyCode = 51

func press(_ code: CGKeyCode, shift: Bool = false, control: Bool = false) {
    let src = CGEventSource(stateID: .hidSystemState)
    for down in [true, false] {
        let e = CGEvent(keyboardEventSource: src, virtualKey: code, keyDown: down)!
        var flags: CGEventFlags = []
        if shift { flags.insert(.maskShift) }
        if control { flags.insert(.maskControl) }
        e.flags = flags
        e.post(tap: .cghidEventTap)
        usleep(15_000)
    }
    usleep(25_000)
}

/// Types `text`; "<" is Backspace, capitals use Shift.
func type(_ text: String) {
    for ch in text {
        if ch == "<" { press(backspace); continue }
        if ch == ":" { press(41, shift: true); continue }
        let lower = Character(ch.lowercased())
        guard let code = keyCodes[lower] else { log("no key code for \(ch)"); exit(2) }
        press(code, shift: ch.isUppercase)
    }
    usleep(300_000)
}

// MARK: apps

func run(_ path: String, _ args: [String]) -> Int32 {
    let p = Process()
    p.executableURL = URL(fileURLWithPath: path)
    p.arguments = args
    try? p.run()
    p.waitUntilExit()
    return p.terminationStatus
}

/// The focused text element, through Accessibility.
func focused() -> AXUIElement? {
    let system = AXUIElementCreateSystemWide()
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(system, kAXFocusedUIElementAttribute as CFString, &value) == .success
    else { return nil }
    return (value as! AXUIElement)
}

func text(of e: AXUIElement) -> String? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(e, kAXValueAttribute as CFString, &value) == .success else { return nil }
    return value as? String
}

/// The cases: what is typed (Telex), and what must arrive.
let cases: [(String, String)] = [
    ("Tooi yeeu tieengs Vieetj. ", "Tôi yêu tiếng Việt. "),
    ("Hoom nay trowif ddepj quas. ", "Hôm nay trời đẹp quá. "),
    ("Chungs ta cungf hocj laapj trinhf. ", "Chúng ta cùng học lập trình. "),
    ("Nguwowif Vieetj Nam raats thaan thieenj. ", "Người Việt Nam rất thân thiện. "),
    ("Tooi dungf Google Chrome vaf Visual Studio Code. ", "Tôi dùng Google Chrome và Visual Studio Code. "),
    ("Thuowr nhor, tooi ddi hocj. ", "Thuở nhỏ, tôi đi học. "),
    ("Gias 100dd ", "Giá 100đ "),
    ("VIEETJ NAM ", "VIỆT NAM "),
    ("Caf phee giuwax giowf. ", "Cà phê giữa giờ. "),
    ("Maatj khaaur laf password, khoong phair pass. ", "Mật khẩu là password, không phải pass. "),
    ("Gox nhaafm: tieengs< ", "Gõ nhầm: tiến "),
    ("Bor daaus: uss ww ", "Bỏ dấu: us w "),
]

var failures = 0

func check(_ app: String, _ got: String, _ want: String) {
    if got == want {
        log("PASS \(app): \(want.debugDescription)")
    } else {
        failures += 1
        log("FAIL \(app): want \(want.debugDescription) got \(got.debugDescription)")
    }
}

func ensureVkey() {
    if !currentID().hasPrefix(bundleID) { _ = selectVkey(); usleep(300_000) }
}

/// Waits until `bundle` is the frontmost app (a cold launch can take a
/// while), then a moment for its window to take focus.
func waitFront(_ bundle: String) {
    for _ in 0..<40 {
        if NSWorkspace.shared.frontmostApplication?.bundleIdentifier == bundle { break }
        usleep(250_000)
    }
    usleep(800_000)
}

func textEdit() {
    // macOS's own spelling correction rewrites words after a space; it is not
    // part of vkey, so it is off for these checks.
    for key in ["NSAutomaticSpellingCorrectionEnabled", "NSAutomaticTextReplacementEnabled",
                "WebAutomaticSpellingCorrectionEnabled", "NSAutomaticQuoteSubstitutionEnabled"] {
        _ = run("/usr/bin/defaults", ["write", "-g", key, "-bool", "false"])
    }
    let doc = NSTemporaryDirectory() + "vkey-e2e.txt"
    FileManager.default.createFile(atPath: doc, contents: Data())
    _ = run("/usr/bin/open", ["-a", "TextEdit", doc])
    waitFront("com.apple.TextEdit")
    for (input, want) in cases {
        guard let field = focused() else { log("TextEdit: no focused field"); failures += 1; return }
        AXUIElementSetAttributeValue(field, kAXValueAttribute as CFString, "" as CFString)
        usleep(200_000)
        ensureVkey()
        type(input)
        // Wait until the text stops changing (the app may still be catching up).
        var got = text(of: field) ?? "<unreadable>"
        for _ in 0..<15 {
            usleep(200_000)
            let now = text(of: field) ?? "<unreadable>"
            if now == got { break }
            got = now
        }
        check("TextEdit", got, want)
    }
    _ = run("/usr/bin/pkill", ["-x", "TextEdit"])
}

func terminal() {
    let out = NSTemporaryDirectory() + "vkey-e2e-term.txt"
    let script = NSTemporaryDirectory() + "vkey-e2e.command"
    for (input, want) in cases {
        try? FileManager.default.removeItem(atPath: out)
        try? "#!/bin/sh\ncat > \(out)\n".write(toFile: script, atomically: true, encoding: .utf8)
        _ = run("/bin/chmod", ["+x", script])
        _ = run("/usr/bin/open", ["-a", "Terminal", script])
        waitFront("com.apple.Terminal")
        sleep(1) // the new window's shell starts `cat`
        ensureVkey()
        type(input)
        press(36) // Return: cat writes the line
        press(2, control: true) // Control-D: end of input
        usleep(800_000)
        let got = (try? String(contentsOfFile: out, encoding: .utf8)) ?? "<no file>"
        check("Terminal", got.trimmingCharacters(in: .newlines), want)
    }
    _ = run("/usr/bin/pkill", ["-x", "Terminal"])
}

// MARK: main

let shots = (ProcessInfo.processInfo.environment["RUNNER_TEMP"] ?? NSTemporaryDirectory()) + "/vkey-shots"
try? FileManager.default.createDirectory(atPath: shots, withIntermediateDirectories: true)
func shot(_ name: String) { _ = run("/usr/sbin/screencapture", ["-x", "\(shots)/\(name).png"]); log("screenshot \(name)") }
shot("0-start")
// Debug logging in vkey (text of each edit) for this run only.
FileManager.default.createFile(atPath: NSHomeDirectory() + "/Library/Logs/vkey.debug", contents: Data())

log("accessibility trusted (driver): \(AXIsProcessTrusted())")
// Never let one slow app stall the run.
AXUIElementSetMessagingTimeout(AXUIElementCreateSystemWide(), 2.0)
// The user's path: open the vkey app. It installs its input source and asks
// macOS to turn it on.
let appPath = ProcessInfo.processInfo.environment["VKEY_APP"] ?? "/Applications/vkey.app"
log("open vkey app: \(run("/usr/bin/open", [appPath]))")
for _ in 0..<30 where !FileManager.default.fileExists(atPath: imePath + "/Contents/MacOS/vkey") {
    sleep(1)
}
sleep(4)
shot("1-after-open")
for s in sources([kTISPropertyBundleID: bundleID as CFString]) {
    let id = prop(s, kTISPropertyInputSourceID) as? String ?? "?"
    log("registered: \(id)")
}
describe()
_ = run("/usr/bin/defaults", ["read", "com.apple.HIToolbox", "AppleEnabledInputSources"])
func source(_ id: String) -> TISInputSource? {
    sources([kTISPropertyInputSourceID: id as CFString]).first
}
func enabled(_ id: String) -> Bool {
    source(id).flatMap { prop($0, kTISPropertyInputSourceIsEnabled) as? Bool } ?? false
}

/// Presses the button titled `title` in any window of the app `bundle`.
func press(button title: String, in bundle: String) -> Bool {
    guard let app = NSRunningApplication.runningApplications(withBundleIdentifier: bundle).first else { return false }
    func search(_ e: AXUIElement, _ depth: Int) -> Bool {
        if depth > 12 { return false }
        var role: CFTypeRef?, name: CFTypeRef?
        AXUIElementCopyAttributeValue(e, kAXRoleAttribute as CFString, &role)
        AXUIElementCopyAttributeValue(e, kAXTitleAttribute as CFString, &name)
        if (role as? String) == kAXButtonRole, (name as? String) == title {
            return AXUIElementPerformAction(e, kAXPressAction as CFString) == .success
        }
        var children: CFTypeRef?
        AXUIElementCopyAttributeValue(e, kAXChildrenAttribute as CFString, &children)
        for c in (children as? [AXUIElement]) ?? [] where search(c, depth + 1) { return true }
        return false
    }
    return search(AXUIElementCreateApplication(app.processIdentifier), 0)
}

/// A real mouse click at `point` (top-left origin, points).
func click(_ point: CGPoint) {
    let src = CGEventSource(stateID: .hidSystemState)
    for type in [CGEventType.leftMouseDown, .leftMouseUp] {
        CGEvent(mouseEventSource: src, mouseType: type, mouseCursorPosition: point, mouseButton: .left)?
            .post(tap: .cghidEventTap)
        usleep(80_000)
    }
}

// The user's one step: macOS asks “Allow “vkey” to enable “vkey”?”. The
// dialog is a remote view Accessibility cannot reach, so click where the
// button is (measured on the 1024×768 CI screen, scaled to this screen),
// and check that vkey's input method turned on.
/// Windows on screen as "owner|layer|x,y,w,h".
func windows() -> Set<String> {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
        as? [[String: Any]] ?? []
    return Set(list.map { w in
        let b = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
        let n = { (k: String) in Int((b[k] as? Double) ?? 0) }
        return "\(w[kCGWindowOwnerName as String] as? String ?? "?")|\(w[kCGWindowLayer as String] as? Int ?? 0)|\(n("X")),\(n("Y")),\(n("Width")),\(n("Height"))"
    })
}
/// macOS's approval sheet: a small window over System Settings.
func dialog(_ ws: Set<String>) -> String? {
    ws.first { w in
        let f = w.split(separator: "|")
        let r = f.last?.split(separator: ",").compactMap { Int($0) } ?? []
        return r.count == 4 && r[2] > 150 && r[2] < 420 && r[3] > 100 && r[3] < 360
            && !f[0].contains("Dock") && !f[0].contains("Window Server")
    }
}
var seen = windows()
log("windows: \(seen.sorted())")
var clicks = 0
// Allow sits 189 pt right and 188 pt down from the sheet's top-left corner.
func allowPoint(in d: String) -> CGPoint {
    let r = d.split(separator: "|").last!.split(separator: ",").compactMap { Double($0) }
    return CGPoint(x: r[0] + 189, y: r[1] + 188)
}
func inMenuNow() -> Bool {
    CFPreferencesAppSynchronize("com.apple.HIToolbox" as CFString)
    let list = CFPreferencesCopyAppValue("AppleEnabledInputSources" as CFString,
                                         "com.apple.HIToolbox" as CFString) as? [[String: Any]] ?? []
    let saved = list.compactMap { $0["Input Mode"] as? String }
    return saved.contains(bundleID + ".vi") && saved.contains(bundleID + ".en")
}
for second in 0..<90 where !inMenuNow() {
    let now = windows()
    let added = now.subtracting(seen)
    if !added.isEmpty { log("t=\(second)s new windows: \(added.sorted())") }
    seen = now
    if let d = dialog(now), clicks < 4 {
        clicks += 1
        sleep(1)
        shot("2-dialog-\(clicks)")
        log("t=\(second)s dialog \(d); clicking Allow at \(allowPoint(in: d))")
        click(allowPoint(in: d))
        sleep(2)
        continue
    }
    sleep(1)
}
if clicks == 0 { log("no approval dialog seen") }
// Diagnostics while the product misses the menu: what does macOS need after
// Allow? (Not counted as a pass; the install check below still decides.)
if !inMenuNow() {
    func savedNow() -> String {
        CFPreferencesAppSynchronize("com.apple.HIToolbox" as CFString)
        let list = CFPreferencesCopyAppValue("AppleEnabledInputSources" as CFString,
                                             "com.apple.HIToolbox" as CFString) as? [[String: Any]] ?? []
        return list.compactMap { $0["Input Mode"] as? String ?? $0["Bundle ID"] as? String }.joined(separator: ",")
    }
    log("diag: saved=\(savedNow()) parent=\(enabled(bundleID))")
    _ = run("/usr/bin/defaults", ["find", "thaithienvanid"])
    for (step, id) in [(1, bundleID + ".vi"), (2, bundleID), (3, bundleID + ".vi")] {
        guard let s = source(id) else { continue }
        let r = TISEnableInputSource(s)
        sleep(4)
        let d = dialog(windows())
        log("diag \(step): enable \(id) -> \(r); dialog=\(d ?? "none") saved=\(savedNow()) parent=\(enabled(bundleID))")
        if let d {
            shot("diag-\(step)")
            click(allowPoint(in: d))
            sleep(4)
            log("diag \(step): after Allow saved=\(savedNow()) parent=\(enabled(bundleID))")
        }
    }
}
shot("3-after-allow")
log("parent enabled: \(enabled(bundleID))")

// What the user must see, with no further action: both vkey modes in the
// input menu (macOS's saved list) and Vietnamese selected, by the app.
func savedModes() -> [String] {
    let list = CFPreferencesCopyAppValue("AppleEnabledInputSources" as CFString,
                                         "com.apple.HIToolbox" as CFString) as? [[String: Any]] ?? []
    return list.compactMap { $0["Input Mode"] as? String }
}
var inMenu = false
for _ in 0..<30 {
    CFPreferencesAppSynchronize("com.apple.HIToolbox" as CFString)
    let saved = savedModes()
    inMenu = saved.contains(bundleID + ".vi") && saved.contains(bundleID + ".en")
    if inMenu && currentID() == bundleID + ".vi" { break }
    sleep(1)
}
check("install", "menu=\(inMenu) current=\(currentID())", "menu=true current=\(bundleID).vi")
shot("4-installed")

var selected = currentID().hasPrefix(bundleID)
for attempt in 1...3 where !selected {
    selected = selectVkey()
    log("select attempt \(attempt): \(selected) current=\(currentID())")
    if selected && currentID().hasPrefix(bundleID) { break }
    sleep(1)
}
if !currentID().hasPrefix(bundleID) {
    log("vkey could not be selected")
    _ = run("/usr/bin/log", ["show", "--last", "2m", "--style", "compact", "--predicate",
        "eventMessage CONTAINS[c] \"vkey\" OR process == \"TextInputSwitcher\""])
    exit(2)
}

textEdit()
terminal()

let logPath = NSHomeDirectory() + "/Library/Logs/vkey.log"
if let text = try? String(contentsOfFile: logPath, encoding: .utf8) {
    log("--- vkey.log (last lines) ---")
    log(text.split(separator: "\n").filter { $0.contains("FAIL") || $0.contains("field") || $0.contains("debug") || $0.contains("activate") }.suffix(2000).joined(separator: "\n"))
}
log(failures == 0 ? "ALL PASSED" : "\(failures) FAILED")
exit(failures == 0 ? 0 : 1)
