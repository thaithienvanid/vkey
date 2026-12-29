"""Drives vkey-ibus through a real ibus-daemon, playing the role of a client application."""

import os
import re
import subprocess
import sys
import time
from pathlib import Path

from gi.repository import Gio, GLib

SHIFT, CTRL, RELEASE = 1 << 0, 1 << 2, 1 << 30
CAP_PREEDIT, CAP_FOCUS, CAP_PROPERTY, CAP_SURROUNDING = 1 << 0, 1 << 3, 1 << 4, 1 << 5
BACKSPACE, RETURN, F5, KP_1 = 0xFF08, 0xFF0D, 0xFFC2, 0xFFB1
SHIFT_L, CTRL_L = 0xFFE1, 0xFFE3
PURPOSE_FREE, PURPOSE_PASSWORD = 0, 8
IC = "org.freedesktop.IBus.InputContext"
work = Path(os.environ["VKEY_E2E_DIR"])
loop = GLib.MainContext.default()


def pump(seconds=0.12):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        while loop.pending():
            loop.iteration(False)
        time.sleep(0.004)


def text_of(variant):
    return variant.unpack()[2]


class Client:
    """A text field: applies commits and passed-through keys, and tracks the preedit."""

    def __init__(self, bus, name, client_commits_preedit=False, caps=0):
        self.bus = bus
        self.client_commits = client_commits_preedit
        self.text, self.preedit, self.mode, self.symbol = "", "", None, None
        self.property_signals = []
        self.deleted = 0
        self.path = bus.call_sync(
            "org.freedesktop.IBus", "/org/freedesktop/IBus", "org.freedesktop.IBus",
            "CreateInputContext", GLib.Variant("(s)", (name,)), None, 0, 5000, None,
        ).unpack()[0]
        self.sub = bus.signal_subscribe(None, IC, None, self.path, None, 0, self.on_signal)
        if client_commits_preedit:
            self.set_prop("ClientCommitPreedit", GLib.Variant("(b)", (True,)))
        self.call("SetCapabilities", "(u)", CAP_PREEDIT | CAP_FOCUS | CAP_PROPERTY | caps)

    def on_signal(self, _c, _s, _p, _i, name, params):
        if name == "CommitText":
            self.text += text_of(params.get_child_value(0).get_variant())
        elif name in ("UpdatePreeditText", "UpdatePreeditTextWithMode"):
            visible = params.get_child_value(2).unpack()
            self.preedit = text_of(params.get_child_value(0).get_variant()) if visible else ""
            self.mode = params.get_child_value(3).unpack() if params.n_children() > 3 else None
        elif name == "HidePreeditText":
            self.preedit = ""
        elif name == "DeleteSurroundingText":
            offset, count = params.unpack()
            assert offset == -count
            self.text = self.text[:-count]
            self.deleted += count
        elif name in ("RegisterProperties", "UpdateProperty"):
            v = params.get_child_value(0).get_variant().unpack()
            if name == "RegisterProperties" and not v[2]:
                return  # The daemon clears the properties when focus leaves.
            prop = v if name == "UpdateProperty" else v[2][0]
            assert prop[2] == "InputMode", prop[2]
            self.property_signals.append(name)
            self.symbol = prop[11][2]

    def call(self, method, sig=None, *args):
        return self.bus.call_sync(
            "org.freedesktop.IBus", self.path, IC, method,
            GLib.Variant(sig, args) if sig else None, None, 0, 5000, None,
        )

    def set_prop(self, name, value):
        self.bus.call_sync(
            "org.freedesktop.IBus", self.path, "org.freedesktop.DBus.Properties", "Set",
            GLib.Variant("(ssv)", (IC, name, value)), None, 0, 5000, None,
        )

    def key(self, keyval, state=0):
        handled = self.call("ProcessKeyEvent", "(uuu)", keyval, 0, state).unpack()[0]
        if not state & RELEASE:
            # A real client applies pending signals, then handles the key itself.
            pump(0.01)
            if not handled and 0x20 <= keyval < 0x7F and not state & CTRL:
                self.text += chr(keyval)
            elif not handled and keyval == KP_1:
                self.text += "1"
        return handled

    def type(self, keys):
        for ch in keys:
            self.key(ord(ch))
        pump()
        return self

    def burst(self, keys):
        """Send every key without waiting for replies, as async-mode clients do."""
        done = []
        for ch in keys:
            self.bus.call(
                "org.freedesktop.IBus", self.path, IC, "ProcessKeyEvent",
                GLib.Variant("(uuu)", (ord(ch), 0, 0)), None, 0, 5000, None,
                lambda c, r: done.append(c.call_finish(r).unpack()[0]),
            )
        while len(done) < len(keys):
            pump(0.01)
        pump()
        return done

    def report_text(self, caret=None):
        caret = len(self.text) if caret is None else caret
        text = GLib.Variant("(sa{sv}sv)", (
            "IBusText", {}, self.text,
            GLib.Variant("(sa{sv}av)", ("IBusAttrList", {}, []))))
        self.call("SetSurroundingText", "(vuu)", text, caret, caret)

    def focus_in(self):
        self.call("FocusIn")
        self.call("SetEngine", "(s)", "vkey")
        pump(0.3)

    def focus_out(self):
        self.call("FocusOut")
        if self.client_commits and self.preedit and self.mode == 1:
            self.text += self.preedit
            self.preedit = ""
        pump()

    def take(self):
        out, self.text = self.text, ""
        return out


