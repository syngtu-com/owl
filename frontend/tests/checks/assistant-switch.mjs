// 空历史搜索框有焦点时，工具箱的图标、文字、留白都可单击。@author Andersen
import assert from "node:assert/strict";

export async function checkAssistantSwitch(page) {
  const tab = (id) => page.locator(".ai-tabs [data-panel=" + id + "]");
  const tools = tab("tools");
  const history = tab("history");
  const openHistory = async () => {
    await history.click();
    await page.locator(".assistant input[type=search]:focus").waitFor();
    assert.equal(await page.locator(".assistant .history-item").count(), 0);
  };
  // 挂起查询，验证面板一显示就能输入，结果到达时也不会把焦点从别处抢走。
  await page.evaluate(() => {
    window.historyGate = new Promise(
      (resolve) => (window.releaseHistory = resolve),
    );
  });
  await openHistory();
  await tools.focus();
  await page.evaluate(() => {
    window.releaseHistory();
    delete window.historyGate;
    delete window.releaseHistory;
  });
  await page.locator(".assistant .history-item").first().waitFor();
  assert.ok(await tools.evaluate((el) => document.activeElement === el));
  await tab("chat").click();
  await page.evaluate(() => (window.emptyHistory = true));
  await tools.evaluate((el) => {
    el.dataset.count = 0;
    el.addEventListener("click", () => el.dataset.count++);
  });
  for (const part of ["icon", "text", "edge"]) {
    await openHistory();
    const box = await (
      part === "icon" ? tools.locator("svg") : tools
    ).boundingBox();
    await page.mouse.click(
      box.x + (part === "edge" ? box.width - 4 : box.width / 2),
      box.y + box.height / 2,
    );
    await page.locator(".toolbox").waitFor({ timeout: 2000 });
    assert.equal(await tools.getAttribute("aria-pressed"), "true");
  }
  await openHistory();
  await tools.hover();
  await page.mouse.down();
  assert.equal(await history.getAttribute("aria-pressed"), "true");
  await history.hover();
  await page.mouse.up();
  assert.equal(await history.getAttribute("aria-pressed"), "true");
  // 拖出后回到原按钮松开，部分引擎仍会派发原生 click。
  await tools.hover();
  await page.mouse.down();
  await history.hover();
  await tools.hover();
  await page.mouse.up();
  assert.equal(await history.getAttribute("aria-pressed"), "true");
  await tools.click({ button: "right" });
  assert.equal(await history.getAttribute("aria-pressed"), "true");
  // 模拟 WebView 完成同一按钮内的按放却未合成 click，及迟到的原生 click。
  await tools.evaluate((el) => {
    for (const type of ["mousedown", "mouseup"])
      el.dispatchEvent(
        new MouseEvent(type, { button: 0, bubbles: true, cancelable: true }),
      );
  });
  await page.locator(".toolbox").waitFor({ timeout: 2000 });
  await tools.evaluate((el) =>
    el.dispatchEvent(
      new MouseEvent("click", { detail: 1, bubbles: true, cancelable: true }),
    ),
  );
  assert.equal(await tools.getAttribute("data-count"), "4");
  await openHistory();
  // 方向键只移动焦点，长按回车只确认一次。
  await history.press("ArrowRight");
  await page.locator(".ai-tabs [data-panel=tools]:focus").waitFor();
  assert.equal(await history.getAttribute("aria-pressed"), "true");
  await page.keyboard.down("Enter");
  await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  await page.locator(".toolbox").waitFor({ timeout: 2000 });
  assert.equal(await tools.getAttribute("data-count"), "5");
  // 触控板轻点可完成指针按放，但兼容鼠标事件可能不完整。
  await openHistory();
  const chat = tab("chat");
  const tap = (target, types) =>
    target.evaluate((el, sequence) => {
      const box = el.getBoundingClientRect();
      for (const type of sequence) {
        const EventType = type.startsWith("pointer")
          ? PointerEvent
          : MouseEvent;
        el.dispatchEvent(
          new EventType(type, {
            pointerId: 7,
            pointerType: "mouse",
            isPrimary: true,
            clientX: box.left + box.width / 2,
            clientY: box.top + box.height / 2,
            button: 0,
            detail: 1,
            bubbles: true,
            cancelable: true,
          }),
        );
      }
    }, types);
  await tap(chat, ["pointerdown", "mousedown", "pointerup"]);
  await page.locator(".ai-tabs [data-panel=chat][aria-pressed=true]").waitFor();
  await openHistory();
  // 按下后切换窗口，再回到同一位置松开不能补发点击。
  await tap(tools, ["pointerdown", "mousedown"]);
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  await tap(tools, ["pointerup", "mouseup", "click"]);
  assert.equal(await history.getAttribute("aria-pressed"), "true");
  await tap(tools, ["pointerdown", "pointercancel", "pointerup", "click"]);
  await tap(chat, ["pointerdown"]);
  await tap(tools, ["pointerup"]);
  await page.evaluate(() => new Promise(requestAnimationFrame));
  assert.equal(await history.getAttribute("aria-pressed"), "true");
  await tap(tools, ["pointerdown", "pointerup"]);
  await page.locator(".toolbox").waitFor({ timeout: 2000 });
  await tap(tools, ["mouseup", "click"]);
  assert.equal(await tools.getAttribute("data-count"), "6");
  // 系统接管轻点后关闭下拉，保留原值和焦点。
  const model = page.locator("[data-assistant-model]");
  const original = await model.inputValue();
  await tap(model, ["pointerdown"]);
  await page.locator("#owl-choices").waitFor();
  await tap(model, ["pointercancel"]);
  await page.locator("#owl-choices").waitFor({ state: "detached" });
  assert.equal(await model.inputValue(), original);
  assert.ok(await model.evaluate((el) => document.activeElement === el));
  // 打开菜单的回车不能顺带执行第一项，Esc 还原触发按钮焦点。
  const sort = page.locator("[data-mail-sort]");
  await sort.focus();
  await page.keyboard.down("Enter");
  await page.locator(".action-menu [data-sort-option]:focus").waitFor();
  await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  assert.equal(await sort.getAttribute("aria-expanded"), "true");
  await page.keyboard.press("Escape");
  await page.locator("[data-mail-sort]:focus").waitFor();
  await page.evaluate(() => (window.emptyHistory = false));
  await tab("chat").click();
}
