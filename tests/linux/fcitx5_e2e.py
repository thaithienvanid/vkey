"""Drives the VKey addon in a real fcitx5 through its D-Bus front end, as a client application."""

import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

from gi.repository import Gio, GLib

SHIFT, CTRL, SUPER = 1 << 0, 1 << 2, 1 << 26
CAP_PREEDIT, CAP_PASSWORD, CAP_FORMATTED, CAP_CLIENT_COMMIT, CAP_SURROUNDING = (
    1 << 1, 1 << 3, 1 << 4, 1 << 5, 1 << 6)
BACKSPACE, F5, KP_1, SHIFT_L, CTRL_L = 0xFF08, 0xFFC2, 0xFFB1, 0xFFE1, 0xFFE3
SUPER_L, DEAD_ACUTE, VOID_SYMBOL = 0xFFEB, 0xFE51, 0xFFFFFF
NAME = "org.fcitx.Fcitx5"
IC = "org.fcitx.Fcitx.InputContext1"
work = Path(os.environ["VKEY_E2E_DIR"])
loop = GLib.MainContext.default()
failures = []


def pump(seconds=0.12):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        while loop.pending():
            loop.iteration(False)
        time.sleep(0.004)


def check(label, got, want):
    ok = got == want
    print(f"{'ok  ' if ok else 'FAIL'} {label}" + ("" if ok else f": got {got!r}, want {want!r}"))
    if not ok:
        failures.append(label)


def controller(bus, method, sig=None, *args):
    return bus.call_sync(
        NAME, "/controller", "org.fcitx.Fcitx.Controller1", method,
        GLib.Variant(sig, args) if sig else None, None, 0, 5000, None).unpack()


class Client:
    """A text field: applies commits and passed-through keys, and tracks the preedit."""

    def __init__(self, bus, program, caps=0, shows_preedit=True):
        self.bus = bus
        self.caps = caps | (CAP_PREEDIT | CAP_FORMATTED if shows_preedit else 0)
        self.text, self.preedit, self.formats, self.deleted = "", "", [], 0
        self.path = bus.call_sync(
            NAME, "/org/freedesktop/portal/inputmethod", "org.fcitx.Fcitx.InputMethod1",
            "CreateInputContext", GLib.Variant("(a(ss))", ([("program", program)],)),
            None, 0, 5000, None).unpack()[0]
        bus.signal_subscribe(None, IC, None, self.path, None, 0, self.on_signal)
        self.call("SetCapability", "(t)", self.caps)

    def on_signal(self, _c, _s, _p, _i, name, params):
        args = params.unpack()
        if name == "CommitString":
            self.text += args[0]
        elif name == "UpdateFormattedPreedit":
            self.preedit = "".join(part for part, _ in args[0])
            self.formats = [fmt for _, fmt in args[0]]
        elif name == "DeleteSurroundingText":
            offset, count = args
            assert offset == -count
            self.text = self.text[:-count]
            self.deleted += count

    def call(self, method, sig=None, *args):
        return self.bus.call_sync(
            NAME, self.path, IC, method, GLib.Variant(sig, args) if sig else None,
            None, 0, 5000, None)

    def focus_in(self):
        self.call("FocusIn")
        controller(self.bus, "SetCurrentIM", "(s)", "vkey")
        pump()

    def focus_out(self):
        """Like the toolkits: a client that asked to commit on blur does so itself."""
        if self.caps & CAP_CLIENT_COMMIT:
            self.text += self.preedit
            self.preedit = ""
        self.call("FocusOut")
        pump()

    def key(self, keyval, state=0, release=False):
        handled = self.call(
            "ProcessKeyEvent", "(uuubu)", keyval, 0, state, release, 0).unpack()[0]
        if not release:
            pump(0.01)
            if not handled and 0x20 <= keyval < 0x7F and not state & CTRL:
                self.text += chr(keyval)
            elif not handled and keyval == KP_1:
                self.text += "1"
            elif not handled and keyval == BACKSPACE:
                self.text = self.text[:-1]
        return handled

    def type(self, keys):
        for ch in keys:
            self.key(ord(ch))
        pump()
        return self

    def report_text(self, caret=None):
        caret = len(self.text) if caret is None else caret
        self.call("SetSurroundingText", "(suu)", self.text, caret, caret)

    def take(self):
        out, self.text = self.text, ""
        return out


def main():
    (work / "config/vkey/apps.toml").write_text(
        'version = 1\n[rules."excluded-app"]\nexcluded = true\nstrategy = "auto"\n'
        '[rules."direct-app"]\nexcluded = false\nstrategy = "direct_replace"\n')
    (work / "config/vkey/macros.toml").write_text(
        'version = 1\nenabled = true\n[[entries]]\ntrigger = "cb"\nexpansion = "<{clipboard}>"\n')
    # For the clipboard only: the script puts its own wl-paste into the PATH.
    with_fcitx("dbus,dbusfrontend,kimpanel,keyboard,vkey", {"WAYLAND_DISPLAY": "wayland-e2e"},
               run_checks)
    check_clipboard_addon()
    if failures:
        sys.exit(f"{len(failures)} Fcitx5 check(s) failed")
    print("all Fcitx5 checks passed")


