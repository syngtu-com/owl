// 主窗口输入边界，模拟宿主固定使用 Windows 键位。@author Andersen
import assert from "node:assert/strict";

export async function checkDesktopInput(page) {
  const blocked = await page.evaluate(() => {
    const init = { bubbles: true, cancelable: true };
    const bar = document.querySelector(".top");
    const field = bar.querySelector("input");
    const key = (k, opts = {}) =>
      !bar.dispatchEvent(
        new KeyboardEvent("keydown", { ...init, key: k, ...opts }),
      );
    const ctrl = { ctrlKey: true };
    return {
      wheel: !bar.dispatchEvent(new WheelEvent("wheel", init)),
      zoom: !bar.dispatchEvent(new WheelEvent("wheel", { ...init, ...ctrl })),
      refresh: key("F5") && key("r", ctrl),
      file: !bar.dispatchEvent(new Event("drop", init)),
      print: key("p", ctrl),
      altGr: key("s", { ...ctrl, altKey: true }),
      altGrFind: key("f", { ...ctrl, altKey: true }),
      wrongSave: key("s", { metaKey: true }),
      save: key("s", ctrl),
      copy: key("c", ctrl),
      edit: !field.dispatchEvent(new MouseEvent("contextmenu", init)),
      chrome: !bar.dispatchEvent(new MouseEvent("contextmenu", init)),
      ime: key("n", { ...ctrl, isComposing: true }),
      alt: key("n", { ...ctrl, altKey: true }),
      wrongPlatform: key("k", { metaKey: true }),
    };
  });
  assert.deepEqual(blocked, {
    wheel: false,
    zoom: true,
    refresh: true,
    file: true,
    print: true,
    altGr: false,
    altGrFind: false,
    wrongSave: false,
    save: true,
    copy: false,
    edit: false,
    chrome: true,
    ime: false,
    alt: false,
    wrongPlatform: false,
  });
  // 在同一元素中，只有实际选中的文字应保留系统复制菜单。
  const selection = await page.evaluate(() => {
    const text = document.createElement("div");
    text.style.cssText = "position:fixed;top:20px;left:20px;user-select:text";
    text.textContent = "测试复制";
    document.body.append(text);
    const range = document.createRange();
    range.selectNodeContents(text);
    const selected = document.getSelection();
    selected.removeAllRanges();
    selected.addRange(range);
    const rect = range.getBoundingClientRect();
    const menu = (x) =>
      text.dispatchEvent(
        new MouseEvent("contextmenu", {
          bubbles: true,
          cancelable: true,
          clientX: x,
          clientY: rect.top + rect.height / 2,
        }),
      );
    const allowed = [menu(rect.left + 2), menu(rect.right + 8)];
    selected.removeAllRanges();
    text.remove();
    return allowed;
  });
  assert.deepEqual(selection, [true, false]);
  // 菜单键不得打开原信，关闭后回到发起菜单的邮件行。
  const row = page.locator(".list .row").first();
  await row.focus();
  await row.dispatchEvent("keydown", { key: "ContextMenu" });
  await page.locator(".action-menu button:focus").waitFor();
  await page.keyboard.press("Escape");
  assert.ok(await row.evaluate((el) => el === document.activeElement));
  const account = page.locator(".mailbox-switch .account");
  await account.press("ArrowDown");
  await page.locator('.mailbox-switch [aria-expanded="true"]').waitFor();
  await page.keyboard.press("Escape");
  await page.locator(".mailbox-switch .account:focus").waitFor();
  const search = page.locator(".top .search input");
  await page.keyboard.press("Control+k");
  await page.locator(".top .search input:focus").waitFor();
  await search.fill("测试重复检索");
  await page.keyboard.press("Control+k");
  assert.ok(
    await search.evaluate(
      (el) =>
        el.value.length > 0 &&
        el.selectionStart === 0 &&
        el.selectionEnd === el.value.length,
    ),
  );
  await page.keyboard.press("Escape");
  assert.equal(await search.inputValue(), "");
  await page.keyboard.press("Control+,");
  await page.locator(".settingsNav [aria-current=page]:focus").waitFor();
  // 错误平台的修饰键和组字结束时的 229 不得抢焦点或切换页面。
  const nav = page.locator(".settingsNav [aria-current=page]");
  await nav.dispatchEvent("keydown", { key: "f", metaKey: true });
  assert.ok(await nav.evaluate((el) => el === document.activeElement));
  await page.keyboard.press("Control+f");
  const finder = page.locator(".pref-finder input:focus");
  await finder.waitFor();
  await finder.dispatchEvent("keydown", { key: "Enter", keyCode: 229 });
  await finder.dispatchEvent("keydown", { key: "Escape", isComposing: true });
  await page.locator("#setting-results").waitFor();
  await page.keyboard.press("Escape");
  await page.locator(".settingsNav [aria-current=page]:focus").waitFor();
  await page.keyboard.press("Escape");
  await page.locator(".top .search input:focus").waitFor();
  await page.locator(".list .row").first().waitFor();
}
