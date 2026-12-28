// 阅读期的权限、附件和目标地址核对，仅临时扩展离线主窗口替身。@author Andersen
import assert from "node:assert/strict";
import { expect } from "@playwright/test";

// 调用前已隐藏第一域的图片，下面只改另一域的规则，第一域不应重新加载。
export async function checkReaderData(page, capture) {
  const source = page.locator('[data-source="studio.invalid"]');
  const priority = await page.locator(".priority-select select").boundingBox();
  assert.ok(priority.height >= 30);
  const group = await page.locator(".remote-images").boundingBox();
  const row = await source.boundingBox();
  assert.ok(
    row.x - group.x >= 12 && group.x + group.width - row.x - row.width >= 12,
  );
  // 在授权范围之间移动焦点不会直接放宽权限，取消后也不写规则。
  await source.locator("[data-permission]").click();
  await page.getByRole("menuitem", { name: "信任此域名" }).click();
  const scope = source.locator(".rule-scope button");
  assert.equal(await scope.first().innerText(), "仅 work@example.com");
  assert.equal(await scope.last().innerText(), "全部邮箱（含新增）");
  await scope.first().focus();
  await page.keyboard.press("ArrowRight");
  assert.ok(await scope.last().evaluate((el) => el === document.activeElement));
  assert.equal(await scope.first().getAttribute("aria-pressed"), "true");
  await page.keyboard.press("Escape");
  await source.locator(".rule-intent").waitFor({ state: "detached" });
  const choose = async () => {
    await source.locator("[data-permission]").click();
    await page.getByRole("menuitem", { name: "阻止此邮件的此类内容" }).click();
    await source.locator(".rule-intent").waitFor();
  };
  await choose();
  await page.keyboard.press("Escape");
  await source.locator(".rule-intent").waitFor({ state: "detached" });
  assert.equal(
    await page.evaluate(
      () => window.operations.filter((v) => v.input?.action === "rule").length,
    ),
    0,
  );
  await page.evaluate(() => {
    const host = window.__TAURI_INTERNALS__;
    const invoke = host.invoke;
    host.invoke = async (cmd, request) => {
      const response = await invoke(cmd, request);
      if (request?.op !== "read") return response;
      host.invoke = invoke;
      return {
        ...response,
        // 长信保留原来的模拟样式和图片，邮件自带的焦点顺序必须丢弃。
        html: response.html + '<p tabindex="1">滚动样本</p>'.repeat(80),
        files: [
          { name: "表格.csv", len: 1536 },
          { name: "受限附件.exe", len: 8, blocked: true },
        ],
        links: [
          {
            id: 0,
            host: "check.example.org",
            address: "https://check.example.org/document",
          },
          {
            id: 1,
            host: "blocked.invalid",
            address: "https://blocked.invalid/document",
            blocked: true,
          },
        ],
      };
    };
  });
  await choose();
  await source.getByText("保存规则", { exact: true }).click();
  const cards = page.locator(".reader .attachment-card");
  await cards.nth(1).waitFor();
  assert.equal(await cards.first().locator("small").innerText(), "1.5 KB");
  assert.ok(await cards.nth(1).isDisabled());
  assert.match(await cards.nth(1).innerText(), /禁止导出/);
  assert.equal(
    await page.evaluate(
      () => window.operations.filter((v) => v.op === "images").length,
    ),
    1,
  );
  const links = page.locator(".reader-links");
  await links.locator("summary").click();
  await links.getByText("仅供核对，禁止打开").waitFor();
  assert.equal(await links.locator("button").count(), 1);
  assert.equal(await links.locator("a").count(), 0);
  await capture("reader-links");
  await page.keyboard.press("Escape");
  await checkReaderScroll(page);
  assert.equal(
    await page.evaluate(() =>
      window.operations.some((v) => v.op === "file" || v.op === "link"),
    ),
    false,
  );
}

// 键盘可以分别翻动外层邮件和隔离正文，Tab 能离开正文，窗口标题栏始终不动。
async function checkReaderScroll(page) {
  const message = page.locator(".reader .message");
  const frame = message.locator("iframe");
  const root = frame.contentFrame().locator("html");
  await root.getByText("滚动样本").last().waitFor();
  assert.equal(await root.locator("[tabindex]").count(), 0);
  const top = await page
    .locator(".top")
    .evaluate((el) => el.getBoundingClientRect().top);
  await message.locator("[data-permission]").last().focus();
  await page.keyboard.press("Tab");
  assert.ok(await frame.evaluate((el) => el === document.activeElement));
  assert.ok(
    await root.evaluate(
      (el) =>
        el.matches(":focus-visible") &&
        getComputedStyle(el, "::after").position === "fixed",
    ),
  );
  await page.keyboard.press("PageDown");
  await expect
    .poll(() => root.evaluate((el) => el.scrollTop))
    .toBeGreaterThan(0);
  await page.keyboard.press("Tab");
  assert.ok(await frame.evaluate((el) => el !== document.activeElement));
  await message.focus();
  await message.evaluate((el) => (el.scrollTop = 0));
  await page.keyboard.press("PageDown");
  await page.waitForFunction(
    () => document.querySelector(".reader .message").scrollTop > 0,
  );
  assert.equal(
    await page.locator(".top").evaluate((el) => el.getBoundingClientRect().top),
    top,
  );
}
