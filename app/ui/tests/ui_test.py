"""End-to-end test of the settings window in a browser, with the Tauri
backend mocked. Usage:

    cd app/ui && trunk build --release
    python3 tests/ui_test.py dist [screenshot-dir]

Needs `pip install playwright` and Chrome (CHROME=/path/to/chrome) or
`playwright install chromium`.
"""
import json, os, subprocess, sys, tempfile, time
from playwright.sync_api import sync_playwright

DIST = sys.argv[1]
OUT = sys.argv[2] if len(sys.argv) > 2 else tempfile.mkdtemp(prefix="vkey-ui-")
os.makedirs(OUT, exist_ok=True)
srv = subprocess.Popen([sys.executable, "-m", "http.server", "8765", "-d", DIST], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
time.sleep(1)

MOCK = """
window.__calls = [];
window.__state = {
  config: %(config)s,
  status: %(status)s,
  apps: [
    {"id":"com.apple.Terminal","name":"Terminal","recent":true},
    {"id":"com.googlecode.iterm2","name":"iTerm","recent":false},
    {"id":"com.google.Chrome","name":"Google Chrome","recent":true},
    {"id":"com.microsoft.VSCode","name":"Visual Studio Code","recent":true},
    {"id":"com.apple.Notes","name":"Notes","recent":false},
    {"id":"com.tinyspeck.slackmacgap","name":"Slack","recent":false},
    {"id":"com.apple.Safari","name":"Safari","recent":false}
  ]
};
window.__TAURI__ = { core: { invoke: async (cmd, args) => {
  window.__calls.push([cmd, args]);
  const s = window.__state;
  switch (cmd) {
    case "get_config": return s.config;
    case "set_config": s.config = args.config; return null;
    case "ime_status": return s.status;
    case "turn_on_ime": return s.status;
    case "install_ime": s.status = {supported:true, installed:true, version:"0.1.0", "bundled-version":"0.1.0", enabled:true, selected:true}; return s.status;
    case "list_apps": return s.apps;
    case "set_title": document.__title = args.title; return null;
    default: return null;
  }
}}};
"""
DEFAULT = {"version":1,"method":"telex","tone-style":"old","restore-invalid":True,"toggle":"ctrl-shift","per-app-mode":False,"no-underline":True,"apps":{},"ui-language":"en"}
READY = {"supported":True,"installed":True,"version":"0.1.0","bundled-version":"0.1.0","enabled":True,"selected":True}
FRESH = {"supported":True,"installed":False,"version":None,"bundled-version":"0.1.0","enabled":False,"selected":False}

def page_with(p, config, status, scheme="light"):
    ctx = p.new_context(viewport={"width":880,"height":620}, color_scheme=scheme, device_scale_factor=2)
    ctx.add_init_script(MOCK % {"config": json.dumps(config), "status": json.dumps(status)})
    pg = ctx.new_page()
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.goto("http://localhost:8765/")
    pg.wait_for_timeout(700)
    return ctx, pg, errors

def check(cond, msg):
    print(("PASS " if cond else "FAIL ") + msg)
    if not cond: check.failed = True
check.failed = False

with sync_playwright() as p:
    chrome = os.environ.get("CHROME")
    p = p.chromium.launch(executable_path=chrome) if chrome else p.chromium.launch()
    # 1. Fresh install: welcome, auto install.
    ctx, pg, errs = page_with(p, DEFAULT, FRESH)
    pg.screenshot(path=f"{OUT}/1-welcome.png", full_page=False)
    calls = pg.evaluate("window.__calls.map(c => c[0])")
    check("install_ime" in calls, "fresh open installs automatically")
    check(pg.locator("h1").inner_text() == "Welcome to vkey", "welcome shown when not ready")
    check(pg.locator(".step.done").count() == 1, "setup step done after install")
    pg.get_by_role("button", name="Start typing").click()
    check(pg.locator("h1").inner_text() == "Typing", "start typing opens Typing")
    check(pg.evaluate("localStorage.getItem('vkey.page')") == "typing", "pane remembered")
    check(not errs, f"no console errors {errs}")
    ctx.close()

    # 2. Ready: Typing, light and dark, EN and VI.
    for scheme in ["light", "dark"]:
        for lang in ["en", "vi"]:
            cfg = dict(DEFAULT, **{"ui-language": lang})
            ctx, pg, errs = page_with(p, cfg, READY, scheme)
            pg.screenshot(path=f"{OUT}/2-typing-{lang}-{scheme}.png")
            if lang == "en" and scheme == "light":
                check(pg.locator("h1").inner_text() == "Typing", "ready opens Typing, not welcome")
                check(pg.evaluate("document.__title") == "vkey – Typing", "window title names the pane")
                sw = pg.get_by_role("switch", name="Type without underline")
                check(sw.is_checked(), "no-underline on by default")
                pg.get_by_text("Type without underline", exact=True).click()
                check(pg.evaluate("window.__state.config['no-underline']") is False, "row click toggles and saves")
                pg.get_by_role("switch", name="Switch with Control-Shift").click()
                check(pg.evaluate("window.__state.config.toggle") == "off", "hotkey switch saves off")
                # Try it and keyboard
                box = pg.get_by_role("textbox")
                box.click()
                pg.keyboard.type("tieengs vieetj ")
                check("tiếng việt" in box.inner_text(), "try it types Vietnamese")
                pg.keyboard.press("Tab")
                check(pg.evaluate("document.activeElement.getAttribute('role')") != "textbox", "Tab leaves the try box")
                check(not errs, f"no console errors {errs}")
            ctx.close()

    # 3. Apps.
    ctx, pg, errs = page_with(p, DEFAULT, READY)
    pg.get_by_role("button", name="Apps").click()
    pg.wait_for_timeout(200)
    rows = pg.locator(".list__row")
    check(rows.count() == 0, f"no built-in exceptions ({rows.count()})")
    check(pg.locator(".list__empty").count() == 1, "empty state shown")
    pg.screenshot(path=f"{OUT}/3-apps.png")
    pg.get_by_role("button", name="Add app…").click()
    pg.wait_for_timeout(200)
    check(pg.locator("dialog[open]").count() == 1, "picker opens")
    check(pg.evaluate("document.activeElement.type") == "search", "search has focus")
    pg.screenshot(path=f"{OUT}/4-picker.png")
    pg.keyboard.type("term")
    pg.keyboard.press("Enter")
    pg.wait_for_timeout(200)
    check(pg.evaluate("window.__state.config.apps['com.apple.Terminal'].classic") is True, "Terminal added in classic mode")
    pg.get_by_role("button", name="Add app…").click()
    pg.wait_for_timeout(200)
    check(pg.locator(".picker__item", has_text="Terminal").count() == 0, "picker hides apps already listed")
    pg.keyboard.type("chr")
    pg.keyboard.press("Enter")
    pg.wait_for_timeout(200)
    check(pg.locator("dialog[open]").count() == 0, "picker closes on pick")
    classic = pg.get_by_role("switch", name="Google Chrome – Classic mode")
    check(classic.is_checked(), "Chrome added with classic mode on")
    classic.click()
    check(pg.evaluate("!window.__state.config.apps['com.google.Chrome'].classic") is True, "classic switch saves")
    chrome = pg.get_by_role("switch", name="Google Chrome – Without underline")
    chrome.click()
    check(pg.evaluate("window.__state.config.apps['com.google.Chrome']['no-underline']") is False, "underline switch saves")
    check(classic.is_disabled(), "classic needs no underline")
    pg.screenshot(path=f"{OUT}/5-apps-added.png")
    pg.get_by_role("button", name="Remove Google Chrome").click()
    check(pg.evaluate("'com.google.Chrome' in window.__state.config.apps") is False, "remove works")
    # Escape closes picker
    pg.get_by_role("button", name="Add app…").click(); pg.keyboard.press("Escape"); pg.wait_for_timeout(100)
    check(pg.locator("dialog[open]").count() == 0, "Esc closes picker")
    # Column alignment
    for col in [2, 3, 4]:
        xs = pg.evaluate(f"[...document.querySelectorAll('.list__row > :nth-child({col})')].map(e => Math.round(e.firstElementChild.getBoundingClientRect().x))")
        check(len(set(xs)) == 1, f"column {col} aligned {xs}")
    pg.get_by_role("button", name="About").click(); pg.wait_for_timeout(200)
    pg.screenshot(path=f"{OUT}/6-about.png")
    check(not errs, f"no console errors {errs}")
    ctx.close()

    # 4. Not turned on after setup: banner.
    ctx, pg, errs = page_with(p, dict(DEFAULT, **{"ui-language":"vi"}), dict(READY, enabled=False, selected=False))
    check(pg.locator("h1").inner_text() == "Chào mừng đến với vkey", "welcome when installed but off (VI)")
    pg.screenshot(path=f"{OUT}/7-welcome-off-vi.png")
    pg.get_by_role("button", name="Để sau").click()
    check(pg.locator(".banner").count() == 1, "not-on banner after skipping")
    pg.screenshot(path=f"{OUT}/8-banner-vi.png")
    ctx.close()
    p.close()
srv.terminate()
print(f"screenshots in {OUT}")
sys.exit(1 if check.failed else 0)
