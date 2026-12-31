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
  // 同步选项共享宿主偏好。手动模式隐藏后台选项，恢复智能后保留已保存的开关。
  const mode = page.locator("[data-delivery-mode]");
  const more = page.locator("[data-delivery-options]");
  assert.equal(await mode.inputValue(), "smart");
  await more.focus();
  await page.keyboard.press("Enter");
  const boost = page.getByRole("switch", { name: "手动刷新后加快检查" });
  assert.ok(await boost.isChecked());
  await page.evaluate(() => {
    window.deliveryDemo = true;
  });
  await boost.click();
  await page.waitForFunction(
    () => !document.querySelector('[aria-label="手动刷新后加快检查"]').checked,
  );
  const rows = page.locator("[data-account-status]");
  assert.equal(await rows.count(), 4);
  assert.match(await rows.nth(2).innerText(), /自动检查/);
  assert.match(await rows.last().innerText(), /自动重试/);
  // ChoiceLayer 使用覆层显示原生下拉框的选项。
  const setMode = async (value) => {
    await mode.evaluate((el, value) => {
      el.value = value;
      el.dispatchEvent(new Event("change", { bubbles: true }));
    }, value);
    await page.waitForFunction(
      (value) => document.querySelector("[data-delivery-mode]").value === value,
      value,
    );
  };
  await setMode("manual");
  assert.equal(await more.count(), 0);
  await setMode("3");
  assert.equal(await boost.count(), 0);
  await setMode("smart");
  assert.ok(!(await boost.isChecked()));
  await boost.click();
  await page.waitForFunction(
    () => document.querySelector('[aria-label="手动刷新后加快检查"]').checked,
  );
  // 等开关归位后再记录画面，避免截到切换中的位置。
  await boost.evaluate(async (el) => {
    el.blur();
    const animations = el.getAnimations({ subtree: true });
    await Promise.allSettled(animations.map((item) => item.finished));
  });
  await capture("delivery-smart");
  // 离线示例不提供真实同步入口，展示的日志也只来自调试宿主。
  const simulated = page.locator('[data-delivery-details="daily"]');
  await simulated.click();
  await page.locator(".delivery-details").getByText("模拟检查").click();
  await page
    .locator(".delivery-details")
    .getByText(/兼容模式/)
    .waitFor();
  await page.getByText("下次收信检查", { exact: true }).waitFor();
  await page.getByText("下次监听检测", { exact: true }).waitFor();
  assert.equal(await page.locator("[data-recheck-live]").count(), 0);
  await page.locator("[data-sync-logs]").click();
  await page
    .locator(".entries summary")
    .filter({ hasText: "SYNC-203" })
    .click();
  await page.locator(".entries p").filter({ hasText: "离线示例" }).waitFor();
  assert.equal(
    await page.evaluate(
      () =>
        window.operations.filter(
          ({ op }) => op === "syncAccount" || op === "syncLogs",
        ).length,
    ),
    0,
  );
  await capture("delivery-preview");
  await page.getByText("模拟恢复监听", { exact: true }).click();
  await page.locator(".delivery-details dd").getByText("已连接").waitFor();
  assert.equal(
    await page.getByText("下次监听检测", { exact: true }).count(),
    0,
  );
  await simulated.click();
  // 仅修改当前邮箱。展开详情不会向服务器触发同步。
  const details = page.locator('[data-delivery-details="team"]');
  await details.click();
  // 打开详情只读缓存。用键盘选择一个自定义文件夹，校验纯文本和最小保存范围。
  const section = page.locator(".server-folders");
  await section.getByText(/下载 2 封，跳过 1 封/).waitFor();
  const toggle = section.locator("[data-server-folders]");
  await toggle.press("Enter");
  const custom = section.getByRole("checkbox", { name: "项目 <img>" });
  await custom.waitFor();
  assert.equal(await section.locator("img").count(), 0);
  assert.equal(await section.locator("input:checked").count(), 0);
  await custom.press("Space");
  await page.waitForFunction(() =>
    document.querySelector(".server-folders input:checked"),
  );
  assert.deepEqual(
    await page.evaluate(() =>
      window.operations
        .filter(
          ({ op, input }) =>
            op === "settings" && input.action === "accountFolders",
        )
        .map(({ input }) => input),
    ),
    [
      {
        key: "team",
        action: "accountFolders",
        value: { archive: false, trash: false, custom: ["local-id"] },
      },
    ],
  );
  // 心跳只通知目录版本。读取失败仍保留勾选，重试后能看到新增目录。
  await page.evaluate(() => {
    window.folderLoadFailure = true;
    window.folderNames = [
      { id: "local-id", label: "项目 <img>" },
      { id: "new-id", label: "新增目录" },
    ];
    window.statusFixture = { deliveries: { team: { folderVersion: 1 } } };
  });
  await section.getByText("未能加载文件夹列表。").waitFor();
  assert.ok(await custom.isChecked());
  await section.getByRole("button", { name: "重新加载" }).click();
  await section.getByRole("checkbox", { name: "新增目录" }).waitFor();
  assert.ok(await custom.isChecked());
  await toggle.click();
  await page.evaluate(() => {
    delete window.folderNames;
    delete window.statusFixture;
  });
  await toggle.click();
  await custom.waitFor();
  assert.ok(await custom.isChecked());
  await custom.click();
  await page.waitForFunction(
    () => !document.querySelector(".server-folders input:checked"),
  );
  await toggle.click();
  const individual = page.locator("[data-account-delivery]");
  assert.equal(await individual.inputValue(), "");
  for (const value of ["5", "manual", ""]) {
    await individual.evaluate((el, v) => {
      el.value = v;
      el.dispatchEvent(new Event("change", { bubbles: true }));
    }, value);
    await page.waitForFunction(
      (v) => document.querySelector("[data-account-delivery]")?.value === v,
      value,
    );
    assert.equal(await mode.inputValue(), "smart");
  }
  await page.locator("[data-sync-logs]").click();
  await page
    .locator(".entries summary")
    .filter({ hasText: "SYNC-203" })
    .click();
  await page.locator(".entries p").filter({ hasText: "共 2 次" }).waitFor();
  await capture("delivery-details");
  await page.getByText("未声明支持", { exact: true }).waitFor();
  await page.locator("[data-recheck-live]").click();
  assert.deepEqual(
    await page.evaluate(() =>
      window.operations.filter(({ op }) => op === "recheckLive"),
    ),
    [{ op: "recheckLive", input: { key: "team" } }],
  );
  await individual.press("Escape");
  assert.equal(await individual.count(), 0);
  assert.ok(await details.evaluate((el) => el === document.activeElement));
  const viewport = page.viewportSize();
  await page.setViewportSize({ width: 800, height: 500 });
  await capture("delivery-narrow");
  assert.ok(
    await mode.evaluate((el) => el.getBoundingClientRect().right <= innerWidth),
  );
  await page.setViewportSize(viewport);
  await page.evaluate(() => {
    window.deliveryDemo = false;
  });
  await setMode("5");
  await setMode("smart");
  await more.click();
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
  // 完整检查带回嵌套的目录结果。异常时也能编辑，撤销不会污染原有选项。
  const openLinks = async () => {
    await page.locator("[data-account-menu] summary").first().click();
    await page.getByText("操作联动", { exact: true }).press("Enter");
  };
  const master = page.locator("[data-link-master]");
  await openLinks();
  await master.check();
  await page.locator(".link-rows label input").first().check();
  await page.locator("[data-undo-links]").click();
  assert.ok(!(await master.isChecked()));
  await master.check();
  assert.ok(
    !(await page.locator(".link-rows label input").first().isChecked()),
  );
  await page.locator("[data-save-links]").click();
  await status.waitFor();
  await openLinks();
  assert.ok(await master.isChecked());
  await master.uncheck();
  await page.locator("[data-save-links]").click();
  await status.waitFor();
  assert.deepEqual(
    await page.evaluate(() =>
      window.operations
        .filter(({ op, input }) => op === "account" && input.action === "link")
        .map(({ input }) => [input.key, input.value.enabled]),
    ),
    [
      ["qa", true],
      ["qa", false],
    ],
  );
  await page.evaluate(() => {
    window.statusFixture.deliveries.qa.linkError = null;
  });
  await page
    .locator('[data-account-status][data-sync-level="ok"]')
    .first()
    .waitFor();
  assert.match(await status.innerText(), /单封超过 16 MiB/);
  assert.equal(await status.locator(".login-missing").count(), 0);
  await page.evaluate(() => {
    window.statusFixture.deliveries.qa.linkError = "测试写回失败";
    window.statusFixture.deliveries.qa.reception = "live";
  });
  await status.filter({ hasText: "实时接收中" }).waitFor();
  assert.match(await status.innerText(), /联动异常/);
  await page.evaluate(() => {
    Object.assign(window.statusFixture.deliveries.qa, {
      reception: "retry",
      retrySeconds: 15,
    });
  });
  await status.filter({ hasText: "稍后重试" }).waitFor();
  for (const [reception, label] of [
    ["queued", "等待同步"],
    ["disabled", "开启 IMAP"],
    ["limited", "限制访问"],
    ["offline", "等待网络恢复"],
    ["fallback", "暂时定时检查"],
  ]) {
    await page.evaluate((r) => {
      window.statusFixture.deliveries.qa.reception = r;
    }, reception);
    await status.filter({ hasText: label }).waitFor();
    if (reception === "queued" || reception === "limited") {
      assert.ok(await sync.isDisabled());
      assert.equal(await sync.locator(".spin").count(), 0);
    }
  }
  // 展开和收起不会下载邮件。超限项仅展示说明，显式单击才提交邮箱与随机引用。
  const skipped = page.locator("[data-skipped-toggle]").first();
  await skipped.click();
  const recover = page.locator("[data-recover-mail]");
  await recover.waitFor();
  // 相同版本的心跳不重取信封，慢查询不会因无关状态刷新被丢弃。
  const counts = () =>
    ["state", "skippedMail"].map(
      (name) => window.operations.filter(({ op }) => op === name).length,
    );
  const [beats, reads] = await page.evaluate(counts);
  await page.waitForFunction(
    (n) => window.operations.filter(({ op }) => op === "state").length > n,
    beats,
  );
  await capture("skipped-mail");
  assert.equal((await page.evaluate(counts))[1], reads);
  await recover.press("Escape");
  await recover.waitFor({ state: "hidden" });
  assert.equal(
    await page.evaluate(
      () => window.operations.filter((o) => o.op === "recoverMail").length,
    ),
    0,
  );
  await page.evaluate(() => {
    Object.assign(window.statusFixture.deliveries.qa, {
      skippedCount: 2,
      skippedVersion: 2,
    });
    window.rejectRecovery = true;
  });
  await skipped.click();
  await page.getByText(/超过 32 MiB，请在邮箱网页版查看/).waitFor();
  assert.equal(await recover.count(), 1);
  await recover.click();
  await page.getByText("记录已变化，请刷新后重新选择").waitFor();
  await page.evaluate(() => {
    window.rejectRecovery = false;
  });
  await recover.click();
  await page.waitForFunction(() => !!window.finishRecovery);
  await recover.filter({ hasText: "正在同步" }).waitFor();
  assert.ok(await recover.isDisabled());
  assert.deepEqual(
    await page.evaluate(
      () =>
        window.operations.filter((o) => o.op === "recoverMail").at(-1).input,
    ),
    { key: "qa", token: "demo-one" },
  );
  await page.evaluate(() => window.finishRecovery());
  await skipped.waitFor({ state: "detached" });
  await status.filter({ hasText: "已补同步 1 封邮件" }).waitFor();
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
