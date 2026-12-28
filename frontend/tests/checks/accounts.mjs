// 模拟宿主接收授权意图，不访问浏览器或真实邮箱。@author Andersen
import assert from "node:assert/strict";

export async function checkAccounts(page, capture) {
  // 自带桌面应用凭据模式和应用密码模式切换时，不能沿用另一种凭据。
  await page.locator("[data-change-provider]").click();
  await page.locator("[data-provider=gmail]").click();
  const switchMethod = page.locator("[data-login-method]");
  const password = page.locator(".login-field input[type=password]");
  await password.fill("offline-password");
  await switchMethod.click();
  const google = page
    .locator(".account-editor")
    .getByRole("button", { name: "使用 Google 登录", exact: true });
  const app = page.locator(".login-fields details");
  assert.ok(await google.isDisabled());
  assert.equal(await password.count(), 0);
  const client = app.locator('input:not([type="password"])').first();
  const secret = app.locator("input[type=password]");
  await client.fill("desktop.apps.example.invalid");
  assert.ok(await google.isDisabled());
  await secret.fill("offline-desktop-secret");
  assert.ok(await google.isEnabled());
  await switchMethod.click();
  assert.equal(await password.inputValue(), "");
  await switchMethod.click();
  assert.equal(await secret.inputValue(), "");
  assert.equal(await client.inputValue(), "");
  assert.ok(await google.isDisabled());
  await capture("google-desktop-setup");

  // 已授权账户重新打开浏览器时，只能重开正在等待的会话；取消不触发同步或保存。
  await page
    .locator(".login-actions")
    .getByRole("button", { name: "取消", exact: true })
    .click();
  const status = page.locator("[data-account-status]").first();
  assert.match(await status.innerText(), /联动异常 · 测试写回失败/);
  assert.equal(await status.getAttribute("data-sync-level"), "warning");
  // 未启用联动仍能独立收信。点击立即反馈，完成后同时保留联动错误和跳过原因。
  const sync = page.locator("[data-account-sync]").first();
  await sync.click();
  assert.ok(await sync.isDisabled());
  assert.match(await status.innerText(), /正在同步此邮箱/);
  await page.waitForFunction(() => !!window.finishSyncAccount);
  assert.deepEqual(
    await page.evaluate(() =>
      window.operations.filter(({ op }) => op === "syncAccount"),
    ),
    [{ op: "syncAccount", input: { key: "qa" } }],
  );
  await page.evaluate(() => window.finishSyncAccount());
  await status.filter({ hasText: "单封超过 16 MiB" }).waitFor();
  assert.match(await status.innerText(), /联动异常 · 测试写回失败/);
  assert.ok(await sync.isEnabled());
  await page.evaluate(() => {
    window.statusFixture = undefined;
  });
  await page.locator("[data-account-edit]").first().click();
  await page
    .locator(".login-actions")
    .getByRole("button", { name: "取消", exact: true })
    .click();
  const menu = page.locator("[data-account-menu]").first();
  await menu.locator("summary").click();
  await menu.locator("[data-renew-login]").click();
  const mark = await page.evaluate(() => {
    window.holdLogin = true;
    return window.operations.length;
  });
  const progress = page.locator("[data-login-progress]");
  const authorize = page
    .locator(".account-editor")
    .getByRole("button", { name: "重新授权", exact: true });
  assert.ok(await authorize.evaluate((el) => el === document.activeElement));
  await authorize.click();
  await progress.waitFor();
  await capture("renew-login");
  await page.locator("[data-reopen-login]").click();
  await page.locator("[data-cancel-login]").click();
  await progress.waitFor({ state: "detached" });
  // 显式展开桌面应用设置时改用本次选择的应用，保留旧账号标识。
  await app.locator("summary").click();
  await page
    .locator(".account-editor")
    .getByRole("button", { name: "设备码登录", exact: true })
    .click();
  await progress.getByText("打开验证页", { exact: true }).waitFor();
  await page.locator("[data-reopen-login]").click();
  await page.locator("[data-cancel-login]").click();
  await progress.waitFor({ state: "detached" });
  const ops = await page.evaluate((start) => {
    window.holdLogin = false;
    return window.operations
      .slice(start)
      .filter(({ op }) =>
        [
          "authorize",
          "reopenLogin",
          "cancelLogin",
          "account",
          "sync",
          "send",
        ].includes(op),
      );
  }, mark);
  assert.deepEqual(
    ops.map(({ op }) => op),
    [
      "authorize",
      "reopenLogin",
      "cancelLogin",
      "authorize",
      "reopenLogin",
      "cancelLogin",
    ],
  );
  assert.deepEqual(
    ops
      .filter(({ op }) => op === "authorize")
      .map(({ input: v }) => [
        v.key,
        v.device,
        v.reuseOAuth,
        v.clientSecret,
        v.secret,
      ]),
    [
      ["qa", false, true, "", ""],
      ["qa", true, false, "", ""],
    ],
  );
  assert.deepEqual(
    ops
      .filter(({ op }) => op === "reopenLogin")
      .map(({ input }) => Object.keys(input)),
    [[], []],
  );
  assert.equal(await page.getByText("已取消登录", { exact: true }).count(), 0);
}
