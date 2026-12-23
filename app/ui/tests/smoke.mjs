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

await browser.close();
server.close();
process.exit(failed ? 1 : 0);
