// Behaviour and accessibility checks for the built settings UI, against a fake backend.
//   trunk build && node tests/smoke.mjs
import assert from "node:assert/strict";
import { chromium, serve, mockBackend, SECTIONS, MACROS } from "./harness.mjs";

const server = await serve();
const browser = await chromium.launch();
let failed = 0;

async function check(name, opts, body) {
  const page = await browser.newPage({ viewport: { width: 840, height: 600 }, ...opts.page });
  page.setDefaultTimeout(5000);
  const problems = [];
  page.on("console", (m) => m.type() === "error" && problems.push(m.text()));
  page.on("pageerror", (e) => problems.push(e.message));
  try {
    await mockBackend(page, opts);
    await page.goto(server.url);
    await page.locator(".nav-item").first().waitFor();
    await body(page);
    assert.deepEqual(problems, [], "console errors");
    console.log(`ok   ${name}`);
  } catch (e) {
    failed += 1;
    console.error(`FAIL ${name}\n     ${e.message.replaceAll("\n", "\n     ")}`);
  } finally {
    await page.close();
  }
}

const open = (page, section) => page.locator(".nav-item").nth(SECTIONS.indexOf(section)).click();
const saved = (page) =>
  page.evaluate(() => window.__calls.filter((c) => c.cmd === "set_config").at(-1)?.args.snapshot);

