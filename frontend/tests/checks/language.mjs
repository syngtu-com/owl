// @author Andersen
// 每次使用新页面隔离语言和模拟授权，避免污染中文全流程回归。
import assert from "node:assert/strict";
import { expect } from "@playwright/test";

// 真实组件与离线宿主验证语言写入失败、快速切换、状态反馈和权限归属。
export async function checkLanguage(browser, url, hostScript) {
  const page = await browser.newPage({ viewport: { width: 800, height: 650 } });
  try {
    page.setDefaultTimeout(4500);
    await page.route("**/*", (route) =>
      new URL(route.request().url()).hostname === "127.0.0.1"
        ? route.continue()
        : route.abort(),
    );
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.addInitScript(...hostScript);
    // 模拟切换前已缓存的旧索引、真实同名标题和脱敏片段。
    await page.addInitScript(() => {
      window.fixtureLabels = [
        { title: "(无主题)", missingTitle: true },
        { sender: "未填写收件人", missingRecipient: true, folder: "Drafts" },
        { title: "(无主题)" },
        { title: "QA 〔已屏蔽外链〕", titleParts: ["QA ", ""], restricted: true },
      ];
    });
    await page.goto(url);
    const root = page.locator("html");
    const select = page.locator("[data-interface-language]");
    const open = async () => {
      await page.locator("[data-settings-button]").click();
      await page.locator("[data-section=appearance]").click();
      await select.waitFor();
    };
    await expect(root).toHaveAttribute("lang", "zh-Hans");
    await open();
    await page.evaluate(() => {
      window.rejectLanguage = true;
    });
    await select.selectOption("en", { force: true });
    await expect(page.locator("[role=alert]")).toContainText(
      "未能保存界面语言",
    );
    await expect(select).toHaveValue("zh");
    await expect(root).toHaveAttribute("lang", "zh-Hans");
    await page.locator("[role=alert] button").click();
    await select.selectOption("en", { force: true });
    await expect(root).toHaveAttribute("lang", "en");
    await expect(select).toHaveAccessibleName("Language");
    await expect(page.locator("[data-section=appearance]")).toContainText(
      "Appearance",
    );
    // 其他设置回读携带较老语言时仍可更新密度，不得把界面改回中文。
    await page.evaluate(() => {
      window.staleLanguage = true;
    });
    const density = page.getByRole("button", { name: "Compact", exact: true });
    await density.click();
    await page.waitForFunction(() => window.staleLanguage === false);
    await expect(density).toHaveAttribute("aria-pressed", "true");
    await expect(root).toHaveAttribute("lang", "en");
    await expect(select).toHaveValue("en");
    await page.locator("[data-section=permissions]").click();
    await expect(page.locator(".permission-title b")).toHaveText([
      "Mail management",
      "Tasks",
    ]);
    await page.locator("[data-subpage=data]").click();
    await expect(page.locator(".permission-title b")).toHaveText([
      "Model access",
    ]);
    await expect(page.locator(".permission-card select")).toHaveCount(1);
    await page.locator(".settings-frame > .tools button").click();
    const mailRow = (i) => page.locator('[data-mail-index="' + i + '"]');
    await expect(mailRow(0).locator(".subject")).toHaveText("(No subject)");
    await expect(mailRow(1).locator(".origin b")).toHaveText("No recipient");
    await expect(mailRow(2).locator(".subject")).toHaveText("(无主题)");
    await expect(mailRow(3).locator(".subject")).toHaveText("QA [External link blocked]");
    // 临时设备码应优先于同一邮箱的同步等待状态，登录结束即消失。
    await page.evaluate(() => {
      window.statusFixture = {
        deviceCode: "QA-ONLY",
        deliveries: { qa: { reception: "waiting" } },
      };
    });
    await expect(page.locator("footer.bar")).toContainText(
      "Enter device code QA-ONLY",
    );
    await page.evaluate(() => {
      window.statusFixture = { syncStatus: "complete" };
    });
    await expect(page.locator("footer.bar")).toContainText("Sync complete");
    await expect(page.locator("footer.bar")).not.toContainText("QA-ONLY");
    // 取消保持安静，服务商拒绝、过期、超限和未知错误都走同一安全出口。
    const alert = page.locator("[role=alert]");
    for (const [code, label] of [
      ["action.cancelled", ""],
      ["error.expired", "Sign-in expired"],
      ["error.refused", "Authorization declined"],
      ["error.budget", "Usage limit reached"],
      ["error.verify", "Couldn’t verify mailbox access"],
      ["error.updateInvalid", "Invalid stable release"],
      ["error.approval", "already processed"],
      ["unknown", "Action failed"],
    ]) {
      await page.evaluate((code) => {
        window.languageFailure = code;
      }, code);
      await page.waitForFunction(() => !window.languageFailure);
      if (!label) {
        await expect(alert).toHaveCount(0);
        continue;
      }
      await expect(alert).toContainText(label);
      await expect(alert).not.toContainText("/private");
      await alert.locator("button").click();
    }
    await open();
    await select.evaluate((el) => {
      for (const lang of ["zh", "en", "zh"]) {
        el.value = lang;
        el.dispatchEvent(new Event("change", { bubbles: true }));
      }
    });
    await page.waitForFunction(() => window.languageRevision === 4);
    await expect(root).toHaveAttribute("lang", "zh-Hans");
    await expect(select).toHaveValue("zh");
    await page.locator(".settings-frame > .tools button").click();
    await expect(page.locator("footer.bar")).toContainText("同步完成");
    assert.deepEqual(
      await page.evaluate(() =>
        window.operations.filter(({ op }) =>
          ["sync", "ask", "authorize", "send", "approve"].includes(op),
        ),
      ),
      [],
    );
    // 在同一个窄窗口分别执行拒绝和单次批准。双击也只能发出一次原始命令。
    for (const lang of ["zh", "en"]) {
      await open();
      if (lang === "en") await select.selectOption(lang, { force: true });
      await expect(root).toHaveAttribute(
        "lang",
        lang === "en" ? "en" : "zh-Hans",
      );
      await checkSections(page, lang === "en");
      await page.evaluate(() => {
        window.pendingReports = ["a", "b", "c"].map((id, index) => ({
          id,
          label: "QA",
          target: id,
          requested: "QA",
          group: index === 2 ? "other" : "same",
          account: "qa@example.invalid",
          run: id,
          origin: "QA",
        }));
      });
      await page.locator("[data-section=permissions]").click();
      await page.locator("[data-subpage=approvals]").click();
      const boxes = page.locator(".ticket input");
      await boxes.nth(0).check();
      await boxes.nth(1).check();
      await expect(boxes.nth(2)).toBeDisabled();
      const deny = page.getByRole("button", {
        name: lang === "en" ? "Deny selected" : "拒绝所选",
        exact: true,
      });
      await deny.evaluate((button) => {
        button.click();
        button.click();
      });
      await expect(boxes).toHaveCount(1);
      await expect(
        page.locator(".approval-results [role=status]").first(),
      ).toContainText(lang === "en" ? "denied" : "已拒绝");
      await page
        .locator(".ticket")
        .getByRole("button", {
          name: lang === "en" ? "Allow once" : "仅本次允许",
          exact: true,
        })
        .click();
      await expect(boxes).toHaveCount(0);
      await expect(
        page.locator(".approval-results [role=status]").first(),
      ).toContainText(lang === "en" ? "approval submitted" : "已提交单次授权");
      await page.locator(".settings-frame > .tools button").click();
    }
    const expected = [
      { ids: ["a", "b"], value: false },
      { ids: ["c"], value: true },
    ];
    assert.deepEqual(
      await page.evaluate(() =>
        window.operations.filter((v) => v.op === "approve").map((v) => v.input),
      ),
      [...expected, ...expected],
    );
    for (const lang of ["en", "zh"]) {
      if (lang === "zh") {
        await open();
        await select.selectOption(lang, { force: true });
        await expect(root).toHaveAttribute("lang", "zh-Hans");
        await page.locator(".settings-frame > .tools button").click();
      }
      await checkWorkspaces(page, lang === "en");
      assert.deepEqual(
        await page.evaluate(() =>
          window.operations.filter(({ op }) =>
            ["sync", "ask", "authorize", "send"].includes(op),
          ),
        ),
        [],
      );
      if (lang === "en") {
        await page.reload();
        await page.locator(".list .row").first().waitFor();
      }
    }
    assert.deepEqual(errors, []);
  } finally {
    await page.close();
  }
}