def with_fcitx(addons, env, checks):
    fcitx = subprocess.Popen(["fcitx5", "--disable=all", f"--enable={addons}"],
                             stderr=(work / "fcitx5.log").open("w"), env={**os.environ, **env})
    try:
        bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        for _ in range(100):
            owned = bus.call_sync(
                "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
                "NameHasOwner", GLib.Variant("(s)", (NAME,)), None, 0, 5000, None).unpack()[0]
            if owned:
                break
            time.sleep(0.05)
        assert owned, "fcitx5 did not start"
        checks(bus)
    except Exception:
        print((work / "fcitx5.log").read_text(), file=sys.stderr)
        raise
    finally:
        fcitx.terminate()
        code = fcitx.wait(5)
    check("fcitx5 shuts down cleanly", code, 0)


def check_clipboard_addon():
    """With an X server, Fcitx5 itself knows the clipboard. The script's xclip always fails, so that
    text can only come from there."""
    path = os.pathsep.join(p for p in os.environ["PATH"].split(os.pathsep) if p != str(work / "bin"))
    xclip, xvfb = shutil.which("xclip", path=path), shutil.which("Xvfb")
    if not xclip or not xvfb:
        print("skip the clipboard addon: needs xclip and Xvfb")
        return
    read, write = os.pipe()
    server = subprocess.Popen([xvfb, "-displayfd", str(write), "-nolisten", "tcp"],
                              pass_fds=[write], stderr=subprocess.DEVNULL)
    os.close(write)
    display = {"DISPLAY": ":" + os.read(read, 16).decode().strip()}

    def checks(bus):
        subprocess.run([xclip, "-i", "-selection", "clipboard"], input="từ Fcitx5".encode(),
                       env={**os.environ, **display}, check=True)
        pump(0.5)
        c = Client(bus, "gedit")
        c.focus_in()
        check("a clipboard macro asks Fcitx5 first", c.type("cb ").take(), "<từ Fcitx5> ")
        c.focus_out()

    try:
        with_fcitx("dbus,dbusfrontend,keyboard,vkey,xcb,clipboard", display, checks)
    finally:
        server.terminate()
        server.wait(5)