failures = []


def check(label, got, want):
    ok = got == want
    print(f"{'ok  ' if ok else 'FAIL'} {label}" + ("" if ok else f": got {got!r}, want {want!r}"))
    if not ok:
        failures.append(label)


def engine_pids():
    out = subprocess.run(["pgrep", "-f", f"^{os.environ['VKEY_E2E_BIN']} --ibus"],
                         capture_output=True, text=True)
    return out.stdout.split()


def network_sockets():
    """Internet sockets of the running engine; D-Bus uses a Unix socket."""
    found = []
    for pid in engine_pids():
        inodes = {m.group(1) for fd in Path(f"/proc/{pid}/fd").iterdir()
                  if (m := re.fullmatch(r"socket:\[(\d+)\]", os.readlink(fd)))}
        for table in ("tcp", "tcp6", "udp", "udp6", "raw", "raw6"):
            rows = Path(f"/proc/{pid}/net/{table}")
            if rows.exists():
                found += [table for row in rows.read_text().splitlines()[1:]
                          if row.split()[9] in inodes]
    return found


def core_limits():
    """The soft and hard limit for core dumps of every engine process."""
    rows = [Path(f"/proc/{pid}/limits").read_text() for pid in engine_pids()]
    return {" ".join(re.search(r"Max core file size +(\S+) +(\S+)", row).groups()) for row in rows}


def resident_megabytes(pid):
    status = Path(f"/proc/{pid}/status").read_text()
    return int(re.search(r"VmRSS:\s+(\d+) kB", status).group(1)) / 1024


def live_engines(bus):
    try:
        xml = bus.call_sync("dev.vkey.VKey", "/org/freedesktop/IBus/Engine/vkey",
                            "org.freedesktop.DBus.Introspectable", "Introspect",
                            None, None, 0, 5000, None).unpack()[0]
    except GLib.GError as error:
        # The parent path disappears together with the last engine.
        if Gio.DBusError.get_remote_error(error) == "org.freedesktop.DBus.Error.UnknownObject":
            return []
        raise
    return re.findall(r'<node name="(\d+)"', xml)


def main():
    (work / "config/vkey/apps.toml").write_text(
        'version = 1\n[rules."excluded-app"]\nexcluded = true\nstrategy = "auto"\n'
        '[rules."direct-app"]\nexcluded = false\nstrategy = "direct_replace"\n'
        '[rules."english-app"]\nexcluded = false\nstrategy = "auto"\npinned_mode = "english"\n'
    )
    daemon = subprocess.Popen(
        ["ibus-daemon", "--panel", "disable", "--config", "disable",
         "--emoji-extension", "disable", "--cache", "none"])
    try:
        run_checks()
    finally:
        daemon.terminate()
        daemon.wait(5)
    deadline = time.monotonic() + 8
    while engine_pids() and time.monotonic() < deadline:
        time.sleep(0.1)
    left = engine_pids()
    check("engine exits with the daemon", left, [])
    for pid in left:
        os.kill(int(pid), 9)
    if failures:
        sys.exit(f"{len(failures)} IBus check(s) failed")
    print("all IBus checks passed")