// 逐一打开固定入口和子页。先验证可访问名称，再用另一种语言的关键词返回外观。
async function checkSections(page, english) {
  const names = english
    ? [
        "Accounts",
        "AI assistant",
        "Automation",
        "Permissions",
        "Credentials",
        "Storage",
        "Content security",
        "Notifications",
        "Proxy",
        "Appearance",
        "Activity",
        "About Owl",
      ]
    : [
        "邮箱管理",
        "AI 助手",
        "邮件自动化",
        "权限管理",
        "凭据安全",
        "本地存储",
        "安全防护",
        "通知管理",
        "代理设置",
        "外观",
        "活动记录",
        "关于 Owl",
      ];
  const sections = page.locator(".settingsNav [data-section]");
  await expect(sections).toHaveCount(names.length);
  const groups = { ai: 4, rules: 3, permissions: 6, storage: 4, activity: 5 };
  for (const [i, name] of names.entries()) {
    const button = sections.nth(i);
    const id = await button.getAttribute("data-section");
    await expect(button).toHaveAccessibleName(name);
    await button.click();
    await expect(button).toHaveAttribute("aria-current", "page");
    await expect(page.locator(".settings-pane")).toHaveAccessibleName(name);
    if (id === "accounts") {
      await page
        .getByRole("button", {
          name: english ? "Add account" : "添加邮箱",
          exact: true,
        })
        .click();
      const provider = page.locator("[data-provider=icloud]");
      await expect(provider).toContainText(
        english ? "iCloud Mail" : "iCloud 邮箱",
      );
      await provider.click();
      await expect(page.locator(".login-fields")).toContainText(
        english ? "app-specific password" : "App 专用密码",
      );
      await page
        .locator(".login-actions")
        .getByRole("button", { name: english ? "Cancel" : "取消", exact: true })
        .click();
    }
    if (groups[id]) {
      const tabs = page.locator(".settings-pane .subnav button[aria-pressed]");
      await expect(tabs).toHaveCount(groups[id]);
      for (const tab of await tabs.all()) {
        await expect(tab).toHaveAccessibleName(
          english ? /^[^\p{Script=Han}]+$/u : /\p{Script=Han}/u,
        );
        await tab.click();
        await expect(tab).toHaveAttribute("aria-pressed", "true");
      }
    }
    if (id === "activity") {
      const warning = page.locator("[data-log-level=warning]");
      await expect(warning).toHaveAccessibleName(english ? "Warnings" : "警告");
      await warning.click();
      await expect(page.locator(".activity details")).toHaveCount(1);
      await expect(page.locator(".activity summary")).toContainText(
        "RUNTIME-02",
      );
    }
  }
  const search = page.locator(".pref-finder input");
  await search.focus();
  await search.fill(english ? "界面语言" : "language");
  await expect(page.locator("#setting-hit-0")).toHaveText(
    english ? "Appearance" : "外观",
  );
  await search.press("Enter");
  await expect(page.locator("[data-interface-language]")).toHaveValue(
    english ? "en" : "zh",
  );
}

