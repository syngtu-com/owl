// 验证窄窗口菜单、键盘选择、同值去重和写入顺序。实际排序由原生临时库验证。@author Andersen
import assert from "node:assert/strict";

export async function checkMailSort(page, engine) {
  const trigger = page.locator("[data-mail-sort]");
  const menu = page.getByRole("menu", { name: "邮件排序" });
  const choose = async (value) => {
    await trigger.click();
    await menu.locator("[data-sort-option=" + value + "]").click();
    await page.locator("[data-mail-sort=" + value + "]").waitFor();
  };
  assert.equal(await trigger.getAttribute("data-mail-sort"), "newest");
  await trigger.focus();
  await page.keyboard.press("ArrowDown");
  await menu.locator("[data-sort-option=newest]:focus").waitFor();
  assert.equal(await menu.getByRole("menuitemradio").count(), 4);
  assert.equal(await menu.locator("[aria-checked=true]").count(), 1);
  assert.ok(
    await menu.evaluate((el) => {
      const b = el.getBoundingClientRect();
      return b.left >= 0 && b.right <= innerWidth && b.bottom <= innerHeight;
    }),
  );
  await page.keyboard.press("End");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter");
  await page.locator("[data-mail-sort=priority]:focus").waitFor();
  await trigger.click();
  await menu
    .locator("[data-sort-option=priority][aria-checked=true]")
    .waitFor();
  if (process.env.OWL_PREVIEW)
    await page.screenshot({ path: "../target/parity-sort-" + engine + ".png" });
  await page.keyboard.press("Escape");
  await page.locator("[data-mail-sort=priority]:focus").waitFor();
  await choose("priority");
  await choose("unread");
  await choose("oldest");
  await choose("newest");
  await page.waitForFunction(() =>
    window.operations.some(
      (v) =>
        v.op === "settings" &&
        v.input.action === "mailSort" &&
        v.input.value === "newest",
    ),
  );
  const ops = await page.evaluate(() =>
    window.operations
      .filter((v) => v.op === "settings" && v.input.action === "mailSort")
      .map((v) => v.input.value),
  );
  assert.deepEqual(ops, ["priority", "unread", "oldest", "newest"]);
  assert.equal(
    await page.evaluate(() => window.operations.some((v) => v.op === "mutate")),
    false,
  );
}
