// 正式版将检测设置与安全中心的来源、历史分别展示。@author Andersen
import assert from "node:assert/strict";
export async function checkProtection(page, capture) {
  const cfg = page.locator(".settings");
  const nav = page.locator("[data-section=safety]");
  const inbox = cfg.locator("[data-rule=security]");
  const image = cfg.locator("[data-rule=image_safety]");
  const ai = cfg.locator("[data-rule=threat]");
  const save = cfg.locator("[data-save-rules]");
  const review = cfg.locator("[data-review-security]");
  const scope = ai.locator(".rule-scope");
  const account = ai.locator("[data-scope-account=qa]");
  const undo = cfg.getByText("撤销更改", { exact: true });
  const reads = () =>
    page.evaluate(
      () =>
        window.operations.filter(
          (x) => x.op === "config" && x.input.page === "safety",
        ).length,
    );
  const before = await reads();
  await nav.click();
  await review.waitFor();
  assert.deepEqual(await cfg.locator(".rule-line b").allTextContents(), [
    "邮件安全检测",
    "图片与二维码检测",
    "AI 增强防护",
    "垃圾邮件过滤",
  ]);
  assert.match(await cfg.locator(".rule-count").innerText(), /2 \/ 4/);
  assert.ok(await inbox.getByRole("switch").isChecked());
  assert.ok(await image.getByRole("switch").isDisabled());
  assert.equal(await reads(), before);
  assert.doesNotMatch(
    await cfg.innerText(),
    /来源规则|访问记录|studio.invalid|仅本次加载/,
  );
  assert.ok(await cfg.locator(".rule-model").isVisible());
  assert.equal(await save.count(), 0);
  await capture("safety-full");
  const senders = cfg.locator("[data-sender-rules]");
  assert.equal(await cfg.locator("[data-stage=junk] [role=switch]").count(), 1);
  await senders.click();
  await page.locator("[data-security=trust].active").waitFor();
  await page
    .locator(".security-center")
    .getByText("安全防护", { exact: true })
    .click();
  await review.waitFor();
  await inbox.getByRole("switch").click();
  assert.ok(await senders.isDisabled());
  assert.ok(await cfg.locator("[data-rule-link=rules]").isDisabled());
  assert.ok(await review.isDisabled());
  assert.match(await cfg.locator(".rule-count").innerText(), /1 \/ 4/);
  await undo.click();
  await save.waitFor({ state: "detached" });
  assert.ok(await inbox.getByRole("switch").isChecked());
  assert.match(await scope.innerText(), /全部邮箱（1）/);
  await scope.click();
  await account.click();
  assert.equal(await account.getAttribute("aria-pressed"), "true");
  assert.match(await scope.innerText(), /work@example.com/);
  await account.click();
  assert.ok(await save.isDisabled());
  await account.click();
  await capture("safety-scope");
  await page.evaluate(() => (window.cancelRuleSave = true));
  await save.click();
  await page.waitForFunction(() =>
    window.operations.some(
      (x) => x.input?.action === "saveRules" && x.input.security,
    ),
  );
  await page.evaluate(() => (window.cancelRuleSave = false));
  assert.ok(await save.isEnabled());
  await save.click();
  await save.waitFor({ state: "detached" });
  assert.deepEqual(await page.evaluate(() => window.ruleSnapshot.scopes), {
    threat: ["qa"],
  });
  await review.click();
  await page.locator("[data-security=review].active").waitFor();
  await page.locator("[data-security=trust]").click();
  const center = page.locator(".security-center");
  await center.getByText(/来源规则/).waitFor();
  assert.equal(await center.getByText("移除", { exact: true }).count(), 2);
  await capture("trust-sources");
  // 刷新失败时撤下过期的信任操作。重试仍然只读取当前范围，避免跨页误操作。
  await page.evaluate(() => {
    const host = window.__TAURI_INTERNALS__;
    const invoke = host.invoke;
    host.invoke = async (cmd, request) => {
      if (request?.op === "security" && request.input?.action === "list") {
        host.invoke = invoke;
        throw new Error("QA unavailable");
      }
      return invoke(cmd, request);
    };
  });
  await center.getByTitle("刷新", { exact: true }).first().click();
  const retry = center.getByRole("alert").getByText("重试");
  await retry.waitFor();
  assert.equal(await center.getByText("移除", { exact: true }).count(), 0);
  await retry.click();
  await center.getByText(/来源规则/).waitFor();
  assert.equal(await center.getByText("移除", { exact: true }).count(), 2);
  await page.locator("[data-security=history]").click();
  await center.getByText(/仅本次加载/).waitFor();
  await capture("trust-access");
  await center.getByText("安全防护", { exact: true }).click();
  await scope.waitFor();
  assert.match(await scope.innerText(), /work@example.com/);
  await scope.click();
  await ai.locator(".scope-list button").first().click();
  await save.click();
  await save.waitFor({ state: "detached" });
  assert.deepEqual(await page.evaluate(() => window.ruleSnapshot.scopes), {});
}
