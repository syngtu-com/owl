// 只在 window.mjs 的隔离宿主中运行，不确认删除或外发。@author Andersen
import assert from "node:assert/strict";

export async function checkPopulated(page, capture) {
  const nav = (id) => page.locator("[data-section=" + id + "]");
  const tab = (id) => page.locator("button[data-subpage=" + id + "]");
  await nav("ai").click();
  await tab("ai").click();
  // 方向键只浏览，不写配置、离开编辑器或发起确认。
  await nav("ai").focus();
  await page.keyboard.press("ArrowUp");
  assert.ok(
    await nav("accounts").evaluate((el) => document.activeElement === el),
  );
  assert.equal(await nav("ai").getAttribute("aria-current"), "page");
  await tab("ai").focus();
  await page.keyboard.press("End");
  assert.ok(await tab("calls").evaluate((el) => document.activeElement === el));
  assert.equal(await tab("ai").getAttribute("aria-pressed"), "true");
  await page.keyboard.press("Home");
  assert.ok(await tab("ai").evaluate((el) => document.activeElement === el));
  // 撤销代理不能触发真实连接操作，也不能遗留未保存状态。
  await nav("proxy").click();
  const activeMode = page.locator("[data-proxy-mode][aria-pressed=true]");
  const previous = await activeMode.getAttribute("data-proxy-mode");
  const writes = () =>
    page.evaluate(
      () =>
        window.operations.filter(
          (r) =>
            r.op === "account" &&
            ["network", "testRoute"].includes(r.input?.action),
        ).length,
    );
  const beforeReset = await writes();
  await page
    .locator(
      previous === "Vpn" ? "[data-proxy-mode=System]" : "[data-proxy-mode=Vpn]",
    )
    .click();
  await page.locator("[data-proxy-reset]").click();
  assert.equal(await activeMode.getAttribute("data-proxy-mode"), previous);
  assert.equal(await page.locator("[data-proxy-reset]").count(), 0);
  assert.equal(await writes(), beforeReset);
  await nav("ai").click();
  const nodes = page.locator(".key-row");
  await nodes.nth(1).waitFor();
  const actions = await nodes
    .locator(".key-actions")
    .evaluateAll((items) =>
      items.map((item) => item.getBoundingClientRect().left),
    );
  assert.ok(Math.max(...actions) - Math.min(...actions) < 1);
  const remove = page.locator("[data-remove-key]");
  await remove.first().click();
  const row = page.locator(".key-deletion");
  assert.match(await row.innerText(), /停用 AI/);
  await remove.last().click();
  assert.equal(await row.count(), 1);
  assert.match(await row.innerText(), /不影响其他配置/);
  await capture("key-keep");
  await page.locator("[data-keep-key]").click();
  assert.equal(await row.count(), 0);
  assert.equal(
    await page.evaluate(() =>
      window.operations.some((r) => r.input?.action === "removeModel"),
    ),
    false,
  );

  const discards = () =>
    page.evaluate(
      () => window.operations.filter((r) => r.op === "discardRules").length,
    );
  const before = await discards();
  await nodes.last().locator("[title=编辑密钥]").click();
  await page.locator(".model-editor input").first().fill("未保存的名称");
  await tab("usage").click();
  await page.locator("[data-total-tokens]").waitFor();
  assert.equal(await discards(), before + 1);
  await page.locator("[data-limit]").nth(1).fill("300");
  assert.equal(await page.locator(".limit-row .threshold").count(), 1);
  await page.locator("[data-budget-undo]").click();
  assert.equal(await page.locator(".limit-row .threshold").count(), 0);
  await tab("calls").click();
  const query = page.locator(".activity input");
  await query.fill("DEEPSEEK");
  assert.equal(await page.locator(".call-history .ruled-title").count(), 1);
  await query.fill("qa-run-1");
  const trace = page.locator(".trace");
  const details = await trace.innerText();
  assert.match(details, /启动翻译时正在同步/);
  assert.match(details, /本机处理 513 ms · 复用 2 段固定译文/);
  assert.match(details, /496 ms/);
  assert.match(details, /125 μs/);
  await query.fill("等待网络客户端");
  assert.match(await trace.innerText(), /同步状态未知 · 等待网络客户端/);
  assert.doesNotMatch(await trace.innerText(), /排队 0 ms/);
  await query.press("Escape");
  assert.equal(await query.inputValue(), "");
  assert.equal(await page.locator(".call-history .ruled-title").count(), 2);
  await query.fill("qa-run-1");
  await page.locator("[data-reset-filters]").click();
  assert.equal(await page.locator(".call-history .ruled-title").count(), 2);

  await nav("permissions").click();
  await tab("permissions").click();
  const source = page.locator(".control select[aria-label=来源]");
  await source.selectOption("incoming");
  const choice = page.locator(".permission-card select").first();
  await choice.locator('option[value=""]').waitFor({ state: "attached" });
  assert.equal(await choice.locator("option[value=allow]").count(), 0);
  await choice.selectOption("ask");
  assert.ok(await source.isDisabled());
  assert.equal(await choice.getAttribute("data-level"), "deny");
  await page.locator("[data-discard-decisions]").click();
  assert.equal(await choice.inputValue(), "");
  await tab("privacy").click();
  const hide = page.locator("[data-hide-field=subject]");
  await hide.click();
  assert.match(
    await page.locator("[data-privacy-preview]").innerText(),
    /主题/,
  );
  await hide.click();
  assert.equal(await hide.getAttribute("aria-pressed"), "false");
  assert.match(await page.locator("[data-privacy-preview]").innerText(), /无/);
  await nav("activity").click();
  const mixed = page.locator(".activity .activity-row");
  await mixed.nth(6).waitFor();
  assert.deepEqual(
    await mixed.evaluateAll((rows) =>
      rows.map((r) => r.closest("details").dataset.activity).slice(0, 4),
    ),
    ["runs", "audit", "calls", "logs"],
  );
  assert.equal(await mixed.locator(".activity-icon").count(), 8);
  const errorRow = page.locator(
    '[data-activity="logs"][data-tone="error"] .activity-row',
  );
  const warningRow = page.locator(
    '[data-activity="logs"][data-tone="star"] .activity-row',
  );
  const tone = (row) =>
    row.locator(".activity-kind").evaluate((n) => getComputedStyle(n).color);
  assert.notEqual(await tone(errorRow), await tone(warningRow));
  assert.match(
    await errorRow.innerText(),
    /SYNC-01.*邮箱 #2[\s\S]*Owl 2.0.0[\s\S]*检查收信地址/,
  );
  assert.ok(
    await errorRow
      .locator(".activity-detail")
      .evaluate(
        (n) => n.offsetHeight > parseFloat(getComputedStyle(n).lineHeight) * 2,
      ),
  );
  assert.doesNotMatch(await mixed.first().innerText(), /仅展开时显示/);
  await capture("activity-mixed");
  await query.fill("qa-flow-0001");
  assert.equal(await mixed.count(), 1);
  await tab("runs").click();
  await page.locator('[data-activity="runs"][data-tone="success"]').waitFor();
  assert.equal(await query.inputValue(), "qa-flow-0001");
  await page.locator("[data-reset-filters]").click();
  await tab("logs").click();
  const logs = page.locator(".activity details");
  await page.locator("[data-log-level=warning]").click();
  assert.equal(await logs.count(), 1);
  assert.match(await logs.innerText(), /历史日志/);
  await page.locator("[data-log-level=error]").click();
  assert.equal(await logs.count(), 0);
  assert.ok(await page.locator(".activity button.outline").isDisabled());
  await page.locator("[data-reset-filters]").click();
  await logs.first().locator("summary").click();
  await logs.last().locator("summary").click();
  assert.equal(await page.locator(".activity details[open]").count(), 1);
  assert.match(
    await logs.last().innerText(),
    /RUNTIME-02[\s\S]*请检查邮箱和网络/,
  );
  await capture("runtime-levels");
  await nav("accounts").click();
  await checkLongSettings(page);
}