// 由真实组件执行只读导航，检查邮件、过程、助手、四象限、待办、报告与写信入口。
async function checkWorkspaces(page, english) {
  await page.setViewportSize({ width: 1320, height: 820 });
  const inbox = page.locator("[data-folder=Inbox]");
  await expect(inbox).toHaveAccessibleName(english ? "Inbox" : "收件箱");
  await page.locator(".list .row").first().click();
  await expect(
    page.getByText(english ? "Reading options" : "阅读选项", { exact: true }),
  ).toBeVisible();
  await page.locator(".mail-trace summary").click();
  await expect(page.locator(".mail-trace .run-step")).toHaveCount(2);
  await page.locator(".top > button .lucide-sparkles").click();
  await expect(page.locator(".assistant form input")).toBeVisible();
  await page.locator(".assistant .tools button").last().click();
  await page.locator(".show-matrix").click();
  await expect(page.locator(".bucket[data-q=Q2] .entry").first()).toBeVisible();
  await page.locator("[data-folder=Tasks]").click();
  await expect(page.locator("[data-filter=Review]")).toContainText(
    english ? "Review" : "待确认",
  );
  await page.locator("[data-folder=Reports]").click();
  await expect(page.locator(".reports [data-generate]")).toContainText(
    english ? "Generate report" : "生成报告",
  );
  await inbox.click();
  await page.locator(".sidebar .primary").click();
  await expect(page.locator(".tiptap")).toBeVisible();
  await expect(
    page
      .locator(".composer")
      .getByTitle(english ? "Attach" : "添加附件", { exact: true }),
  ).toBeVisible();
}

