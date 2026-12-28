// 直接挂载公共组件，覆盖两种浏览器、五套正式色板和键盘交互。@author Andersen
import { test } from "node:test";
import assert from "node:assert/strict";
import { readdir, readFile } from "node:fs/promises";
import { chromium, webkit } from "@playwright/test";
import { checkMailLayout } from "./checks/mail-layout.mjs";
import { gallery } from "../gallery/serve.mjs";
import { palettes } from "../gallery/palettes.mjs";

function ratio(a, b) {
  const lum = (hex) =>
    hex
      .slice(1)
      .match(/../g)
      .map((v) => parseInt(v, 16) / 255)
      .map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4))
      .reduce((n, v, i) => n + v * [0.2126, 0.7152, 0.0722][i], 0.05);
  const x = lum(a),
    y = lum(b);
  return Math.max(x, y) / Math.min(x, y);
}
const pairs = [
  "text/page",
  "dim/page",
  "accent/page",
  "sub/list",
  "on_accent/accent",
  "success/list",
  "error/list",
  "star/list",
  "info/list",
  "warning/list",
  "text/field",
  "text/selected",
];
test("正式包不包含组件预览", async () => {
  assert.ok(!(await readdir("dist")).includes("gallery.html"));
  for (const file of await readdir("dist/assets"))
    if (file.endsWith(".js"))
      assert.doesNotMatch(
        await readFile("dist/assets/" + file, "utf8"),
        /重置预览|__OWL_GALLERY_PALETTES__/,
      );
});
for (const engine of [chromium, webkit])
  test(engine.name() + " · 组件预览、键盘和主题对比度", async (ctx) => {
    const server = await gallery();
    let browser;
    ctx.after(async () => {
      try {
        await browser?.close();
      } finally {
        await server.close();
      }
    });
    browser = await engine.launch({
      executablePath: process.env["OWL_" + engine.name().toUpperCase()],
    });
    const page = await browser.newPage({
      viewport: { width: 960, height: 740 },
      reducedMotion: "reduce",
    });
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.route("**/*", (route) => {
      if (new URL(route.request().url()).hostname === "127.0.0.1")
        return route.continue();
      errors.push("unexpected external request");
      return route.abort();
    });
    page.setDefaultTimeout(10000);
    await page.goto(server.resolvedUrls.local[0] + "gallery.html");
    const toggle = page.getByRole("switch");
    await toggle.waitFor();
    assert.ok(await toggle.isChecked());
    await toggle.press("Space");
    assert.ok(!(await toggle.isChecked()));
    assert.equal(
      await toggle.evaluate(
        (el) => getComputedStyle(el, "::before").transitionDuration,
      ),
      "0s",
    );
    const picker = page.locator("select[data-providers]");
    await picker.press("Enter");
    await page.getByRole("listbox").waitFor();
    await picker.press("ArrowDown");
    await picker.press("Escape");
    assert.equal(await picker.inputValue(), "OpenAI");
    await picker.press("Enter");
    await picker.press("ArrowDown");
    await picker.press("Enter");
    assert.equal(await picker.inputValue(), "DeepSeek");
    // 长菜单只滚动自身。动态更新选项后，不能将旧位置提交给新项目。
    await picker.evaluate((el) => {
      const group = document.createElement("optgroup");
      group.label = "本地模拟选项";
      for (let i = 0; i < 40; i++)
        group.append(new Option("模拟选项 " + i, "mock" + i));
      group.lastElementChild.disabled = true;
      el.append(group);
      el.setAttribute("aria-controls", "gallery-previous");
    });
    await picker.press("Enter");
    const listbox = page.locator("#owl-choices");
    await listbox.waitFor();
    await picker.press("End");
    await page.waitForFunction(() => {
      const list = document.querySelector("#owl-choices");
      const active = list?.querySelector(".current");
      return (
        list?.scrollTop > 0 &&
        active?.textContent.includes("模拟选项 38") &&
        active.getBoundingClientRect().bottom <=
          list.getBoundingClientRect().bottom
      );
    });
    await picker.press("PageUp");
    assert.doesNotMatch(
      await listbox.locator(".current").innerText(),
      /模拟选项 38/,
    );
    await picker.evaluate((el) => el.querySelector("optgroup").remove());
    await listbox.waitFor({ state: "detached" });
    assert.equal(await picker.inputValue(), "DeepSeek");
    assert.equal(
      await picker.getAttribute("aria-controls"),
      "gallery-previous",
    );
    await picker.evaluate((el) => el.removeAttribute("aria-controls"));
    const split = page.getByRole("separator");
    // 手势被窗口切换或键盘取消时恢复原始宽度，并能开始下一轮拖动。
    for (const reason of ["blur", "Escape"]) {
      await split.hover();
      const position = await split.boundingBox();
      await page.mouse.down();
      await page.mouse.move(position.x + 42, position.y + 8, { steps: 3 });
      assert.ok(Number(await split.getAttribute("aria-valuenow")) > 228);
      if (reason === "blur")
        await page.evaluate(() => window.dispatchEvent(new Event("blur")));
      else await page.keyboard.press("Escape");
      await page.mouse.up();
      assert.equal(await split.getAttribute("aria-valuenow"), "228");
    }
    await split.press("ArrowRight");
    assert.ok(Number(await split.getAttribute("aria-valuenow")) > 228);
    await split.dblclick();
    assert.equal(await split.getAttribute("aria-valuenow"), "228");
    const opener = page.getByRole("button", { name: "预览选项" });
    await opener.click();
    await page.getByRole("menuitem").waitFor();
    await page.keyboard.press("Escape");
    await page.getByRole("menuitem").waitFor({ state: "detached" });
    assert.ok(await opener.evaluate((el) => el === document.activeElement));
    await opener.click();
    await page.getByRole("menuitem").click();
    await page.getByRole("dialog").waitFor();
    await page.keyboard.press("Escape");
    await page.getByRole("dialog").waitFor({ state: "hidden" });
    assert.ok(await opener.evaluate((el) => el === document.activeElement));
    assert.ok(!(await toggle.isChecked()));
    for (const [i, [key, colors]] of Object.entries(palettes).entries()) {
      await page.locator("nav button").nth(i).click();
      const roles = await page.locator("main").evaluate(
        (el, keys) =>
          Object.fromEntries(
            keys.map((k) => [
              k,
              getComputedStyle(el)
                .getPropertyValue("--" + k)
                .trim(),
            ]),
          ),
        Object.keys(colors).filter((k) => k !== "dark"),
      );
      assert.equal(roles.page, colors.page);
      for (const pair of pairs) {
        const [a, b] = pair.split("/");
        assert.ok(ratio(roles[a], roles[b]) >= 4.5, key + " " + pair);
      }
    }
    await page.getByRole("button", { name: "重置预览" }).click();
    await page.getByRole("button", { name: "恢复默认" }).click();
    assert.ok(await toggle.isChecked());
    for (const width of [800, 1240]) {
      await page.setViewportSize({ width, height: 740 });
      assert.ok(
        await page
          .locator("main")
          .evaluate((el) => el.scrollWidth <= el.clientWidth),
      );
    }
    if (process.env.OWL_PREVIEW && engine === chromium)
      await page.screenshot({ path: "../target/parity-ui-kit.png" });
    await checkMailLayout(page, engine.name());
    assert.deepEqual(errors, []);
  });