def run_checks():
    address = None
    for _ in range(100):
        for f in (work / "config/ibus/bus").glob("*"):
            for line in f.read_text().splitlines():
                if line.startswith("IBUS_ADDRESS="):
                    address = line.split("=", 1)[1]
        if address:
            break
        time.sleep(0.05)
    assert address, "ibus-daemon did not publish an address"
    bus = Gio.DBusConnection.new_for_address_sync(
        address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
        | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
    bus.set_exit_on_close(False)

    c = Client(bus, "gtk3-im:gedit")
    c.focus_in()
    pump(0.5)
    check("mode symbol registered for the panel", c.symbol, "V")
    check("and not sent twice", "UpdateProperty" in c.property_signals, False)
    c.type("tieengs")
    check("preedit while composing", c.preedit, "tiếng")
    c.type(" ")
    check("commit on space", (c.take(), c.preedit), ("tiếng ", ""))

    c.type("vieetj")
    c.focus_out()
    check("focus out commits exactly once", (c.take(), c.preedit), ("việt", ""))
    c.focus_in()
    c.type("a")
    c.call("Reset")
    pump()
    check("reset keeps the typed text exactly once", (c.take(), c.preedit), ("a", ""))
    c.type("b ")
    check("typing continues after reset", c.take(), "b ")

    c.type("vieetj")
    c.key(F5)
    pump()
    check("function key finishes the word first", (c.take(), c.preedit), ("việt", ""))
    c.type("vieetj")
    c.key(KP_1)
    pump()
    check("keypad digit lands after the word", (c.take(), c.preedit), ("việt1", ""))

    c.burst("tieengs vieetj")
    check("keys sent without waiting stay in order", (c.preedit, c.take()[:5]), ("việt", "tiếng"))
    c.key(BACKSPACE)
    c.key(RETURN)
    pump()
    c.take()

    c.set_prop("ContentType", GLib.Variant("(uu)", (PURPOSE_PASSWORD, 0)))
    c.type("aas")
    check("password field is never composed", (c.take(), c.preedit), ("aas", ""))
    c.set_prop("ContentType", GLib.Variant("(uu)", (PURPOSE_FREE, 0)))
    c.type("oos ")
    check("composing resumes after the password field", c.take(), "ố ")
    c.set_prop("ContentType", GLib.Variant("(uu)", (PURPOSE_PASSWORD, 0)))
    c.focus_out()
    plain = Client(bus, "xim")
    plain.focus_in()
    check("a password field does not block an app that never describes its fields",
          plain.type("oos ").take(), "ố ")
    plain.focus_out()
    for name in ("first", "second"):
        secret = Client(bus, f"gtk3-im:{name}")
        secret.set_prop("ContentType", GLib.Variant("(uu)", (PURPOSE_PASSWORD, 0)))
        secret.focus_in()
        check(f"password field of the {name} app", (secret.type("aas").take(), secret.preedit),
              ("aas", ""))
        secret.focus_out()
    c.set_prop("ContentType", GLib.Variant("(uu)", (PURPOSE_FREE, 0)))
    c.focus_in()
    wrong = 0
    for _ in range(int(os.environ.get("FIELD_SWITCHES", 20))):
        c.set_prop("ContentType", GLib.Variant("(uu)", (PURPOSE_PASSWORD, 0)))
        is_password_seen = any(c.burst("oos "))
        c.set_prop("ContentType", GLib.Variant("(uu)", (PURPOSE_FREE, 0)))
        c.burst("oos ")
        wrong += is_password_seen or c.take() != "ố "
    check("the type of a field counts from its first key", wrong, 0)

    for keyval, state in ((CTRL_L, 0), (SHIFT_L, CTRL), (SHIFT_L, CTRL | SHIFT | RELEASE),
                          (CTRL_L, CTRL | RELEASE)):
        c.key(keyval, state)
    pump()
    check("Ctrl+Shift tap switches to English", (c.symbol, c.type("oos ").take()), ("E", "oos "))
    c.call("PropertyActivate", "(su)", "InputMode", 0)
    pump()
    check("panel click switches back", (c.symbol, c.type("oos ").take()), ("V", "ố "))

    c.type("vieetj")
    c.call("SetEngine", "(s)", "vkey")
    pump()
    check("re-selecting the engine loses nothing", c.take(), "việt")
    c.focus_out()

    gtk = Client(bus, "gtk4-im:org.gnome.TextEditor", client_commits_preedit=True)
    gtk.focus_in()
    gtk.type("vieetj")
    check("client is told to commit the preedit", (gtk.preedit, gtk.mode), ("việt", 1))
    gtk.focus_out()
    check("client-side commit happens exactly once", gtk.take(), "việt")

    for name, keys, want in (
        ("gtk3-im:excluded-app", "oos ", "oos "),
        ("gtk3-im:english-app", "oos ", "oos "),
        ("gtk3-im:other-app", "oos ", "ố "),
    ):
        app = Client(bus, name)
        app.focus_in()
        check(f"app rule for {name}", app.type(keys).take(), want)
        app.focus_out()

    direct = Client(bus, "gtk3-im:direct-app", caps=CAP_SURROUNDING)
    direct.focus_in()
    direct.type("oos ")
    check("direct replace needs surrounding text first", direct.take(), "ố ")
    direct.text = "x "
    direct.report_text()
    direct.type("tieengs")
    check("direct replace edits in place, without a preedit",
          (direct.text, direct.preedit), ("x tiếng", ""))
    direct.report_text()
    direct.type(" vieetj ")
    check("direct replace keeps going with fresh reports", direct.text, "x tiếng việt ")
    direct.report_text()
    direct.burst("dduwowngf")
    check("direct replace survives fast typing", direct.text, "x tiếng việt đường")
    direct.text = "xin "
    direct.report_text()
    for ch in "tieengs vieetj ":
        late = direct.text
        direct.type(ch)
        now, direct.text = direct.text, late
        direct.report_text()
        direct.text = now
    check("direct replace survives reports that lag by a key", direct.text, "xin tiếng việt ")
    direct.report_text()
    direct.type("tieengsb")
    direct.report_text()
    direct.key(BACKSPACE)
    pump()
    check("Backspace after a slip brings the accents back", direct.text, "xin tiếng việt tiếng")
    direct.report_text(caret=1)
    direct.deleted = 0
    direct.type("s")
    check("direct replace deletes nothing after a click elsewhere", direct.deleted, 0)
    direct.text = "xin "
    direct.report_text()
    direct.type("tieng")
    direct.report_text(caret=6)
    direct.deleted = 0
    direct.type("s")
    check("direct replace deletes nothing after a click inside the word", direct.deleted, 0)
    direct.text = ""
    direct.report_text()
    direct.type("viet ")
    direct.report_text()
    check("Backspace after a word reaches the application", direct.key(BACKSPACE), False)
    direct.text = direct.text[:-1]  # the application deletes the space itself
    direct.report_text()
    direct.type("ej")
    check("Backspace after a word continues it", direct.text, "việt")
    direct.focus_out()
    check("the engine opens no network socket", network_sockets(), [])
    check("the engine writes no core dump", core_limits(), {"0 0"})
    memory = max(map(resident_megabytes, engine_pids()))
    print(f"     the engine uses {memory:.1f} MB")
    check("the engine uses less than 15 MB", memory < 15, True)

    # The daemon destroys engines through org.freedesktop.IBus.Service, not the Engine interface.
    engine = live_engines(bus)[0]
    bus.call_sync("dev.vkey.VKey", f"/org/freedesktop/IBus/Engine/vkey/{engine}",
                  "org.freedesktop.IBus.Service", "Destroy", None, None, 0, 5000, None)
    pump(0.2)
    check("destroyed engines are freed", engine in live_engines(bus), False)


main()
