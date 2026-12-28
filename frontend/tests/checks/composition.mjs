// 在双引擎的隔离宿主中模拟多邮箱和带独立引用的回复。@author Andersen
import assert from "node:assert/strict";
import { checkMailFrame } from "./mail-layout.mjs";

export async function checkComposition(page, capture) {
  await page.evaluate(() => {
    const host = window.__TAURI_INTERNALS__;
    const invoke = host.invoke;
    const keys = ["qa", "studio", "archive"];
    const active = new Set(keys);
    window.restoreMailboxHost = () => {
      window.resumeDraftSave?.();
      delete window.resumeDraftSave;
      delete window.delayDraftSave;
      host.invoke = invoke;
      delete window.restoreMailboxHost;
    };
    host.invoke = async (cmd, request) => {
      const { op, input } = request;
      if (
        op === "account" &&
        ["visible", "all", "select"].includes(input.action)
      ) {
        if (input.action === "all") keys.forEach((k) => active.add(k));
        if (input.action === "select") {
          active.clear();
          active.add(input.key);
        }
        if (input.action === "visible") {
          if (active.has(input.key)) active.delete(input.key);
          else active.add(input.key);
        }
        return;
      }
      if (op === "save" && !input.finish && window.delayDraftSave) {
        delete window.delayDraftSave;
        await new Promise((resolve) => (window.resumeDraftSave = resolve));
      }
      const result = await invoke(cmd, request);
      if (op === "initial") {
        const base = result.accounts[0];
        return {
          ...result,
          all: active.size === keys.length,
          accounts: [...keys, "paused"].map((key, index) => ({
            ...base,
            enabled: index < keys.length,
            key,
            index,
            visible: active.has(key),
            email: index ? key + "@example.invalid" : base.email,
          })),
        };
      }
      if (op === "compose" && input.mode === "reply") {
        return {
          ...result,
          owner: "qa",
          id: "qa-reply",
          to: "editor@example.invalid",
          subject: "Re: 工作周报",
          quote: {
            text: "原信内容 <img src='https://example.invalid/blocked'>",
            images: 1,
            html: '<p><strong>原信排版</strong></p><img src="https://example.invalid/blocked"><a href="https://example.invalid">原链接</a>',
          },
        };
      }
      return result;
    };
  });
  const picker = page.locator(".mailbox-switch");
  const trigger = picker.locator(".account");
  const all = picker
    .locator(".popover > button")
    .filter({ hasText: "全部邮箱" });
  const checks = picker.locator(".mailbox-rows input");
  try {
    await trigger.click();
    await all.click();
    await trigger.getByText("全部邮箱（3）").waitFor();
    await trigger.click();
    await checks.nth(2).click();
    await trigger.getByText("已选邮箱（2）").waitFor();
    assert.match(await trigger.textContent(), /work、studio/);
    assert.equal(await picker.locator("select").count(), 0);
    const tick = await picker.locator(".mailbox-tick").first().boundingBox();
    const box = await checks.first().boundingBox();
    assert.ok(tick.width >= 28 && tick.height >= 28);
    assert.ok(Math.abs(tick.x + tick.width / 2 - box.x - box.width / 2) <= 1);
    await capture("mailbox-subset");
    // 安全中心继承勾选范围，局部筛选不改变主视图。收窄到单个邮箱后不能遗留隐藏筛选。
    assert.equal(await checks.count(), 3);
    await trigger.click();
    await page.locator("[data-folder=Security]").click();
    const filter = page.locator(".security-filters select");
    await filter.waitFor();
    assert.deepEqual(await filter.locator("option").allTextContents(), [
      "已选邮箱（2）",
      "work@example.com",
      "studio@example.invalid",
    ]);
    await filter.click();
    await page.locator("#owl-choices [role=option]").nth(1).waitFor();
    await capture("scope-selected");
    await page.locator("#owl-choices [role=option]").nth(1).click();
    await page.waitForFunction(
      () =>
        window.operations
          .filter((v) => v.op === "security" && v.input.action === "list")
          .at(-1)?.input.owner === "qa",
    );
    await trigger.getByText("已选邮箱（2）").waitFor();
    await trigger.click();
    await checks.nth(1).click();
    await page
      .locator(".scope-address")
      .getByText("work@example.com")
      .waitFor();
    assert.equal(await filter.count(), 0);
    await capture("scope-single");
    await checks.nth(1).click();
    await filter.waitFor();
    assert.equal(await filter.inputValue(), "");
    await page.waitForFunction(
      () =>
        window.operations
          .filter((v) => v.op === "security" && v.input.action === "list")
          .at(-1)?.input.owner === "",
    );
    await trigger.click();
    await page.locator("[data-folder=Inbox]").click();
    await trigger.click();
    await checks.nth(1).click();
    await trigger.getByText("work@example.com").waitFor();
    assert.ok(await checks.first().isChecked());
    assert.ok(await checks.first().isDisabled());
    await picker.locator(".mailbox-rows button").nth(1).click();
    await trigger.getByText("studio@example.invalid").waitFor();
    assert.equal(await picker.locator(".popover").count(), 0);
    await trigger.click();
    await all.click();
    await trigger.getByText("全部邮箱（3）").waitFor();
    await page.locator("[data-folder=Security]").click();
    await filter.click();
    await page
      .locator("#owl-choices [role=option]")
      .first()
      .getByText("全部邮箱（3）")
      .waitFor();
    await capture("scope-all");
    await page.keyboard.press("Escape");
    await page.locator("[data-folder=Inbox]").click();
    await page.locator(".list .row").first().click();
    await page.locator(".reader [title=回复]").click();
    const composer = page.locator(".composer");
    const quote = composer.locator(".original-quote");
    await quote.waitFor();
    const pin = composer.locator(".pin-sender");
    await pin.click();
    assert.equal(await pin.getAttribute("aria-pressed"), "true");
    assert.match(await quote.textContent(), /原信内容 <img/);
    assert.equal(await quote.locator("img").count(), 0);
    await composer.locator(".tiptap").fill("仅修改回复");
    await composer.getByText("预览", { exact: true }).click();
    const layout = composer.locator(".quote-layout");
    await layout.waitFor();
    await checkMailFrame(layout);
    assert.ok(
      await layout.evaluate(
        (el) =>
          el.getBoundingClientRect().top >=
          el.previousElementSibling.getBoundingClientRect().bottom,
      ),
    );
    const frame = composer.frameLocator(".quote-layout");
    await frame.getByText("原信排版").waitFor();
    assert.equal(await frame.locator("script,[href],img[src]").count(), 0);
    assert.equal(
      await frame
        .locator("html")
        .evaluate((el) => getComputedStyle(el).overscrollBehaviorX),
      "none",
    );
    assert.equal(await composer.getByText("移除引用").count(), 0);
    await capture("reply-preview");
    await page.waitForFunction(() =>
      window.operations.some(
        (v) =>
          v.op === "save" &&
          v.input.id === "qa-reply" &&
          v.input.removeQuote === false &&
          v.input.blocks?.[0]?.[0]?.text === "仅修改回复",
      ),
    );
    await composer.getByText("返回编辑", { exact: true }).click();
    await composer.getByText("移除引用").click();
    await quote.waitFor({ state: "detached" });
    await composer.locator("[title=存草稿]").click();
    await composer.waitFor({ state: "detached" });
    const saved = await page.evaluate(() =>
      window.operations.filter(
        (v) => v.input?.id === "qa-reply" && ["save", "send"].includes(v.op),
      ),
    );
    assert.ok(
      saved.every(
        (v) => v.op === "save" && !JSON.stringify(v.input).includes("原信内容"),
      ),
    );
    assert.equal(saved.at(-1).input.removeQuote, true);
    assert.equal(saved.at(-1).input.finish, true);

    // 模拟编辑一封新草稿，检查源码编辑、预览往返和快捷键。整个用例不调用发送。
    await page.locator(".sidebar .primary").click();
    await composer.locator(".tiptap").waitFor();
    assert.equal(await pin.getAttribute("aria-pressed"), "true");
    await pin.click();
    assert.equal(await pin.getAttribute("aria-pressed"), "false");
    await page.locator("#from").click();
    await page.locator("#owl-choices .mail-badge").first().waitFor();
    await capture("sender-options");
    await page.keyboard.press("Escape");
    const mode = composer.getByText("Markdown", { exact: true });
    const editor = composer.locator("textarea[aria-label=Markdown]");
    const rich = composer.locator(".tiptap");
    const richMode = composer.getByText("富文本", { exact: true });
    const preview = composer.locator("header > button[aria-pressed]");
    // 写信正文随窗口伸展，不能重新出现双层固定宽度；格式操作在长信中仍可命中。
    const viewport = page.viewportSize();
    for (const [width, height] of [
      [1366, 880],
      [800, 500],
    ]) {
      await page.setViewportSize({ width, height });
      const paper = await composer.locator(".paper").boundingBox();
      const input = await rich.boundingBox();
      assert.ok(paper.width >= width - 48 && paper.height >= height - 280);
      assert.ok(input.x - paper.x <= 24 && input.y - paper.y <= 20);
      assert.ok(input.width >= paper.width - 48);
      await page.mouse.click(paper.x + 4, paper.y + paper.height - 16);
      await page.waitForFunction(() =>
        document.activeElement.matches(".tiptap"),
      );
    }
    await page.setViewportSize(viewport);
    await rich.fill("写信区域");
    await rich.press("Enter");
    await rich.pressSequentially("Owl");
    const paragraphs = rich.locator("p");
    const first = await paragraphs.nth(0).boundingBox();
    const second = await paragraphs.nth(1).boundingBox();
    assert.ok(second.y - first.y < 30);
    await rich.fill("长信正文".repeat(1500));
    const scroll = composer.locator(".compose-scroll");
    await scroll.evaluate((box) => (box.scrollTop = box.scrollHeight));
    const signature = composer.getByText("签名", { exact: true });
    const position = await scroll.evaluate((box) => box.scrollTop);
    assert.ok(position > 0);
    const point = await signature.boundingBox();
    await page.mouse.click(
      point.x + point.width / 2,
      point.y + point.height / 2,
    );
    const panel = composer.locator(".stationery");
    await panel.waitFor();
    assert.ok((await panel.boundingBox()).y >= (await scroll.boundingBox()).y);
    await signature.click();
    await panel.waitFor({ state: "detached" });
    assert.ok(
      Math.abs((await scroll.evaluate((box) => box.scrollTop)) - position) <= 1,
    );
    await rich.fill("");
    // 直接按坐标单击，避免 locator.click 等待自动保存结束后掩盖禁用时的首击丢失。
    const clickOnce = async (button) => {
      const { x, y, width, height } = await button.boundingBox();
      await page.mouse.click(x + width / 2, y + height / 2);
      assert.equal(await button.getAttribute("aria-pressed"), "true");
    };
    // 与菜单、设置分段共用的聚焦行为不能变成按下即切换。拖出与键盘浏览均可取消。
    const spot = await mode.boundingBox();
    await page.mouse.move(spot.x + spot.width / 2, spot.y + spot.height / 2);
    await page.mouse.down();
    assert.ok(await mode.evaluate((el) => el === document.activeElement));
    await page.mouse.move(spot.x + spot.width / 2, spot.y + spot.height + 25);
    await page.mouse.up();
    assert.equal(await richMode.getAttribute("aria-pressed"), "true");
    await richMode.focus();
    await page.keyboard.press("ArrowRight");
    assert.ok(await mode.evaluate((el) => el === document.activeElement));
    assert.equal(await richMode.getAttribute("aria-pressed"), "true");
    await page.keyboard.press("Enter");
    await editor.waitFor();
    await richMode.press("Space");
    await rich.waitFor();
    await page.evaluate(() => (window.delayDraftSave = true));
    await rich.fill("快照");
    await page.waitForFunction(() => !!window.resumeDraftSave);
    assert.ok(await composer.locator("[title=存草稿]").isDisabled());
    await clickOnce(mode);
    assert.equal(await editor.inputValue(), "快照");
    await editor.fill("新正文");
    await clickOnce(preview);
    assert.equal(await composer.locator("article").innerText(), "新正文");
    await clickOnce(richMode);
    assert.equal(await rich.innerText(), "新正文");
    await clickOnce(preview);
    await clickOnce(mode);
    await page.evaluate(() => {
      window.resumeDraftSave();
      delete window.resumeDraftSave;
    });
    await composer.locator("[title=存草稿]:enabled").waitFor();
    assert.equal(await composer.locator("header [role=status]").count(), 0);
    assert.equal(await editor.inputValue(), "新正文");
    assert.ok(await editor.evaluate((el) => el === document.activeElement));
    await editor.fill("第一行\n第二行");
    await editor.selectText();
    await composer.getByTitle("编号列表", { exact: true }).click();
    assert.equal(await editor.inputValue(), "1. 第一行\n2. 第二行");
    await editor.fill("周报");
    await editor.selectText();
    await editor.press("Control+b");
    assert.equal(await editor.inputValue(), "**周报**");
    await composer.getByText("预览", { exact: true }).click();
    await composer.locator("article strong").waitFor();
    await mode.click();
    await editor.waitFor();
    assert.deepEqual(
      await editor.evaluate((el) => [
        document.activeElement === el,
        el.selectionStart,
        el.selectionEnd,
      ]),
      [true, 2, 4],
    );
    await editor.press("Control+i");
    assert.equal(await editor.inputValue(), "***周报***");
    assert.equal(
      await editor.evaluate((el) => {
        const count = () =>
          window.operations.filter((v) => v.op === "save").length;
        const before = count();
        for (const flags of [
          { isComposing: true },
          { repeat: true },
          { metaKey: true },
          { shiftKey: true },
          { altKey: true },
        ])
          el.dispatchEvent(
            new KeyboardEvent("keydown", {
              bubbles: true,
              cancelable: true,
              key: "s",
              ctrlKey: true,
              ...flags,
            }),
          );
        return count() - before;
      }),
      0,
    );
    await editor.press("Control+s");
    await page.waitForFunction(() =>
      window.operations.some(
        (v) =>
          v.op === "save" &&
          !v.input.finish &&
          v.input.markdown === "***周报***",
      ),
    );
    await page.setViewportSize({ width: 800, height: 500 });
    await composer.locator("header [role=status] svg").waitFor();
    await page.setViewportSize(viewport);
    await composer.locator("[title=保存并关闭]").click();
    await composer.waitFor({ state: "detached" });
  } finally {
    await page.evaluate(() => window.restoreMailboxHost());
  }
  // 先恢复原单邮箱，避免后续设置用例继承多账号样本。
  await trigger.click();
  await all.click();
  await trigger.getByText("work@example.com").waitFor();
}
