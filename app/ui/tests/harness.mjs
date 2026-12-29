// Shared helpers for the settings UI checks: a static file server for `dist/` and a fake Tauri
// backend, so every platform and setup state can be exercised in a plain browser.
import { createHash } from "node:crypto";
import http from "node:http";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

// `playwright` is not a project dependency: use a local install or NODE_PATH (CI, containers).
const require = createRequire(import.meta.url);
export const { chromium } = require("playwright");

export const DIST = process.env.VKEY_UI_DIST
  ? path.resolve(process.env.VKEY_UI_DIST)
  : fileURLToPath(new URL("../dist", import.meta.url));

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".css": "text/css",
  ".wasm": "application/wasm",
};

/** The app's content security policy. Like Tauri, allow the inline script of the built page. */
async function contentSecurityPolicy() {
  const conf = new URL("../../src-tauri/tauri.conf.json", import.meta.url);
  const { csp } = JSON.parse(await readFile(conf, "utf8")).app.security;
  const html = await readFile(path.join(DIST, "index.html"), "utf8");
  const hashes = [...html.matchAll(/<script[^>]*>([^]*?)<\/script>/g)].map(
    ([, code]) => `'sha256-${createHash("sha256").update(code).digest("base64")}'`,
  );
  return csp.replace("script-src", `script-src ${hashes.join(" ")}`);
}

export async function serve() {
  const csp = await contentSecurityPolicy();
  const server = http.createServer(async (req, res) => {
    const name = new URL(req.url, "http://x").pathname;
    const file = path.join(DIST, name === "/" ? "index.html" : path.normalize(name));
    try {
      const body = await readFile(file);
      res.writeHead(200, {
        "content-type": TYPES[path.extname(file)] ?? "application/octet-stream",
        "content-security-policy": csp,
      });
      res.end(body);
    } catch {
      res.writeHead(404).end();
    }
  });
  await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
  return { url: `http://127.0.0.1:${server.address().port}/`, close: () => server.close() };
}

const manifest = await readFile(new URL("../Cargo.toml", import.meta.url), "utf8");
const VERSION = manifest.match(/^version = "(.+)"/m)[1];

export const SECTIONS = ["typing", "smart", "apps", "macros", "tools", "about"];

const CONFIG = {
  version: 1,
  method: "telex",
  tone_style: "old",
  toggle_hotkey: "ctrl_shift_tap",
  ui_language: "vietnamese",
  free_tone_placement: true,
  bracket_shortcuts: false,
  restore_non_vietnamese: true,
  keep_words: [],
  auto_capitalise: false,
  quick_telex: false,
  per_app_memory: false,
  context_hints: false,
  show_caret_badge: true,
  show_underline: false,
  check_updates_opt_in: false,
};

/** As in `MacrosConfig::default`: examples, which are off. */
const DEFAULT_MACROS = [
  { trigger: "vn", expansion: "Việt Nam", enabled: false },
  { trigger: "today", expansion: "{date:%Y-%m-%d}", enabled: false },
];

export const MACROS = [
  { trigger: "vn", expansion: "Việt Nam", enabled: true },
  { trigger: "hn", expansion: "Hà Nội", enabled: true },
  { trigger: "today", expansion: "{date:%d/%m/%Y}", enabled: false },
];

const PATHS = {
  macos: "/Library/Input Methods/vkey-ime.app",
  linux: "/usr/lib/vkey/vkey-ibus",
  windows: "C:\\Program Files\\VKey\\vkey_tsf.dll",
};

/** Install a fake backend before the app starts. `opts` overrides any part of its state. */
export async function mockBackend(page, opts = {}) {
  const platform = opts.platform ?? "macos";
  const state = {
    snapshot: {
      config: { ...CONFIG, ...opts.config },
      macros: { version: 1, enabled: true, entries: opts.macros ?? DEFAULT_MACROS },
      apps: { version: 1, rules: opts.rules ?? {} },
    },
    status: {
      installed: true,
      registered: true,
      enabled: true,
      selected: true,
      outdated: false,
      conflicting_apps: [],
      install_path: PATHS[platform],
      version: VERSION,
      system_lang_vi: true,
      needs_kwin_setup: false,
      platform,
      ...opts.status,
    },
    apps: opts.apps ?? [
      { bundle_id: "com.apple.Safari", name: "Safari" },
      { bundle_id: "com.apple.Terminal", name: "Terminal" },
    ],
    issues: opts.issues ?? [],
    policy: opts.policy ?? { locked_method: null, disable_update_check: false, excluded_apps: [] },
    fail: opts.fail ?? {},
    update: opts.update ?? null,
    methods: opts.methods ?? [],
    /** Milliseconds that a command takes. */
    delay: opts.delay ?? {},
    version: VERSION,
  };
  await page.addInitScript((s) => {
    const calls = (window.__calls = []);
    const ready = { installed: true, registered: true, enabled: true, selected: true, outdated: false };
    // For tests that change something behind the window's back.
    window.__backend = s;
    window.__TAURI_INTERNALS__ = {
      async invoke(cmd, args) {
        calls.push({ cmd, args: args && JSON.parse(JSON.stringify(args)) });
        if (s.delay[cmd]) await new Promise((ok) => setTimeout(ok, s.delay[cmd]));
        if (s.fail[cmd]) throw s.fail[cmd];
        switch (cmd) {
          case "get_config":
            return structuredClone(s.snapshot);
          case "config_issues":
            return s.issues;
          case "managed_policy":
            return s.policy;
          case "set_config":
            s.snapshot = args.snapshot;
            return structuredClone(s.snapshot);
          case "ime_status":
            return { ...s.status };
          case "install_ime":
          case "select_ime":
            return (s.status = { ...s.status, ...ready });
          case "quit_conflicting_imes":
            return (s.status = { ...s.status, conflicting_apps: [] });
          case "uninstall_ime":
            return (s.status = { ...s.status, installed: false, enabled: false, selected: false });
          case "list_running_apps":
            return s.apps;
          case "list_custom_methods":
            return s.methods;
          case "check_update":
            return (
              s.update ?? {
                current_version: s.version,
                latest_version: s.version,
                up_to_date: true,
                message: "up_to_date",
              }
            );
          default:
            return null;
        }
      },
    };
  }, state);
}