/** Every problem a screen reader or low-vision user would hit on the current page. */
const audit = (page) =>
  page.evaluate(() => {
    const out = [];
    const visible = (el) => el.checkVisibility({ opacityProperty: false });
    const byId = (ids) =>
      (ids ?? "").split(/\s+/).map((id) => document.getElementById(id)?.textContent ?? "").join(" ");
    for (const el of document.querySelectorAll("input, select, textarea, button")) {
      if (!visible(el)) continue;
      const name =
        el.getAttribute("aria-label") ||
        byId(el.getAttribute("aria-labelledby")).trim() ||
        [...(el.labels ?? [])].map((l) => l.textContent).join(" ") ||
        (el.tagName === "BUTTON" ? el.textContent : "");
      if (!name.trim()) out.push(`no accessible name: ${el.outerHTML.slice(0, 100)}`);
    }
    if (document.querySelectorAll("h1").length !== 1) out.push("the page needs exactly one h1");
    const main = document.querySelector("main");
    if (main.scrollWidth > main.clientWidth) out.push("content overflows sideways");
    for (const id of [...document.querySelectorAll("[id]")].map((e) => e.id)) {
      if (document.querySelectorAll(`[id="${id}"]`).length > 1) out.push(`duplicate id ${id}`);
    }

    // WCAG 2.2 AA text contrast, with translucent backgrounds composited.
    const parse = (c) => {
      const [r, g, b, a = 1] = c.match(/[\d.]+/g).map(Number);
      return { r, g, b, a };
    };
    const over = (top, base) => ({
      r: top.r * top.a + base.r * (1 - top.a),
      g: top.g * top.a + base.g * (1 - top.a),
      b: top.b * top.a + base.b * (1 - top.a),
      a: 1,
    });
    const background = (el) => {
      const layers = [];
      for (let e = el; e; e = e.parentElement) layers.push(parse(getComputedStyle(e).backgroundColor));
      return layers.reverse().reduce((base, top) => over(top, base), { r: 255, g: 255, b: 255, a: 1 });
    };
    const luminance = ({ r, g, b }) => {
      const f = (v) => ((v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
      return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
    };
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const text = walker.currentNode.textContent.trim();
      const el = walker.currentNode.parentElement;
      if (!text || !visible(el) || el.closest("code, :disabled, .sr-only, .dimmed, script, style")) continue;
      if (/^[a-z]\w+\.[a-z]\w*$/.test(text)) out.push(`untranslated key: ${text}`);
      if (el.closest("label, .segmented")?.querySelector(":disabled")) continue;
      const bg = background(el);
      const [hi, lo] = [luminance(over(parse(getComputedStyle(el).color), bg)), luminance(bg)].sort((a, b) => b - a);
      const ratio = (hi + 0.05) / (lo + 0.05);
      if (ratio < 4.5) out.push(`contrast ${ratio.toFixed(2)}: "${text.slice(0, 40)}"`);
    }
    return [...new Set(out)];
  });

const RULES = {
  "com.apple.Terminal": { display_name: "Terminal", pinned_mode: "english", strategy: "auto", excluded: false },
};

for (const colorScheme of ["light", "dark"]) {
  for (const [ui_language, platform] of [["vietnamese", "linux"], ["english", "macos"]]) {
    await check(
      `every page is accessible (${colorScheme}, ${ui_language}, ${platform})`,
      { page: { colorScheme, viewport: { width: 760, height: 540 } }, platform, config: { ui_language }, macros: MACROS, rules: RULES },
      async (page) => {
        for (const section of SECTIONS) {
          await open(page, section);
          await page.locator("main details").evaluateAll((all) => all.forEach((d) => (d.open = true)));
          // Colours fade for 140 ms after a page change.
          await page.evaluate(() => Promise.all(document.getAnimations().map((a) => a.finished)));
          assert.deepEqual(await audit(page), [], section);
        }
        assert.equal(await page.locator("html").getAttribute("lang"), ui_language === "english" ? "en" : "vi");
      },
    );
  }
}

for (const [name, opts] of Object.entries({
  install: { status: { installed: false, enabled: false, selected: false, conflicting_apps: ["EVKey"] } },
  enable: { platform: "windows", status: { enabled: false, selected: false } },
  "KDE Plasma": { platform: "linux", status: { needs_kwin_setup: true } },
  "corrupt file and policy": {
    issues: [
      { file: "macros.toml", message: "expected `=`" },
      { file: "/etc/vkey/policy.toml", message: "expected `=`" },
    ],
  },
  "corrupt file": { issues: [{ file: "macros.toml", message: "expected `=`" }] },
  "load failure": { fail: { get_config: "permission denied" } },
})) {
  for (const colorScheme of ["light", "dark"]) {
    await check(`notices are accessible (${name}, ${colorScheme})`, { ...opts, page: { colorScheme } }, async (page) => {
      await page.locator(".banner").first().waitFor();
      assert.deepEqual(await audit(page), []);
    });
  }
}

await check("the playground types Vietnamese", {}, async (page) => {
  const field = page.locator(".try-input");
  await field.click();
  await page.keyboard.type("Tieengs Vieetj ddeer thuwr");
  assert.equal(await field.inputValue(), "Tiếng Việt để thử");
  assert.match(await page.locator("#try-hint").innerText(), /thuwr\s*→\s*thử/);
  await page.keyboard.press("Escape");
  assert.equal(await field.inputValue(), "Tiếng Việt để thuwr");
  await page.keyboard.press("Backspace");
  assert.equal(await field.inputValue(), "Tiếng Việt để thuw");
  await page.keyboard.press("Home");
  await page.keyboard.type("ddax ");
  assert.equal(await field.inputValue(), "đã Tiếng Việt để thuw");
});

await check("the playground follows the settings", { macros: MACROS }, async (page) => {
  await page.getByText("VNI", { exact: true }).click();
  assert.equal((await saved(page)).config.method, "vni");
  const field = page.locator(".try-input");
  await field.click();
  await page.keyboard.type("tie6ng1 vn ");
  assert.equal(await field.inputValue(), "tiếng Việt Nam ");
});

await check("choices work from the keyboard", { platform: "windows" }, async (page) => {
  await page.locator('main input[type="radio"]').first().focus();
  await page.keyboard.press("ArrowRight");
  assert.equal((await saved(page)).config.method, "simple_telex");
  await page.keyboard.press("Control+2");
  assert.equal(await page.locator("h1").innerText(), "Thông minh");
  const toggle = page.getByRole("switch").first();
  await toggle.focus();
  await page.keyboard.press("Space");
  assert.equal((await saved(page)).config.restore_non_vietnamese, false);
  assert.equal(await toggle.evaluate((e) => e === document.activeElement), true, "focus is kept");
});

await check("words can be kept as typed", {}, async (page) => {
  const type = async (keys) => {
    await open(page, "typing");
    await page.locator(".try-input").click();
    await page.keyboard.type(keys);
    return page.locator(".try-input").inputValue();
  };
  assert.equal(await type("test "), "tét ");
  await open(page, "smart");
  const input = page.locator("#keep-words");
  await input.fill("tét");
  assert.equal(await input.getAttribute("aria-invalid"), "true");
  await page.keyboard.press("Enter");
  assert.equal(await saved(page), undefined);
  await input.fill("test  these Test");
  await page.keyboard.press("Enter");
  assert.deepEqual((await saved(page)).config.keep_words, ["test", "these"]);
  assert.equal(await input.inputValue(), "");
  await page.getByRole("button", { name: "Bỏ từ these" }).press("Enter");
  assert.deepEqual((await saved(page)).config.keep_words, ["test"]);
  assert.equal(await input.evaluate((e) => e === document.activeElement), true, "focus is kept");
  assert.equal(await type("test these "), "test thế ");
});

await check("a broken policy is not described as the user's file", {
  issues: [{ file: "C:\\ProgramData\\vkey\\policy.toml", message: "expected `=`" }],
}, async (page) => {
  const banner = page.locator(".banner-warn");
  assert.match(await banner.innerText(), /quản trị viên/);
  assert.doesNotMatch(await banner.innerText(), /\.bak/);
  await page.getByText("VNI", { exact: true }).click();
  await page.locator(".save-state").getByText("Đã lưu").waitFor();
  assert.equal(await banner.count(), 1, "saving does not repair the policy");
});

await check("KDE Plasma users are sent to the right setting", {
  platform: "linux",
  status: { needs_kwin_setup: true },
}, async (page) => {
  const banner = page.locator(".banner", { hasText: "KDE Plasma" });
  await banner.getByRole("button", { name: "Mở cài đặt…" }).click();
  const calls = await page.evaluate(() => window.__calls.map((c) => c.cmd));
  assert.ok(calls.includes("open_input_sources_settings"));
});

await check("problems can be reported", {}, async (page) => {
  await open(page, "about");
  await page.getByRole("button", { name: "Báo lỗi…" }).click();
  const calls = await page.evaluate(() =>
    window.__calls.filter((c) => c.cmd === "report_problem").map((c) => c.args ?? null),
  );
  assert.deepEqual(calls, [null], "the window sends nothing along");
});

await check("macros can be added, edited, deleted and restored", { macros: MACROS }, async (page) => {
  await open(page, "macros");
  const [trigger, expansion] = [page.locator("#macro-trigger"), page.locator("#macro-expansion")];
  const add = page.locator('form button[type="submit"]');
  await trigger.fill("a b");
  assert.equal(await trigger.getAttribute("aria-invalid"), "true");
  assert.equal(await add.isDisabled(), true);
  await trigger.fill("tphcm");
  await expansion.fill("Thành phố Hồ Chí Minh");
  await page.keyboard.press("Enter");
  assert.deepEqual((await saved(page)).macros.entries.map((e) => e.trigger), ["vn", "hn", "today", "tphcm"]);
  await page.getByRole("button", { name: "Sửa gõ tắt hn" }).click();
  await expansion.fill("Hà Nội mới");
  await add.click();
  assert.equal((await saved(page)).macros.entries[1].expansion, "Hà Nội mới");
  await page.getByRole("button", { name: "Xóa gõ tắt vn" }).click();
  assert.equal((await saved(page)).macros.entries.length, 3);
  await page.locator(".toast-action").click();
  assert.equal((await saved(page)).macros.entries.length, 4);
});

await check("UniKey lists can be imported", { macros: MACROS }, async (page) => {
  await open(page, "macros");
  await page.locator('main button[aria-expanded="false"]').click();
  await page.locator('input[type="file"]').setInputFiles({
    name: "ukmacro.txt",
    mimeType: "text/plain",
    buffer: Buffer.from("\ufeff;DO NOT DELETE THIS LINE*** version=1 ***\nvn:Việt Nam\nsg:Sài Gòn\n"),
  });
  await page.getByText("1 mục mới, 1 mục cập nhật").waitFor();
  await page.locator(".panel .btn-primary").click();
  assert.equal((await saved(page)).macros.entries.at(-1).expansion, "Sài Gòn");
});

await check("app rules", {}, async (page) => {
  await open(page, "apps");
  await page.locator("#app-id").fill("a*b");
  assert.equal(await page.locator("#app-id").getAttribute("aria-invalid"), "true");
  await page.locator("main select").first().selectOption("com.apple.Terminal");
  await page.locator("main .btn-primary").click();
  const mode = page.getByRole("combobox", { name: "Chế độ gõ trong Terminal" });
  await mode.focus();
  await mode.selectOption("en");
  assert.equal((await saved(page)).apps.rules["com.apple.Terminal"].pinned_mode, "english");
  assert.equal(await mode.evaluate((e) => e === document.activeElement), true, "focus is kept");
});

await check("setup moves from install to ready", { status: { installed: false, enabled: false, selected: false } }, async (page) => {
  assert.equal(await page.locator('[aria-current="step"]').innerText().then((t) => t.includes("Cài đặt")), true);
  await page.locator(".setup .btn-primary").click();
  await page.locator(".toast").waitFor();
  assert.equal(await page.locator(".setup").count(), 0);
});

await check("a dismissed administrator prompt is not an error", {
  status: { installed: false, enabled: false, selected: false },
  fail: { install_ime: { code: "cancelled", detail: "" } },
}, async (page) => {
  await page.locator(".setup .btn-primary").click();
  await page.getByText("Đã hủy.").waitFor();
  assert.equal(await page.locator(".banner-error").count(), 0);
});

await check("install problems are explained in the user's language", {
  platform: "linux",
  status: { installed: false, enabled: false, selected: false },
  fail: { install_ime: { code: "ibus_missing", detail: "" } },
}, async (page) => {
  await page.locator(".setup .btn-primary").click();
  await page.getByText("Máy chưa cài IBus.").waitFor();
});

await check("managed settings are locked", {
  policy: { locked_method: "telex", disable_update_check: true, excluded_apps: ["com.apple.Terminal"] },
  rules: { "com.apple.Terminal": { ...RULES["com.apple.Terminal"], excluded: true } },
}, async (page) => {
  assert.equal(await page.locator('main input[type="radio"]').first().isDisabled(), true);
  await open(page, "apps");
  assert.equal(await page.getByRole("combobox", { name: "Chế độ gõ trong Terminal" }).isDisabled(), true);
  await open(page, "about");
  assert.equal(await page.getByRole("switch").isDisabled(), true);
});

await check("settings that cannot be read are never overwritten", { fail: { get_config: "permission denied" } }, async (page) => {
  await page.getByText("permission denied").waitFor();
  await page.getByText("EN", { exact: true }).click();
  assert.equal(await saved(page), undefined);
});

await check("the converter warns when characters are lost", {}, async (page) => {
  await open(page, "tools");
  await page.locator("select").first().selectOption("unicode");
  await page.locator("select").nth(1).selectOption("tcvn3");
  await page.locator("#conv-input").fill("cộng hòa");
  assert.equal((await page.locator(".footnote[role=status]").innerText()).trim(), "");
  await page.locator("#conv-input").fill("CỘNG HÒA");
  await page.getByText("Một số ký tự không có trong bảng mã đích").waitFor();
});

await check("a save says which settings the window knew", {}, async (page) => {
  await page.getByText("VNI", { exact: true }).click();
  await page.getByText("Telex", { exact: true }).first().click();
  const calls = await page.evaluate(() => window.__calls.filter((c) => c.cmd === "set_config").map((c) => c.args));
  assert.deepEqual(calls.map((a) => [a.base.config.method, a.snapshot.config.method]), [["telex", "vni"], ["vni", "telex"]]);
});

await check("a failed save is reported and can be retried", { fail: { set_config: "disk full" } }, async (page) => {
  await page.getByText("VNI", { exact: true }).click();
  await page.getByRole("alert").waitFor();
  assert.match(await page.locator(".save-state").innerText(), /Chưa lưu/);
  // Coming back to the window must not replace the change with what is on disk.
  const reads = () => page.evaluate(() => window.__calls.filter((c) => c.cmd === "ime_status").length);
  const before = await reads();
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await page.waitForFunction((n) => window.__calls.filter((c) => c.cmd === "ime_status").length > n, before);
  await page.waitForTimeout(200);
  await page.getByRole("alert").getByRole("button").first().click();
  await page.waitForFunction(() => window.__calls.filter((c) => c.cmd === "set_config").length === 2);
  const saved = await page.evaluate(() => window.__calls.filter((c) => c.cmd === "set_config").map((c) => c.args.snapshot.config.method));
  assert.deepEqual(saved, ["vni", "vni"]);
});

await check("VKey that cannot start is not left without a word", {
  status: { selected: false },
  fail: { select_ime: { code: "logout_required", detail: "" } },
}, async (page) => {
  await open(page, "about");
  await page.getByRole("button", { name: "Chuyển sang VKey" }).first().click();
  await page.getByText("Hãy đăng xuất rồi đăng nhập lại").waitFor();
});

await check("leaving a page while it waits for an answer is harmless", {
  config: { check_updates_opt_in: true },
  delay: { check_update: 200, clear_app_memory: 200 },
}, async (page) => {
  await page.evaluate(() => {
    const slowly = (value) => new Promise((ok) => setTimeout(() => ok(value), 200));
    Object.defineProperty(navigator, "clipboard", { value: { writeText: () => slowly() } });
    File.prototype.text = () => slowly("a = b");
  });
  for (const [section, button] of [["about", "Kiểm tra ngay"], ["smart", "Xóa lịch sử"], ["macros", "Sao chép tất cả"]]) {
    await open(page, section);
    await page.getByRole("button", { name: button }).click();
    await open(page, "typing");
  }
  await open(page, "macros");
  await page.locator("main button[aria-expanded]").click();
  await page.locator('input[type="file"]').setInputFiles({ name: "a.txt", mimeType: "text/plain", buffer: Buffer.from("a = b") });
  await open(page, "tools");
  await page.locator("#conv-input").fill("ab");
  await page.getByRole("button", { name: "Sao chép" }).click();
  await open(page, "typing");
  await page.waitForTimeout(400);
  await page.locator(".try-input").click();
  await page.keyboard.type("vieetj");
  assert.equal(await page.locator(".try-input").inputValue(), "việt", "the interface still works");
});

await check("updates can be checked", {
  config: { check_updates_opt_in: true },
  update: { current_version: "0.1.0", latest_version: "9.9.9", up_to_date: false, message: "available" },
}, async (page) => {
  await open(page, "about");
  await page.getByRole("button", { name: "Kiểm tra ngay" }).click();
  await page.getByText("Đã có bản 9.9.9").waitFor();
  await page.getByRole("button", { name: "Tải về" }).waitFor();
});

await check("the policy is known before anything can be changed, and read again later", {
  policy: { locked_method: "telex", disable_update_check: false, excluded_apps: [] },
  delay: { managed_policy: 300 },
}, async (page) => {
  const method = page.locator('main input[type="radio"]').first();
  await method.waitFor({ state: "attached" });
  assert.equal(await method.isDisabled(), true);
  await page.evaluate(() => {
    window.__backend.policy = { locked_method: null, disable_update_check: false, excluded_apps: [] };
    window.dispatchEvent(new Event("focus"));
  });
  await page.waitForFunction(() => !document.querySelector('main input[type="radio"]').disabled);
});

await check("undo never reverts a change made elsewhere", { macros: MACROS }, async (page) => {
  await open(page, "macros");
  await page.getByRole("button", { name: "Xóa gõ tắt vn" }).click();
  await page.locator(".toast-action").waitFor();
  await page.locator(".save-state").getByText("Đã lưu").waitFor();
  // Coming back without a change keeps it.
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await page.waitForTimeout(100);
  assert.equal(await page.locator(".toast-action").count(), 1);
  await page.evaluate(() => {
    window.__backend.snapshot = structuredClone(window.__backend.snapshot);
    window.__backend.snapshot.config.method = "vni";
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator(".toast").waitFor({ state: "detached", timeout: 1500 });
});

await check("the settings can be reset and brought back", { config: { method: "vni" } }, async (page) => {
  await open(page, "about");
  await page.getByRole("button", { name: "Khôi phục mặc định" }).click();
  assert.equal((await saved(page)).config.method, "telex");
  await page.locator(".toast-action").click();
  assert.equal((await saved(page)).config.method, "vni");
});

await check("the key guide follows the language", {}, async (page) => {
  await page.locator(".details-inline > summary").click();
  await page.getByText("Dấu thanh", { exact: true }).waitFor();
  await page.getByText("EN", { exact: true }).click();
  await page.getByText("Tones", { exact: true }).waitFor();
  await page.getByText("remove tone", { exact: true }).waitFor();
});

await check("the playground ends and continues words like an app", { macros: MACROS }, async (page) => {
  const field = page.locator(".try-input");
  await field.click();
  await page.keyboard.type("vn");
  await page.keyboard.press("Enter");
  assert.equal(await field.inputValue(), "Việt Nam");
  await page.keyboard.type(" vn");
  await page.keyboard.press("Tab");
  assert.equal(await field.inputValue(), "Việt Nam Việt Nam");
  assert.equal(await field.evaluate((e) => e === document.activeElement), false, "Tab moves on");

  await field.fill("");
  await page.keyboard.type("tieeng ");
  await page.keyboard.press("Backspace");
  assert.equal(await field.inputValue(), "tiêng");
  await page.keyboard.type("s");
  assert.equal(await field.inputValue(), "tiếng");

  await field.selectText();
  await page.keyboard.press("Escape");
  assert.equal(await field.inputValue(), "tiếng", "Escape deletes nothing");
  await page.keyboard.press("Backspace");
  assert.equal(await field.inputValue(), "");
  // The word changes when it ends, and so must what is shown for it.
  await page.keyboard.type("vn ");
  assert.match(await page.locator("#try-hint").innerText(), /vn\s*→\s*Việt Nam/);
});

await check("the copied text in a preview is named in the user's language", {
  macros: [{ trigger: "cb", expansion: "<{clipboard}>", enabled: true }],
}, async (page) => {
  await page.locator(".try-input").click();
  await page.keyboard.type("cb ");
  assert.equal(await page.locator(".try-input").inputValue(), "<[nội dung đã sao chép]> ");
});

await check("macros.toml is imported as it is", { macros: [] }, async (page) => {
  await open(page, "macros");
  const toggle = page.locator("main button[aria-expanded]");
  const text = page.locator("#macro-import");
  await toggle.click();
  await text.fill('[[entries]]\ntrigger = "a"\nexpansion = b');
  await page.getByText("Dòng 3: không đúng định dạng macros.toml").waitFor();
  assert.equal(await text.getAttribute("aria-invalid"), "true");
  await page.getByRole("button", { name: "Hủy" }).click();
  assert.equal(await toggle.evaluate((e) => e === document.activeElement), true, "focus is kept");
  await toggle.click();
  await text.fill('[[entries]]\ntrigger = "a" # mine\nexpansion = "\\u1EC7"\nenabled = false');
  await page.locator(".panel .btn-primary").click();
  assert.deepEqual((await saved(page)).macros.entries, [{ trigger: "a", expansion: "ệ", enabled: false }]);
  assert.equal(await toggle.evaluate((e) => e === document.activeElement), true, "focus is kept");
});

await check("one macro is not several", { config: { ui_language: "english" }, macros: [] }, async (page) => {
  await open(page, "macros");
  await page.locator("main button[aria-expanded]").click();
  await page.locator("#macro-import").fill("a = b");
  await page.locator(".panel .btn-primary").click();
  await page.getByText("Imported 1 macro", { exact: true }).waitFor();
});

await check("Windows enables VKey without asking for approval", {
  platform: "windows",
  status: { enabled: false, selected: false },
}, async (page) => {
  await page.getByRole("button", { name: "Bật tự động" }).click();
  await page.locator(".toast").waitFor();
  const calls = await page.evaluate(() => window.__calls.map((c) => c.cmd));
  assert.ok(calls.includes("select_ime"));
  assert.ok(!calls.includes("install_ime"));
});

await check("an engine that the system does not know is installed again", {
  platform: "windows",
  status: { registered: false, enabled: false, selected: false },
}, async (page) => {
  await page.getByRole("button", { name: "Cài đặt VKey" }).waitFor();
});

await check("the setup asks for the state only while it waits", { status: { selected: false } }, async (page) => {
  const reads = () => page.evaluate(() => window.__calls.filter((c) => c.cmd === "ime_status").length);
  await page.waitForTimeout(3300);
  assert.ok((await reads()) > 1);
  await page.locator(".setup").getByRole("button", { name: "Để sau" }).click();
  const before = await reads();
  await page.waitForTimeout(3300);
  assert.equal(await reads(), before);
});

await check("removing VKey starts the setup over", {}, async (page) => {
  await open(page, "about");
  await page.getByRole("button", { name: "Gỡ cài đặt" }).click();
  // A button whose own text changes says nothing to a screen reader.
  await page.locator('[role="status"]', { hasText: "Xác nhận: Gỡ cài đặt?" }).waitFor({ state: "attached" });
  await page.locator(".btn-danger-armed").click();
  await page.locator(".setup").getByRole("button", { name: "Cài đặt VKey" }).waitFor();
  await page.evaluate(() => {
    Object.assign(window.__backend.status, { installed: true, enabled: true });
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator(".setup").getByRole("button", { name: "Chuyển sang VKey" }).waitFor();
});

await check("the window is asked for once the interface is there", {}, async (page) => {
  const calls = await page.evaluate(() => window.__calls.filter((c) => c.cmd === "show_window").length);
  assert.equal(calls, 1);
});

await check("the settings folder can be opened", {}, async (page) => {
  await open(page, "about");
  await page.getByRole("button", { name: "Mở thư mục" }).click();
  const calls = await page.evaluate(() =>
    window.__calls.filter((c) => c.cmd === "open_settings_folder").map((c) => c.args ?? null),
  );
  assert.deepEqual(calls, [null], "the window names no path");
});

await check("a word can be kept from the playground", {}, async (page) => {
  const field = page.locator(".try-input");
  const hint = page.locator("#try-hint");
  const keep = page.getByRole("button", { name: "Giữ nguyên từ này: test" });
  await field.click();
  await page.keyboard.type("Test ");
  assert.equal(await field.inputValue(), "Tét ");
  await page.getByRole("button", { name: "Giữ nguyên từ này: Test" }).press("Enter");
  assert.deepEqual((await saved(page)).config.keep_words, ["test"]);
  assert.equal(await field.evaluate((e) => e === document.activeElement), true, "focus is kept");
  await page.getByText("Sẽ giữ nguyên “test” khi gõ").waitFor();
  await field.fill("");
  await page.keyboard.type("test ");
  assert.equal(await field.inputValue(), "test ");
  assert.match(await hint.innerText(), /có trong danh sách từ giữ nguyên/);
  assert.equal(await keep.count(), 0);
  // Undo makes the word Vietnamese again.
  await page.locator(".toast-action").click();
  await field.fill("");
  await page.keyboard.type("test ");
  assert.equal(await field.inputValue(), "tét ");
});

await check("the playground says why a word is not what its keys mean", { macros: MACROS }, async (page) => {
  const hint = page.locator("#try-hint");
  await page.locator(".try-input").click();
  await page.keyboard.type("vn ");
  assert.match(await hint.innerText(), /gõ tắt/);
  assert.equal(await hint.getByRole("button").count(), 0, "a macro is no word to keep");
  await page.keyboard.type("windows ");
  assert.match(await hint.innerText(), /windows\s*→\s*windows/);
  await page.keyboard.type("tieeng ");
  assert.match(await hint.innerText(), /tieeng\s*→\s*tiêng/);
});

await check("the examples follow the settings", {}, async (page) => {
  const active = () => page.locator(".example.active").innerText();
  assert.match(await active(), /hòa/);
  await page.locator(".seg-btn", { hasText: "Kiểu mới" }).click();
  assert.match(await active(), /hoà/);
  await page.locator("details.disclosure > summary").click();
  assert.equal(await page.locator(".underlined").count(), 0);
  await page.getByRole("switch", { name: "Hiện gạch chân khi đang gõ" }).press("Space");
  assert.equal(await page.locator(".underlined").innerText(), "chào");
});

await check("placeholders are inserted at the caret", { macros: [] }, async (page) => {
  await open(page, "macros");
  const text = page.locator("#macro-expansion");
  await page.locator("#macro-trigger").fill("d");
  await text.fill("Ngày ệ xx!");
  // Counted in UTF-16, and in place of the selected `xx`.
  await text.evaluate((e) => e.setSelectionRange(7, 9));
  await page.getByRole("button", { name: "+ Ngày", exact: true }).press("Enter");
  assert.equal(await text.inputValue(), "Ngày ệ {date:%d/%m/%Y}!");
  await page.keyboard.type("?");
  assert.equal(await text.inputValue(), "Ngày ệ {date:%d/%m/%Y}?!");
  for (const [name, inserted] of [["+ Ngày ISO", "{date:%Y-%m-%d}"], ["+ Giờ", "{date:%H:%M}"], ["+ Nội dung đã sao chép", "{clipboard}"]]) {
    await text.fill("");
    await page.getByRole("button", { name, exact: true }).click();
    assert.equal(await text.inputValue(), inserted);
  }
  await page.locator('form button[type="submit"]').click();
  assert.equal((await saved(page)).macros.entries[0].expansion, "{clipboard}");
});

await check("duplicate macros are marked, and all can be turned on or off", {
  macros: [
    { trigger: "vn", expansion: "Một", enabled: true },
    { trigger: "vn", expansion: "Hai", enabled: true },
  ],
}, async (page) => {
  await open(page, "macros");
  const marked = page.locator(".row", { hasText: "Trùng, không dùng" });
  assert.match(await marked.innerText(), /Hai/);
  assert.equal(await marked.count(), 1);
  await page.getByRole("switch", { name: "Dùng gõ tắt vn" }).first().press("Space");
  assert.equal(await marked.count(), 0, "the first one is off, so the second is used");
  const states = async () => (await saved(page)).macros.entries.map((e) => e.enabled);
  await page.getByRole("button", { name: "Tắt tất cả" }).click();
  assert.deepEqual(await states(), [false, false]);
  await page.getByRole("button", { name: "Bật tất cả" }).click();
  assert.deepEqual(await states(), [true, true]);
  await page.locator(".toast-action").click();
  assert.deepEqual(await states(), [false, false]);
});

const MANY = Array.from({ length: 12 }, (_, i) => ({ bundle_id: `org.app${i}`, name: `App ${i}` }));

await check("many apps and rules can be filtered", {
  platform: "windows",
  apps: [...MANY, { bundle_id: "code.exe", name: "Visual Studio Code" }],
  rules: Object.fromEntries(MANY.map((a) => [a.bundle_id, { ...RULES["com.apple.Terminal"], display_name: a.name }])),
}, async (page) => {
  await open(page, "apps");
  await page.getByRole("searchbox", { name: "Lọc ứng dụng đang chạy…" }).fill("STUDIO");
  await page.getByRole("combobox", { name: "Ứng dụng đang chạy" }).selectOption("code.exe");
  await page.locator("main .btn-primary").click();
  assert.ok((await saved(page)).apps.rules["code.exe"]);
  const filter = page.getByRole("searchbox", { name: "Lọc quy tắc…" });
  await filter.fill("app11");
  await page.getByText("1 quy tắc", { exact: true }).waitFor();
  assert.equal(await page.locator(".row-wrap").count(), 1);
  await filter.fill("zzz");
  await page.getByText("Không có quy tắc nào khớp").waitFor();
  await page.getByText("Mã ứng dụng là gì?").click();
  await page.getByText("Task Manager").waitFor();
});

const METHODS = ["Một kiểu gõ có tên dài", "Kiểu gõ của tôi", "Another method of my own"].map((name, i) => ({
  id: `own${i}`,
  name,
  standalone_w_to_u_horn: false,
  bracket_shortcuts: false,
  tones: [],
  marks: {
    circumflex_same_key: [],
    circumflex_keys: [],
    horn_keys: [],
    breve_keys: [],
    stroke_same_key: false,
    stroke_keys: [],
  },
}));

for (const [name, viewport] of [["narrow", { width: 480, height: 400 }], ["usual", { width: 760, height: 540 }]]) {
  await check(`everything is reachable in a ${name} window`, {
    page: { viewport }, methods: METHODS, macros: MACROS, rules: RULES,
  }, async (page) => {
    await page.getByText(METHODS[2].name, { exact: true }).waitFor();
    for (const section of SECTIONS) {
      await open(page, section);
      await page.locator("main details").evaluateAll((all) => all.forEach((d) => (d.open = true)));
      await page.evaluate(() => Promise.all(document.getAnimations().map((a) => a.finished)));
      assert.deepEqual(await audit(page), [], section);
      const cut = await page.evaluate(() =>
        [...document.querySelectorAll("main .group, main .segmented, main .row")]
          .filter((e) => e.scrollWidth > e.clientWidth + 1)
          .map((e) => e.className),
      );
      assert.deepEqual(cut, [], section);
    }
  });
}

await check("high contrast shows borders and states", {
  page: { forcedColors: "active" },
  issues: [{ file: "macros.toml", message: "expected `=`" }],
}, async (page) => {
  const style = (selector, property) =>
    page.locator(selector).first().evaluate((e, p) => getComputedStyle(e)[p], property);
  assert.equal(await style("main select", "backgroundImage"), "none");
  assert.notEqual(await style(".status-dot", "borderTopWidth"), "0px");
  assert.notEqual(await style(".banner-warn", "borderTopColor"), "rgba(0, 0, 0, 0)");
});

await browser.close();
server.close();
process.exit(failed ? 1 : 0);