def run_checks(bus):
    # Stand in for the desktop panel that shows the actions of the input method.
    Gio.bus_own_name_on_connection(bus, "org.kde.impanel", Gio.BusNameOwnerFlags.NONE, None, None)
    panel = {}
    for signal in ("UpdatePreeditText", "ShowPreedit"):
        bus.signal_subscribe(NAME, "org.kde.kimpanel.inputmethod", signal, None, None, 0,
                             lambda *args: panel.update({args[4]: args[5].unpack()[0]}))
    pump()

    c = Client(bus, "gedit")
    c.focus_in()
    check("an input method outside the group cannot be selected",
          controller(bus, "CurrentInputMethod"), ("keyboard-us",))
    group, = controller(bus, "CurrentInputMethodGroup")
    layout, entries = controller(bus, "InputMethodGroupInfo", "(s)", group)
    controller(bus, "SetInputMethodGroupInfo", "(ssa(ss))", group, layout,
               entries + [("vkey", "")])
    controller(bus, "SetCurrentIM", "(s)", "vkey")
    pump()
    check("VKey can be selected once it is in the group",
          controller(bus, "CurrentInputMethod"), ("vkey",))

    bus.emit_signal(None, "/org/kde/impanel", "org.kde.impanel", "TriggerProperty",
                    GLib.Variant("(s)", ("/Fcitx/vkey-settings",)))
    pump(0.5)
    check("the Settings action opens the settings app", (work / "settings-opened").exists(), True)
    c.type("tieengs")
    check("preedit while composing, without an underline", (c.preedit, c.formats), ("tiếng", [0]))
    c.type(" ")
    check("commit on space", (c.take(), c.preedit), ("tiếng ", ""))

    c.type("vieetj")
    c.focus_out()
    check("focus out commits exactly once", c.take(), "việt")
    c.focus_in()

    c.type("vieetj")
    controller(bus, "SetCurrentIM", "(s)", "keyboard-us")
    pump()
    check("switching input method keeps the word exactly once", c.take(), "việt")
    controller(bus, "SetCurrentIM", "(s)", "vkey")

    c.type("vieetj")
    c.key(F5)
    pump()
    check("function key finishes the word first", (c.take(), c.preedit), ("việt", ""))
    c.type("vieetj")
    c.key(KP_1)
    pump()
    check("keypad digit lands after the word", (c.take(), c.preedit), ("việt1", ""))

    c.type("vieet")
    c.key(VOID_SYMBOL)
    c.type("j ")
    check("a key without a symbol leaves the word alone", c.take(), "việt ")
    c.type("a")
    c.key(SUPER_L)
    handled = c.key(ord("a"), SUPER)
    c.key(SUPER_L, SUPER, True)
    pump()
    check("Super with a letter is left to the desktop", (handled, c.take()), (False, "aa"))
    c.key(DEAD_ACUTE)
    check("the letter after a dead key is left to the system", c.key(ord("e")), False)
    c.type("aa ")
    check("and the next word is composed again", c.take(), "eâ ")
    c.type("cb ")
    check("a clipboard macro inserts text only", c.take(), "<Tiếng Việt> ")

    for keyval, state, release in ((CTRL_L, 0, False), (SHIFT_L, CTRL, False),
                                   (SHIFT_L, CTRL | SHIFT, True), (CTRL_L, CTRL, True)):
        c.key(keyval, state, release)
    check("Ctrl+Shift tap switches to English", c.type("oos ").take(), "oos ")
    for keyval, state, release in ((CTRL_L, 0, False), (SHIFT_L, CTRL, False),
                                   (SHIFT_L, CTRL | SHIFT, True), (CTRL_L, CTRL, True)):
        c.key(keyval, state, release)
    check("a second tap switches back", c.type("oos ").take(), "ố ")
    c.focus_out()

    gtk = Client(bus, "gtk-app", CAP_CLIENT_COMMIT)
    gtk.focus_in()
    gtk.type("vieetj")
    gtk.focus_out()
    check("client-side commit happens exactly once", gtk.take(), "việt")

    secret = Client(bus, "gtk-app", CAP_PASSWORD)
    secret.focus_in()
    check("password field is never composed", (secret.type("aas").take(), secret.preedit),
          ("aas", ""))
    secret.focus_out()

    for caps, who in ((0, "Fcitx5"), (CAP_CLIENT_COMMIT, "VKey")):
        old = Client(bus, "xterm", caps, shows_preedit=False)
        old.focus_in()
        old.type("vieetj")
        check("an app without compositions: the panel shows the word",
              (panel.get("UpdatePreeditText"), panel.get("ShowPreedit"), old.preedit, old.text),
              ("việt", True, "", ""))
        old.type(" ")
        check("and hides it", (panel.get("ShowPreedit"), old.take()), (False, "việt "))
        old.type("nam")
        old.focus_out()
        check(f"focus out: {who} commits the word exactly once", old.take(), "nam")

    excluded = Client(bus, "excluded-app")
    excluded.focus_in()
    check("excluded application", excluded.type("aas ").take(), "aas ")
    excluded.focus_out()

    direct = Client(bus, "direct-app", CAP_SURROUNDING)
    direct.focus_in()
    direct.type("aa")
    check("direct replace falls back until the text is known", direct.preedit, "â")
    direct.type(" ")
    direct.report_text()
    direct.type("tieengs")
    check("direct replace edits in place, without a preedit",
          (direct.text, direct.preedit), ("â tiếng", ""))
    direct.type(" viet ")
    direct.report_text()
    direct.key(BACKSPACE)
    direct.report_text()
    direct.type("ej")
    check("Backspace after a finished word resumes it", direct.text.split()[-1], "việt")
    direct.report_text(caret=1)
    direct.deleted = 0
    direct.type("s")
    check("direct replace deletes nothing after a click elsewhere", direct.deleted, 0)

    # The application reports its caret, but sends no Reset. Nothing tells VKey until the switch.
    for label, leave in (
        ("switching input method", lambda: controller(bus, "SetCurrentIM", "(s)", "keyboard-us")),
        ("the tray menu", lambda: bus.emit_signal(
            None, "/org/kde/impanel", "org.kde.impanel", "TriggerProperty",
            GLib.Variant("(s)", ("/Fcitx/vkey-mode",)))),
    ):
        for moved in (False, True):
            direct.text = "xin "
            direct.report_text()
            direct.type("keep")
            shown = direct.text
            direct.report_text(caret=1 if moved else None)
            direct.deleted = 0
            leave()
            pump(0.4)  # Fcitx5 waits a moment before it runs an action
            if moved:
                check(f"{label} deletes nothing after a click elsewhere", direct.deleted, 0)
            else:
                check(f"{label} finishes the word", (shown, direct.text), ("xin kêp", "xin keep"))
            if label == "the tray menu":
                leave()
                pump(0.4)
            controller(bus, "SetCurrentIM", "(s)", "vkey")
            pump()
    direct.focus_out()

    config = work / "config/vkey/config.toml"
    config.with_suffix(".new").write_text('version = 1\nmethod = "vni"\n')
    config.with_suffix(".new").rename(config)
    pump(0.8)
    c.focus_in()
    check("a changed method is used without a restart", c.type("viet65 ").take(), "việt ")
    c.focus_out()


main()
