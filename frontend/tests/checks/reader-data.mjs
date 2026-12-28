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
    let attempts = 0;
    host.invoke = async (cmd, request) => {
      // 正文没有内嵌图片。两次同域加载各成功一张，再模拟一次延迟返回。
      if (request?.op === "images" && request.input.domain === "") return {};
      const response = await invoke(cmd, request);
      if (
        request?.op === "images" &&
        request.input.domain === "studio.invalid"
      ) {
        attempts++;
        if (attempts === 4) {
          host.invoke = invoke;
          await new Promise((resolve) => (window.finishRetry = resolve));
        }
        return { [attempts % 2 ? 1 : 2]: response[0] };
      }
      if (request?.op !== "read") return response;
      return {
        ...response,
        sources: response.sources.map((src) =>
          src.host === "studio.invalid" ? { ...src, count: 2 } : src,
        ),
        // 长信保留原来的模拟样式和图片，邮件自带的焦点顺序必须丢弃。
        html:
          response.html +
          '<img src="1.png"><img src="2.png">' +
          '<p tabindex="1">滚动样本</p>'.repeat(80),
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
  // 部分成功时保留已显示图片。重试补齐槽位后隐藏要清空整组。
  const load = source.getByRole("button", { name: "加载图片" });
  const retry = source.getByRole("button", { name: "重试" });
  const hide = source.getByRole("button", { name: "隐藏图片" });
  const displayed = page.frameLocator(".reader iframe").locator("img[src]");
  await load.click();
  await source.getByText("已加载 1/2 张，其余加载失败").waitFor();
  await expect(displayed).toHaveCount(1);
  await retry.click();
  await source.getByText("已加载", { exact: true }).waitFor();
  await expect(displayed).toHaveCount(2);
  await expect(retry).toHaveCount(0);
  await hide.click();
  await expect(displayed).toHaveCount(0);
  // 用户在重试中隐藏该来源，迟到的响应不能让图片重新出现。
  await load.click();
  await retry.click();
  await page.waitForFunction(() => !!window.finishRetry);
  await hide.click();
  await page.evaluate(() => window.finishRetry());
  await expect(load).toBeEnabled();
  await expect(displayed).toHaveCount(0);
  assert.deepEqual(
    await page.evaluate(() =>
      window.operations
        .filter((v) => v.op === "images" && v.input.domain === "studio.invalid")
        .map((v) => v.input.automatic),
    ),
    [false, false, false, false],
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

// 覆盖真实宿主的小写分析类型、摘要优先、切换目标语言和禁止持久化的临时结果。
export async function checkReaderTranslations(page, capture) {
  const reader = page.locator(".reader");
  const button = (name) => reader.getByRole("button", { name, exact: true });
  const asks = () =>
    page.evaluate(() =>
      window.operations
        .filter((v) => v.op === "ask" && v.input.reader)
        .map((v) => v.input),
    );
  await button("译成简体中文").click();
  await reader.getByText("本机译文", { exact: true }).waitFor();
  assert.equal(await page.locator(".assistant").count(), 0);
  const [first] = await asks();
  assert.deepEqual(first.mail, { owner: "qa", id: "0" });
  assert.equal(first.target, "zh-Hans");
  assert.equal(first.session, undefined);
  await button("总结邮件").click();
  await reader.getByText("本机摘要", { exact: true }).waitFor();
  await button("双语对照").click();
  await reader.getByText("对照段落", { exact: true }).waitFor();
  await button("查看摘要").click();
  await button("查看译文").click();
  assert.equal((await asks()).length, 2);
  const choose = async (name) => {
    await button("选择译文语言").click();
    assert.equal(await page.getByRole("menuitemradio").count(), 7);
    await page.getByRole("menuitemradio", { name }).click();
  };
  await choose("日本語");
  await expect(reader.locator(".versions select option:checked")).toContainText(
    "日本語",
  );
  await choose("简体中文");
  await expect(reader.locator(".versions select option:checked")).toContainText(
    "简体中文",
  );
  assert.equal((await asks()).length, 3);
  await button("重新翻译").click();
  await expect.poll(async () => (await asks()).length).toBe(4);
  assert.equal((await asks()).at(-1).target, "zh-Hans");
  // 模拟未授权存档，核对临时摘要与两种译文在同一次阅读中可共存。
  await page.evaluate(() => {
    const host = window.__TAURI_INTERNALS__;
    const invoke = host.invoke;
    window.restoreReaderHost = () => {
      host.invoke = invoke;
      delete window.restoreReaderHost;
    };
    host.invoke = async (cmd, request) => {
      const result = await invoke(cmd, request);
      if (request?.op === "config" && request.input.page === "analysis")
        return { ...result, source: "qa-mail" };
      if (request?.op !== "ask" || !request.input.reader) return result;
      if (request.input.target === "de")
        await new Promise((done) => (window.finishGerman = done));
      const item = result.temporary ?? window.readerVersions.shift();
      return { temporary: { ...item, temporary: true, source: "qa-mail" } };
    };
  });
  // 更改图片规则会重新读取排版，不能丢弃同一封原信正在生成的临时译文。
  await button("原文").click();
  await choose("Deutsch");
  await page.waitForFunction(() => !!window.finishGerman);
  const expand = reader.locator("[data-sources]");
  if ((await expand.getAttribute("aria-expanded")) === "false")
    await expand.click();
  const domain = reader.locator('[data-source="studio.invalid"]');
  await domain.locator("[data-permission]").click();
  await page.getByRole("menuitem", { name: "阻止此邮件的此类内容" }).click();
  const reads = () =>
    page.evaluate(
      () => window.operations.filter((v) => v.op === "read").length,
    );
  const before = await reads();
  await domain.getByText("保存规则", { exact: true }).click();
  await expect.poll(reads).toBeGreaterThan(before);
  await page.evaluate(() => window.finishGerman());
  await reader.getByText(/仅本次查看/).waitFor();
  await button("双语对照").click();
  await reader.getByText("对照段落", { exact: true }).waitFor();
  await capture("reader-translations");
  await button("查看摘要").click();
  await button("重新总结").click();
  const selected = reader.locator(".versions select option:checked");
  await expect(selected).toContainText("AI 摘要");
  await reader.getByText(/仅本次查看/).waitFor();
  await choose("Français");
  await expect(selected).toContainText("Français");
  await choose("Deutsch");
  await expect(selected).toContainText("Deutsch");
  await button("查看摘要").click();
  await expect(selected).toContainText("AI 摘要");
  await reader.getByText(/仅本次查看/).waitFor();
  await button("双语对照").click();
  await expect(selected).toContainText("Deutsch");
  await reader.getByText("对照段落", { exact: true }).waitFor();
  assert.equal((await asks()).length, 7);
  await page.evaluate(() => window.restoreReaderHost());
  await button("原文").click();
}
