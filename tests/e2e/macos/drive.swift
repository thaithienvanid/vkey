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

func selectVkey() -> Bool {
    for s in sources([kTISPropertyInputSourceID: "\(bundleID).vi" as CFString]) {
        TISEnableInputSource(s)
        if TISSelectInputSource(s) == noErr { return true }
    }
    return false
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

@discardableResult
func osa(_ script: String) -> String {
    let p = Process()
    p.executableURL = URL(fileURLWithPath: "/usr/bin/osascript")
    p.arguments = ["-e", script]
    let out = Pipe()
    p.standardOutput = out
    p.standardError = out
    try? p.run()
    p.waitUntilExit()
    let data = out.fileHandleForReading.readDataToEndOfFile()
    return String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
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

func textEdit() {
    osa("tell application \"TextEdit\" to activate")
    osa("tell application \"TextEdit\" to make new document")
    sleep(2)
    for (input, want) in cases {
        osa("tell application \"TextEdit\" to set text of document 1 to \"\"")
        osa("tell application \"TextEdit\" to activate")
        usleep(500_000)
        if !selectVkey() { log("could not select vkey"); exit(2) }
        usleep(300_000)
        type(input)
        let got = osa("tell application \"TextEdit\" to get text of document 1")
        check("TextEdit", got, want.trimmingCharacters(in: .whitespacesAndNewlines))
    }
    osa("tell application \"TextEdit\" to close every document saving no")
}

func terminal() {
    let out = NSTemporaryDirectory() + "vkey-e2e.txt"
    for (input, want) in cases {
        try? FileManager.default.removeItem(atPath: out)
        osa("tell application \"Terminal\" to do script \"stty -echoctl; cat > \(out)\"")
        osa("tell application \"Terminal\" to activate")
        sleep(2)
        if !selectVkey() { log("could not select vkey"); exit(2) }
        usleep(300_000)
        type(input)
        press(36) // Return: cat writes the line
        press(2, control: true) // Control-D: end of input
        usleep(800_000)
        let got = (try? String(contentsOfFile: out, encoding: .utf8)) ?? "<no file>"
        check("Terminal", got.trimmingCharacters(in: .whitespacesAndNewlines),
              want.trimmingCharacters(in: .whitespacesAndNewlines))
        osa("tell application \"Terminal\" to close front window saving no")
    }
}

// MARK: main

log("accessibility trusted (driver): \(AXIsProcessTrusted())")
TISRegisterInputSource(URL(fileURLWithPath: imePath) as CFURL)
sleep(2)
for s in sources([kTISPropertyBundleID: bundleID as CFString]) {
    let id = prop(s, kTISPropertyInputSourceID) as? String ?? "?"
    log("registered: \(id)")
}
log("selected vkey: \(selectVkey()) current=\(currentID())")

textEdit()
terminal()

let logPath = NSHomeDirectory() + "/Library/Logs/vkey.log"
if let text = try? String(contentsOfFile: logPath, encoding: .utf8) {
    log("--- vkey.log (last lines) ---")
    log(text.split(separator: "\n").suffix(40).joined(separator: "\n"))
}
log(failures == 0 ? "ALL PASSED" : "\(failures) FAILED")
exit(failures == 0 ? 0 : 1)
