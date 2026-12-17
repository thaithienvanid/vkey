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
    ".": 47, ",": 43, " ": 49, "\n": 36, "]": 30,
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

/// The cases: what is typed, and what must arrive.
let cases: [(String, String)] = [
    ("tieengs vieetj ", "tiếng việt "),
    ("ddaays laf mootj caau.", "đấy là một câu."),
    ("nguowif dduowcj truwowngf ", "người được trường "),
    ("hoaf khoer thuys quyeens giaf ", "hòa khỏe thúy quyến già "),
    ("uss ww ", "us w "),
    ("pass boss office coffee text class ", "pass boss office coffee text class "),
    ("when wrong switch ", "when wrong switch "),
    ("thuowr 100dd ", "thuở 100đ "),
    ("tieengs< ", "tiến "),
    ("Vieetj VIEETJ ", "Việt VIỆT "),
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

func textEdit() {
    let doc = NSTemporaryDirectory() + "vkey-e2e.txt"
    FileManager.default.createFile(atPath: doc, contents: Data())
    _ = run("/usr/bin/open", ["-a", "TextEdit", doc])
    sleep(3)
    for (input, want) in cases {
        guard let field = focused() else { log("TextEdit: no focused field"); failures += 1; return }
        AXUIElementSetAttributeValue(field, kAXValueAttribute as CFString, "" as CFString)
        usleep(200_000)
        ensureVkey()
        type(input)
        check("TextEdit", text(of: field) ?? "<unreadable>", want)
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
        sleep(3)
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

log("accessibility trusted (driver): \(AXIsProcessTrusted())")
// The product's own install path: registers vkey and adds both modes to
// macOS's saved list of input sources.
log("vkey --register exit=\(run(imePath + "/Contents/MacOS/vkey", ["--register"]))")
sleep(3)
for s in sources([kTISPropertyBundleID: bundleID as CFString]) {
    let id = prop(s, kTISPropertyInputSourceID) as? String ?? "?"
    log("registered: \(id)")
}
describe()
_ = run("/usr/bin/defaults", ["read", "com.apple.HIToolbox", "AppleEnabledInputSources"])
_ = run(imePath + "/Contents/MacOS/vkey", ["--diagnose"])
// Research: which sequence lets macOS turn on vkey's parent entry.
func source(_ id: String) -> TISInputSource? {
    sources([kTISPropertyInputSourceID: id as CFString]).first
}
func enabled(_ id: String) -> Bool {
    source(id).flatMap { prop($0, kTISPropertyInputSourceIsEnabled) as? Bool } ?? false
}
func state(_ tag: String) {
    log("[\(tag)] parent=\(enabled(bundleID)) vi=\(enabled(bundleID + ".vi")) en=\(enabled(bundleID + ".en")) current=\(currentID())")
}
_ = run("/usr/bin/sw_vers", [])
state("after register")
if !currentID().hasPrefix(bundleID) {
    if let p = source(bundleID) { log("A enable parent: \(TISEnableInputSource(p))") }
    state("A")
    if let v = source(bundleID + ".vi") { log("A select vi: \(TISSelectInputSource(v))") }
    state("A selected?")
}
if !currentID().hasPrefix(bundleID) {
    for id in [bundleID + ".vi", bundleID + ".en"] { if let m = source(id) { log("B disable \(id): \(TISDisableInputSource(m))") } }
    if let p = source(bundleID) { log("B enable parent: \(TISEnableInputSource(p))") }
    for id in [bundleID + ".vi", bundleID + ".en"] { if let m = source(id) { log("B enable \(id): \(TISEnableInputSource(m))") } }
    state("B")
    if let v = source(bundleID + ".vi") { log("B select vi: \(TISSelectInputSource(v))") }
    state("B selected?")
}
if !currentID().hasPrefix(bundleID) {
    _ = run("/usr/bin/killall", ["TextInputSwitcher", "TextInputMenuAgent"])
    for _ in 0..<20 {
        sleep(1)
        if run("/usr/bin/pgrep", ["-x", "TextInputSwitcher"]) == 0 { break }
    }
    sleep(2)
    state("C after helper restart")
    if let v = source(bundleID + ".vi") { log("C select vi: \(TISSelectInputSource(v))") }
    state("C selected?")
}

// D: Apple's own Vietnamese input method through the same calls.
let appleVI = "com.apple.inputmethod.VietnameseIM"
for s in sources([kTISPropertyBundleID: appleVI as CFString]) {
    let id = prop(s, kTISPropertyInputSourceID) as? String ?? "?"
    log("D apple \(id): enable=\(TISEnableInputSource(s)) enabled=\(prop(s, kTISPropertyInputSourceIsEnabled) as? Bool ?? false) type=\(prop(s, kTISPropertyInputSourceType) as? String ?? "?")")
}
if let telex = source("com.apple.inputmethod.VietnameseIM.VietnameseSimpleTelex") {
    log("D2 select apple telex: \(TISSelectInputSource(telex)) current=\(currentID())")
    sleep(1)
    log("D2 current after 1s: \(currentID())")
    if let us = source("com.apple.keylayout.US") { TISSelectInputSource(us) }
}
_ = run("/bin/sh", ["-c", "plutil -p \"$(dirname \"$(mdfind -name VietnameseIM.app | head -1)\")/VietnameseIM.app/Contents/Info.plist\" 2>/dev/null || find /System/Library -maxdepth 4 -name 'VietnameseIM.app' -exec plutil -p {}/Contents/Info.plist \\;"])
_ = run("/usr/bin/defaults", ["read", "com.apple.HIToolbox", "AppleEnabledInputSources"])
_ = run("/usr/bin/codesign", ["-dv", "--verbose=2", imePath])

// F: signed without the hardened runtime option.
if !currentID().hasPrefix(bundleID) {
    log("F re-sign: \(run("/usr/bin/codesign", ["--force", "--deep", "--sign", "-", imePath]))")
    TISRegisterInputSource(URL(fileURLWithPath: imePath) as CFURL)
    sleep(2)
    if let p = source(bundleID) { log("F enable parent: \(TISEnableInputSource(p))") }
    state("F")
    if let v = source(bundleID + ".vi") { log("F select vi: \(TISSelectInputSource(v))") }
    state("F selected?")
}

// E: vkey's input source running (as when macOS starts it).
if !currentID().hasPrefix(bundleID) {
    let ime = Process()
    ime.executableURL = URL(fileURLWithPath: imePath + "/Contents/MacOS/vkey")
    try? ime.run()
    sleep(3)
    state("E running")
    if let p = source(bundleID) { log("E enable parent: \(TISEnableInputSource(p))") }
    if let v = source(bundleID + ".vi") { log("E select vi: \(TISSelectInputSource(v))") }
    state("E selected?")
}

var selected = false
for attempt in 1...3 {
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
    log(text.split(separator: "\n").suffix(40).joined(separator: "\n"))
}
log(failures == 0 ? "ALL PASSED" : "\(failures) FAILED")
exit(failures == 0 ? 0 : 1)
