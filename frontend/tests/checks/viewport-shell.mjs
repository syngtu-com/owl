// 小窗口和高缩放使用同一套 CSS 视口。仅检查离线宿主，不打开真实邮箱。@author Andersen
import assert from "node:assert/strict";

// 用临时占位模拟长结果，避免向模拟宿主写入数据或改变筛选条件。
async function checkPinned(page, filter, list) {
  await page.locator(filter).waitFor();
  const result = await page
    .locator(list)
    .first()
    .evaluate((el, selector) => {
      const header = document.querySelector(selector);
      const space = document.createElement("div");
      space.style.cssText = "height:1200px;flex:none";
      el.append(space);
      const top = header.getBoundingClientRect().top;
      const before = el.scrollTop;
      el.scrollTop = 400;
      const data = {
        moved: el.scrollTop > 0,
        pinned: header.getBoundingClientRect().top === top,
        independent: !el.contains(header),
        height: el.clientHeight,
      };
      el.scrollTop = before;
      space.remove();
      return data;
    }, filter);
  assert.ok(
    result.pinned && result.independent && result.moved && result.height >= 70,
    filter + JSON.stringify(result),
  );
}
export async function checkViewportShell(page) {
  const original = page.viewportSize();
  const frame = async (width, height) => {
    await page.setViewportSize({ width, height });
    await page.evaluate(
      () =>
        new Promise((done) =>
          requestAnimationFrame(() => requestAnimationFrame(done)),
        ),
    );
  };
  const ai = page.locator(".top .icon-button:has(.lucide-sparkles)");
  const check = async () => {
    const errors = await page.evaluate(() => {
      const area = document.querySelector(".work-area").getBoundingClientRect();
      const problems = [];
      for (const s of [
        ".work-area>.list",
        ".work-area>.sidebar",
        ".work-area>.assistant",
        ".assistant form.ask-form",
        ".mailbox-switch .account",
        ".matrix",
        ".work-area>.center",
      ]) {
        const node = document.querySelector(s);
        if (!node) continue;
        const box = node.getBoundingClientRect();
        if (
          box.top < area.top - 1 ||
          box.bottom > area.bottom + 1 ||
          box.right > area.right + 1 ||
          box.height < 1
        )
          problems.push(s);
      }
      for (const s of [
        ".top .search",
        ".top > button",
        ".top summary",
        ".caption button",
        ".assistant .ask-form input",
        ".assistant .ask-form button",
        ".assistant-head button",
        ".mailbox-switch .account",
      ]) {
        for (const el of document.querySelectorAll(s)) {
          const b = el.getBoundingClientRect();
          if (
            !el.contains(
              document.elementFromPoint(
                b.left + b.width / 2,
                b.top + b.height / 2,
              ),
            )
          )
            problems.push(s);
        }
      }
      return problems;
    });
    assert.deepEqual(errors, [], JSON.stringify(page.viewportSize()));
  };
  await frame(800, 500);
  await check();
  const list = page.locator(".list>.scroll");
  assert.ok(
    await list.evaluate((el) => el.scrollHeight > el.clientHeight * 10),
  );
  await ai.click();
  await page.locator(".assistant .ask-form").waitFor();
  // 高窗口底部 5% 足以覆盖整个提问按钮。暂停在入场首帧，避免等待动画结束后误判可用。
  await frame(1380, 880);
  await page.locator(".assistant").evaluate((el) => {
    el.style.animationName = "none";
    void el.offsetWidth;
    el.style.animationPlayState = "paused";
    el.style.removeProperty("animation-name");
  });
  await check();
  await page.locator(".assistant").evaluate((el) => {
    el.style.removeProperty("animation-play-state");
  });
  for (const [width, height] of [
    [1035, 587],
    [882, 490],
    [768, 420],
    [800, 500],
  ]) {
    await frame(width, height);
    await check();
  }
  await page.locator(".assistant [data-panel=history]").click();
  await page.locator(".history-item").first().waitFor();
  await checkPinned(page, ".search-history", ".history-list");
  await page.locator(".assistant [data-panel=chat]").click();
  const text = page.locator(".assistant .ask-form input");
  await text.fill("临时输入");
  await frame(800, 650);
  await check();
  await frame(1067, 667);
  await page.locator("[data-settings-button]").click();
  await page.locator(".settings-frame").waitFor();
  await check();
  assert.ok(
    await page
      .locator(".work-area>.assistant")
      .evaluate(
        (el) =>
          el.scrollWidth <= el.clientWidth + 1 && !el.closest(".bottom-dock"),
      ),
  );
  await page.locator(".assistant [data-panel=guide]").click();
  await page.locator(".guide-title").first().waitFor();
  assert.ok(
    await page
      .locator(".guide-body")
      .evaluate(
        (el) =>
          el.clientWidth + 1 >= el.scrollWidth &&
          Array.from(el.querySelectorAll(".guide-title svg")).every(
            (icon) =>
              icon.getBoundingClientRect().right <=
              icon.closest(".guide-entry").getBoundingClientRect().right,
          ),
      ),
  );
  await page.locator(".assistant [data-panel=chat]").click();
  await page.locator(".settings-frame > .tools button").click();
  await list.waitFor();
  await frame(1121, 500);
  await check();
  assert.equal(await text.inputValue(), "临时输入");
  await text.fill("");
  await frame(800, 500);
  await page.locator(".show-matrix").click();
  await page.locator(".bucket[data-q=Q2] .entry").waitFor();
  await check();
  assert.equal(await page.locator(".bucket").count(), 4);
  await page.locator(".planner .tools button").first().click();
  await list.waitFor();
  await page.locator("[data-folder=Tasks]").click();
  await checkPinned(page, ".planner .filters", ".planner .bucket .scroll");
  await page.locator("[data-folder=Security]").click();
  await checkPinned(page, ".security-center .review-tabs", ".security-results");
  await page.locator("[data-folder=Reports]").click();
  await checkPinned(page, ".reports .report-filters", ".reports > .scroll");
  await page.locator("[data-folder=Inbox]").click();
  await list.waitFor();
  await ai.click();
  await page.locator(".work-area>.assistant").waitFor({ state: "hidden" });
  await frame(original.width, original.height);
  await page.locator(".list [data-mail-index='0']").focus();
}