// 指南换语言和离线检索不得提交草稿或调用模型。
export async function checkGuideLanguage(browser, url, hostScript) {
  const page = await browser.newPage({
    viewport: { width: 1320, height: 820 },
  });
  try {
    page.setDefaultTimeout(4500);
    await page.route("**/*", (route) =>
      new URL(route.request().url()).hostname === "127.0.0.1"
        ? route.continue()
        : route.abort(),
    );
    await page.addInitScript(...hostScript);
    // 模拟切换前已缓存的旧索引、真实同名标题和脱敏片段。
    await page.addInitScript(() => {
      window.fixtureLabels = [
        { title: "(无主题)", missingTitle: true },
        { sender: "未填写收件人", missingRecipient: true, folder: "Drafts" },
        { title: "(无主题)" },
        { title: "QA 〔已屏蔽外链〕", titleParts: ["QA ", ""], restricted: true },
      ];
    });
    await page.goto(url);
    await page.locator("[data-settings-button]").click();
    await page.locator("[data-section=appearance]").click();
    await page.locator(".top .lucide-sparkles").click();
    const input = page.locator(".guide-form input");
    const guide = page.locator(".guide-body");
    await input.fill("尚未提交的提问");
    await page
      .locator("[data-interface-language]")
      .selectOption("en", { force: true });
    await expect(guide).toContainText("Local guide · Appearance");
    const title = "How do I change the theme and list layout?";
    await expect(guide).toContainText(title);
    await expect(input).toHaveValue("尚未提交的提问");
    await input.fill(title);
    await input.press("Enter");
    await expect(guide).toContainText("Open Appearance");
    await input.fill("zzzyyy");
    await input.press("Enter");
    await expect(guide.locator('[role="status"]')).toBeVisible();
    assert.equal(
      await page.evaluate(
        () => window.operations.filter((v) => v.op === "ask").length,
      ),
      0,
    );
    await checkSummaryLanguage(page, url);
  } finally {
    await page.close();
  }
}

// 切换界面语言时，优先使用匹配的摘要。旧记录只能回看，两种情况都不触发生成。
async function checkSummaryLanguage(page, url) {
  for (const legacy of [true, false]) {
    // 模拟切换前已缓存的旧索引、真实同名标题和脱敏片段。
    await page.addInitScript(() => {
      window.fixtureLabels = [
        { title: "(无主题)", missingTitle: true },
        { sender: "未填写收件人", missingRecipient: true, folder: "Drafts" },
        { title: "(无主题)" },
        { title: "QA 〔已屏蔽外链〕", titleParts: ["QA ", ""], restricted: true },
      ];
    });
    await page.goto(url);
    await page.evaluate((legacy) => {
      window.readerVersions = (legacy ? [null] : ["zh", "en", null]).map(
        (lang, i) => ({
          id: "v" + i,
          kind: "summary",
          model: "QA",
          time: 1710000000 - i,
          body: "QA summary " + (lang ?? "old"),
          summaryLanguage: lang,
        }),
      );
    }, legacy);
    await page.locator(".list .row").first().click();
    const button = (name) =>
      page.locator(".reader").getByRole("button", { name, exact: true });
    await button(legacy ? "查看摘要（历史版本）" : "查看摘要").click();
    await page
      .getByText("QA summary " + (legacy ? "old" : "zh"), { exact: true })
      .waitFor();
    await button("收起摘要").click();
    await page.locator("[data-settings-button]").click();
    await page.locator("[data-section=appearance]").click();
    await page
      .locator("[data-interface-language]")
      .selectOption("en", { force: true });
    await page.waitForFunction(() => document.documentElement.lang === "en");
    await page.locator(".settings-frame > .tools button").click();
    await button(legacy ? "View saved summary" : "Show summary").click();
    await page
      .getByText("QA summary " + (legacy ? "old" : "en"), { exact: true })
      .waitFor();
    assert.deepEqual(
      await page.evaluate(() =>
        window.operations.filter((e) =>
          ["sync", "ask", "send", "authorize"].includes(e.op),
        ),
      ),
      [],
    );
  }
}
