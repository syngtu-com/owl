// 核对只移动焦点的操作，确保不会借键盘导航打开邮件或触发模型。@author Andersen
import assert from "node:assert/strict";

async function menuRoundTrip(page, trigger, key = "Shift+F10") {
  await trigger.focus();
  await page.keyboard.press(key);
  const menu = page.locator(".action-menu[role=menu]");
  await menu.locator("button:focus").waitFor();
  // 模拟滚动位置已更新、原生事件下一帧才送达。
  await trigger.evaluate((el) =>
    el.parentElement.dispatchEvent(new Event("scroll")),
  );
  await page.keyboard.press("End");
  assert.ok(
    await menu
      .locator("button:enabled")
      .last()
      .evaluate((el) => el === document.activeElement),
  );
  await page.keyboard.press("Escape");
  await menu.waitFor({ state: "detached" });
  assert.ok(await trigger.evaluate((el) => el === document.activeElement));
}

export async function checkMailNavigation(page) {
  const row = (i) => page.locator('.list [data-mail-index="' + i + '"]');
  const focusAt = (i) =>
    page.locator('.list [data-mail-index="' + i + '"]:focus').waitFor();
  const picker = page.locator(".mailbox-switch .account");
  await picker.press("ArrowDown");
  await page.locator(".mailbox-switch .popover button:focus").waitFor();
  await page.keyboard.press("End");
  assert.ok(
    await page
      .locator(".mailbox-switch .popover button")
      .last()
      .evaluate((el) => el === document.activeElement),
  );
  await page.keyboard.press("Escape");
  assert.equal(await picker.getAttribute("aria-expanded"), "false");
  assert.ok(await picker.evaluate((el) => el === document.activeElement));
  await row(0).focus();
  await page.keyboard.press("PageDown");
  await page.waitForFunction(
    () => Number(document.activeElement?.dataset?.mailIndex) > 0,
  );
  await page.keyboard.press("PageUp");
  await focusAt(0);
  await page.keyboard.press("End");
  await focusAt(9999);
  assert.ok((await page.locator(".list .row").count()) < 32);
  await page.keyboard.press("ArrowUp");
  await focusAt(9998);
  await page.keyboard.press("Home");
  await focusAt(0);
  await menuRoundTrip(page, row(0));
  assert.equal(await page.locator(".reader iframe").count(), 0);
  await checkAssistantRestore(page, row);
}

// 挂起离线宿主的旧会话读取，让用户切页、输入或收到新回复后再释放，不依赖延时。
async function checkAssistantRestore(page, row) {
  const size = page.viewportSize();
  await page.setViewportSize({ width: 1320, height: 820 });
  await page.evaluate(() => {
    const host = window.__TAURI_INTERNALS__;
    const invoke = host.invoke;
    let delay = false;
    window.restoreAssistantHost = () => {
      host.invoke = invoke;
      window.releaseTurns?.();
      delete window.releaseTurns;
      delete window.restoreAssistantHost;
    };
    host.invoke = async (cmd, request) => {
      const { op, input } = request;
      // 此处只看对话导航，不加载图片或真的提交问题。
      if (op === "ask") return { session: "fresh", answer: "新问题的回答" };
      const data = await invoke(cmd, request);
      if (op === "read")
        return { ...data, sources: [], domains: [], approved: [] };
      if (op === "config" && input.page === "turns") {
        if (delay) await new Promise((done) => (window.releaseTurns = done));
        delay = true;
      }
      return data;
    };
  });
  const panel = (id) => page.locator(".assistant [data-panel=" + id + "]");
  const active = async (id) =>
    assert.equal(await panel(id).getAttribute("aria-pressed"), "true");
  const back = async () => {
    await row(0).click();
    await page.waitForFunction(() => !!window.releaseTurns);
  };
  const release = () =>
    page.evaluate(async () => {
      window.releaseTurns();
      delete window.releaseTurns;
      await new Promise((done) =>
        requestAnimationFrame(() => requestAnimationFrame(done)),
      );
    });
  try {
    await row(0).click();
    await page.locator(".top > button .lucide-sparkles").click();
    await page.locator(".assistant .attach-action").click();
    const input = page.locator(".chat-picker input[type=search]");
    await input.fill("测试邮件 1");
    await page
      .locator(".chat-picker .pick-mail")
      .filter({ hasText: "测试邮件 1" })
      .waitFor();
    await input.press("ArrowDown");
    await page.locator(".chat-picker .pick-mail:focus").waitFor();
    await page.keyboard.press("ArrowUp");
    assert.ok(await input.evaluate((el) => el === document.activeElement));
    await page.keyboard.press("Escape");
    assert.equal(await input.inputValue(), "");
    await page.keyboard.press("Escape");
    await page.locator(".assistant .attach-action:focus").waitFor();
    await panel("history").click();
    await page.getByTitle("本地归档").click();
    const reply = page.getByText("归档回答", { exact: true });
    await reply.waitFor();
    const question = page.locator(".assistant .ask-form input");
    await question.fill("邮件零的草稿");
    await row(1).click();
    await back();
    await panel("history").click();
    const search = page.locator(".assistant .search-history input");
    await search.fill("归档");
    await release();
    await active("history");
    await row(1).click();
    await active("history");
    assert.equal(await search.inputValue(), "归档");
    await back();
    await panel("tools").click();
    await release();
    await active("tools");
    await panel("chat").click();
    await reply.waitFor();
    assert.equal(await question.inputValue(), "邮件零的草稿");
    await panel("tools").click();
    await row(1).click();
    await active("tools");
    await back();
    await panel("chat").click();
    await question.fill("新问题");
    await question.press("Enter");
    const answer = page.getByText("新问题的回答", { exact: true });
    await answer.waitFor();
    await release();
    assert.ok(await answer.isVisible());
    assert.equal(await reply.count(), 0);
    await page.locator(".assistant .tools button").last().click();
    await page.locator("[data-folder=Sent]").click();
    await page.locator("[data-folder=Inbox]").click();
  } finally {
    await page.evaluate(() => window.restoreAssistantHost());
    await page.setViewportSize(size);
  }
}

export async function checkMatrixNavigation(page) {
  const bucket = page.locator(".bucket[data-q=Q2]");
  await menuRoundTrip(page, bucket.locator(".entry-main"));
  await menuRoundTrip(
    page,
    bucket.getByRole("button", { name: "更多邮件操作", exact: true }),
    "ArrowDown",
  );
  await bucket.getByTitle("转为待办").click();
  const dialog = page.locator(".task-dialog");
  const q2 = dialog.locator("[data-q=Q2]");
  await q2.press("ArrowDown");
  await dialog.locator("[data-q=Q4]:focus").waitFor();
  assert.equal(await q2.getAttribute("aria-pressed"), "true");
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
}

export async function checkHistoryNavigation(page) {
  const search = page.locator(".assistant .search-history input");
  const entry = page.locator(".assistant .history-item > button.grow").first();
  await entry.waitFor();
  await search.fill("本地归档");
  await search.press("ArrowDown");
  assert.ok(await entry.evaluate((el) => el === document.activeElement));
  await menuRoundTrip(page, entry);
  await page.keyboard.press("ArrowUp");
  assert.ok(await search.evaluate((el) => el === document.activeElement));
  await page.keyboard.press("Escape");
  assert.equal(await search.inputValue(), "");
  await search.focus();
}