// 使用离线宿主临时返回长列表，点击刷新入口也只重新拉取模拟对象。
async function checkLongSettings(page) {
  const size = page.viewportSize();
  await page.evaluate(() => {
    const host = window.__TAURI_INTERNALS__;
    const invoke = host.invoke;
    let many = false;
    window.restoreSettingsHost = () => {
      host.invoke = invoke;
      delete window.restoreSettingsHost;
    };
    host.invoke = async (cmd, request) => {
      const { op, input } = request;
      if (op === "account" && input.action === "toggle") {
        many = !many;
        return "";
      }
      const result = await invoke(cmd, request);
      if (op === "initial" && many)
        return {
          ...result,
          accounts: Array.from({ length: 26 }, (_, index) => ({
            ...result.accounts[0],
            index,
            key: "local-" + index,
            email: "local-" + index + "@example.invalid",
          })),
        };
      if (op === "config" && input.page === "ai")
        return {
          ...result,
          keys: Array.from({ length: 26 }, (_, index) => ({
            ...result.keys[0],
            id: "qa-" + index,
            name: "测试连接-" + index,
          })),
        };
      if (op === "config" && input.page === "approvals")
        return Array.from({ length: 26 }, (_, index) => ({
          label: "审批",
          target: "第" + index + "周",
          requested: "仅本次",
          group: "same",
          account: "local@example.invalid",
          run: "run-" + index,
          origin: "周报",
          id: "ticket-" + index,
        }));
      return result;
    };
  });
  // 每次滚动结果到底部，检查操作区仍在同一位置、可见且可点击。
  const scrollResults = async (list, control) => {
    const top = (await control.boundingBox()).y;
    const moved = await list.evaluate((el) => {
      el.scrollTop = el.scrollHeight;
      return el.scrollTop;
    });
    assert.ok(moved > 0, String(list));
    assert.equal((await control.boundingBox()).y, top);
    assert.ok(
      await control.evaluate((el) => {
        const r = el.getBoundingClientRect();
        return el.contains(
          document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2),
        );
      }),
    );
  };
  // 合成期间按 Esc 交给输入法，完成之后才允许清空筛选或关闭目录。
  const composing = async (input, text) => {
    await input.fill(text);
    await input.dispatchEvent("keydown", { key: "Escape", isComposing: true });
    assert.equal(await input.inputValue(), text);
    assert.ok(await input.evaluate((el) => el === document.activeElement));
    await input.press("Escape");
  };
  try {
    await page.setViewportSize({ width: 1000, height: 600 });
    const toggles = page.locator("[data-account-toggle]");
    await toggles.first().click();
    const accounts = page.locator(".account-list");
    const address = page.locator(".account-search input");
    await address.waitFor();
    await scrollResults(accounts, address);
    const last = accounts.locator("[data-account-menu]").last();
    await last.locator("summary").click();
    // 验证最下方菜单超出滚动容器的部分没有被裁剪。
    await page.waitForFunction(() => {
      const box = document.querySelector(
        "[data-account-menu][open] .account-options",
      );
      if (!box || box.style.position !== "fixed") return false;
      return Array.from(box.querySelectorAll("button")).every((button) => {
        const r = button.getBoundingClientRect();
        return button.contains(
          document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2),
        );
      });
    });
    await page.keyboard.press("Escape");
    await composing(address, "local-25");
    assert.equal(await address.inputValue(), "");
    await toggles.first().click();
    await address.waitFor({ state: "detached" });
    await page.locator("[data-section=ai]").click();
    const keyFilter = page.locator(".key-filter input");
    await keyFilter.waitFor();
    await scrollResults(page.locator(".key-rows"), keyFilter);
    await composing(keyFilter, "测试连接-25");
    assert.equal(await keyFilter.inputValue(), "");
    await page.locator(".key-actions [title=编辑密钥]").first().click();
    await page.locator("[data-catalog]").click();
    const modelFilter = page.locator(".model-catalog input");
    await modelFilter.waitFor();
    await scrollResults(page.locator(".model-results"), modelFilter);
    await composing(modelFilter, "qa-model-10");
    await modelFilter.waitFor({ state: "detached" });
    assert.ok(
      await page
        .locator(".model-editor label input")
        .last()
        .evaluate((el) => el === document.activeElement),
    );
    await page.locator("[data-section=permissions]").click();
    await page.locator("button[data-subpage=approvals]").click();
    await page.locator(".ticket input").first().check();
    const clear = page.locator(".approval-batch button").first();
    await scrollResults(page.locator(".approval-results"), clear);
    await clear.click();
    assert.equal(await page.locator(".ticket input:checked").count(), 0);
  } finally {
    await page.evaluate(() => window.restoreSettingsHost());
    await page.setViewportSize(size);
  }
  await page.locator("[data-section=accounts]").click();
}
