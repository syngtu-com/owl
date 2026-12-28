// 逐页检查设置表单的尺寸、横向越界、键盘焦点与撤销。仅使用模拟宿主。@author Andersen
import assert from "node:assert/strict";
// 防止通用表单高度覆盖开关，造成轨道与圆点错位。
export async function checkSwitchGeometry(page, scope) {
  const invalid = await page
    .locator(scope + " input[role=switch]:visible")
    .evaluateAll((items) =>
      items
        .filter((el) => el.offsetWidth !== 35 || el.offsetHeight !== 20)
        .map((el) => [
          el.getAttribute("aria-label"),
          el.offsetWidth,
          el.offsetHeight,
        ]),
    );
  assert.deepEqual(invalid, [], scope + " 开关尺寸");
}
// 页面与子页均通过真实导航进入。标志控件在异步加载后才出现。
const pages = {
  accounts: { "": ".mail-badge" },
  ai: {
    ai: ".primary",
    translation: "#glossary",
    usage: "[data-total-tokens]",
    calls: ".activity input",
  },
  rules: { "": ".rule-line" },
  permissions: {
    permissions: ".permission-title",
    data: "[data-save-decisions]",
    privacy: "input[role=switch]",
    check: ".simulation",
    approvals: ".control",
    execution: ".activity input",
  },
  credentials: { "": ".vault-notes" },
  storage: {
    storage: ".usage-overview",
    mailboxes: "[data-subpage=manual]",
    auto: "[data-picture-cap]",
    location: ".storage-paths",
    retention: "[data-retention]",
  },
  safety: { "": ".rule-line" },
  notifications: { "": "[data-notice=mail]" },
  proxy: { "": "[data-proxy-save]" },
  appearance: { "": ".chosen" },
  activity: {
    all: ".activity",
    runs: ".activity",
    audit: ".activity",
    calls: ".activity",
    logs: ".activity",
  },
  about: { "": ".version-check" },
};
// 检查内容列和控件在同一个 CSS 坐标系内，避免仅靠截图主观判断。
export async function checkSettings(page, capture) {
  const nav = (id) => page.locator("[data-section=" + id + "]");
  const tab = (id) => page.locator("button[data-subpage=" + id + "]");
  // 搜索仅定位。新打开、再次进入设置以及同一页内切换，都必须可用。
  const finder = page.locator(".pref-finder input");
  async function findSetting(name) {
    await page.keyboard.press("Control+f");
    assert.ok(await finder.evaluate((e) => document.activeElement === e));
    await finder.fill(name);
    await page.locator("#setting-hit-0").waitFor();
  }
  await findSetting("术语");
  await finder.press("Enter");
  await page.locator("#glossary").waitFor();
  const terms = page.locator("#glossary");
  const saved = await terms.inputValue();
  await terms.fill(
    Array.from({ length: 33 }, (_, i) => "词" + i + "=Term" + i).join("；"),
  );
  await page.locator("#glossary-limit").waitFor();
  assert.ok(
    await page
      .getByRole("button", { name: "保存设置", exact: true })
      .isDisabled(),
  );
  await page.getByRole("button", { name: "撤销更改", exact: true }).click();
  assert.equal(await terms.inputValue(), saved);
  await findSetting("日志");
  await finder.press("ArrowDown");
  assert.equal(
    await finder.getAttribute("aria-activedescendant"),
    "setting-hit-1",
  );
  await capture("settings-search");
  await finder.press("Escape");
  await page.locator("#glossary").waitFor();
  assert.equal(await page.locator("#setting-results").count(), 0);
  await findSetting("日志保留");
  await page.locator("#setting-hit-0").click();
  await page.locator("[data-retention]").waitFor();
  // 常用期限和自定义输入共用一个值。取消菜单或撤销修改均不得执行清理。
  const days = page.locator("#retention-days");
  const presets = page.locator("[data-period-options]");
  assert.equal(await days.inputValue(), "30");
  assert.equal(await page.locator(".retention select").count(), 0);
  await presets.press("ArrowDown");
  await page.locator('[data-period="30"][aria-checked=true]').waitFor();
  await page.keyboard.press("Escape");
  assert.ok(await presets.evaluate((el) => el === document.activeElement));
  await presets.click();
  await page.locator('[data-period="7"]').click();
  assert.equal(await days.inputValue(), "7");
  await page.locator(".retention .threshold").waitFor();
  assert.ok(await page.locator("[data-clear-finished]").isDisabled());
  await days.fill("3651");
  assert.ok(await page.locator("[data-retention]").isDisabled());
  await page.locator("[data-undo-retention]").click();
  assert.equal(await days.inputValue(), "30");
  assert.ok(await page.locator("[data-clear-finished]").isEnabled());
  // 防护和后续整理的编辑入口分开。中文和英文检索均不得出现两处垃圾过滤开关。
  for (const term of ["垃圾邮件过滤", "反垃圾", "Spam", "junk filter"]) {
    await findSetting(term);
    assert.deepEqual(
      await page
        .locator("#setting-results [role=option] .grow")
        .allTextContents(),
      ["安全防护"],
    );
    await finder.press("Enter");
    await nav("safety").and(page.locator(".active")).waitFor();
    await page.locator(".settings [data-rule=spam]").waitFor();
    assert.equal(await page.locator("[data-save-rules]").count(), 0);
  }
  await findSetting("发票");
  await finder.press("Enter");
  await page.locator(".settings [data-rule=invoice]").waitFor();
  assert.equal(await page.locator(".settings [data-rule=spam]").count(), 0);
  for (const label of ["定时报告", "执行策略"]) {
    await findSetting(label);
    await finder.press("Enter");
    await page
      .locator(".settings .subnav button.active")
      .filter({ hasText: label })
      .waitFor();
  }
  await checkDockedSettings(page, capture);
  await checkFirstClick(page);
  const spill = [];
  let visits = 0,
    menus = 0;
  for (const width of [1320, 800]) {
    await page.setViewportSize({ width, height: 820 });
    for (const [id, children] of Object.entries(pages)) {
      await nav(id).click();
      await page.locator("[data-section=" + id + "].active").waitFor();
      for (const [sub, selector] of Object.entries(children)) {
        if (sub) await tab(sub).click();
        await page
          .locator(".settings " + selector)
          .first()
          .waitFor();
        // 紧凑与宽屏都必须为图标、文字和右侧控件留出足够内边距。
        const gaps = await page
          .locator(".settings .panel.pref-rows:visible")
          .evaluateAll((groups) =>
            groups.map((group) => {
              const style = getComputedStyle(group);
              return Math.min(
                parseFloat(style.paddingLeft),
                parseFloat(style.paddingRight),
              );
            }),
          );
        if (id === "credentials") assert.ok(gaps.length > 0);
        if (id === "proxy") {
          assert.ok(await page.locator("[data-proxy-save]").isDisabled());
          await page.locator("[data-proxy-mode=Vpn]").click();
          await page
            .getByText("共享勾选在 VPN 模式下不生效", { exact: false })
            .waitFor();
          await page.locator("[data-proxy-reset]").click();
          assert.ok(await page.locator("[data-proxy-save]").isDisabled());
        }
        if (sub === "privacy") {
          assert.ok(
            await page
              .locator(".control .panel.rows > small")
              .last()
              .evaluate((el) => {
                const style = getComputedStyle(el);
                return (
                  style.display === "block" &&
                  parseFloat(style.paddingTop) >= 8 &&
                  parseFloat(style.paddingBottom) >= 8
                );
              }),
          );
        }
        assert.ok(
          gaps.every((x) => x >= 12),
          id + " 分组边距 " + gaps,
        );
        await checkSwitchGeometry(page, ".settings");
        visits++;
        const label = [id, sub, width].join("-");
        // 每个可见单选框都要可打开、定位于窗口内，并能无副作用地取消。
        for (const box of await page
          .locator(".settings select:visible:enabled")
          .all()) {
          if (!(await box.locator("option").count())) continue;
          menus++;
          const before = await box.evaluate((el) => el.selectedIndex);
          await box.focus();
          await page.keyboard.press("ArrowDown");
          const layer = page.locator("#owl-choices");
          await layer.waitFor({ timeout: 2000 });
          assert.ok(
            await layer.evaluate((el) => {
              const b = el.getBoundingClientRect();
              return (
                b.left >= 0 &&
                b.top >= 0 &&
                b.right <= innerWidth + 1 &&
                b.bottom <= innerHeight + 1
              );
            }),
            label,
          );
          await page.keyboard.press("End");
          await page.keyboard.press("Escape");
          assert.equal(await layer.count(), 0, label);
          assert.equal(
            await box.evaluate((el) => el.selectedIndex),
            before,
            label,
          );
        }
        const geometry = await page.locator(".settings").evaluate((el) => {
          const parent = el.parentElement;
          const title = el.querySelector("h2").getBoundingClientRect();
          const nav = Array.from(document.querySelectorAll("[data-section]"));
          const buttons = Array.from(
            el.querySelectorAll(
              ".subnav button, :scope > .bar:first-child button",
            ),
          );
          return {
            spill: Array.from(el.querySelectorAll("button:not(.skin)"))
              .filter(
                (b) =>
                  b.offsetWidth &&
                  (b.scrollWidth > b.clientWidth + 2 || b.offsetHeight > 40),
              )
              .map(
                (b) =>
                  b.textContent.trim().slice(0, 12) +
                  " " +
                  b.offsetWidth +
                  "x" +
                  b.offsetHeight,
              ),
            overflow: parent.scrollWidth - parent.clientWidth,
            icons: nav.every(
              (n) =>
                n.querySelector("svg")?.getBoundingClientRect().width === 16,
            ),
            height: buttons
              .filter((b) => b.offsetWidth)
              .map((b) => b.offsetHeight),
            top: Math.round(
              title.top - parent.getBoundingClientRect().top + parent.scrollTop,
            ),
            width: el.clientWidth,
          };
        });
        assert.ok(
          geometry.overflow <= 1,
          label + " horizontal overflow " + geometry.overflow,
        );
        if (geometry.spill.length) spill.push([label, geometry.spill]);
        assert.ok(geometry.icons, label + " nav icons");
        assert.ok(
          geometry.height.every((n) => n >= 30),
          label + " targets",
        );
        assert.ok(
          geometry.top >= 20 && geometry.top < 50,
          label + " title position " + geometry.top,
        );
        assert.ok(geometry.width <= 868, label + " content width");
        await capture(
          (width === 1320 ? "page-" : "narrow-") + id + (sub ? "-" + sub : ""),
        );
      }
    }
  }
  await page.setViewportSize({ width: 1320, height: 820 });
  assert.deepEqual(spill, []);
  await nav("ai").click();
  await tab("usage").click();
  const limits = page.locator("[data-limit]");
  await page.locator("[data-total-tokens]").waitFor();
  const total = page.locator("[data-total-tokens] abbr");
  assert.equal(await total.innerText(), "243.1K");
  assert.equal(await total.getAttribute("title"), "243,098");
  assert.equal(await total.getAttribute("aria-label"), "243,098");
  assert.deepEqual(await page.locator(".token-count abbr").allTextContents(), [
    "243.1K",
    "172.4K",
    "70.69K",
  ]);
  assert.equal(
    await page.locator(".usage-remaining abbr").innerText(),
    "243.1K",
  );
  await limits.nth(3).fill("243099");
  assert.match(
    await page.locator(".usage-remaining").nth(3).innerText(),
    /接近上限/,
  );
  await limits.nth(3).fill("243098");
  assert.match(
    await page.locator(".usage-remaining").nth(3).innerText(),
    /已达上限/,
  );
  await page.locator("[data-budget-undo]").click();
  assert.equal(await page.locator(".key-usage").count(), 1);
  assert.deepEqual(
    await limits.evaluateAll((nodes) => nodes.map((n) => n.offsetWidth)),
    [148, 148, 148, 148],
  );
  assert.equal(await limits.first().inputValue(), "");
  await page.locator("[data-budget-scope]").selectOption("sample-key");
  await page.waitForFunction(
    () => document.querySelector("[data-limit]")?.value === "120",
  );
  assert.equal(await page.locator("[data-warning]").inputValue(), "75");
  await capture("usage-key");
  await page.locator("[data-budget-scope]").selectOption("");
  await page.waitForFunction(
    () => document.querySelector("[data-limit]")?.value === "",
  );
  await limits.first().fill("-1");
  assert.ok(await page.locator("[data-budget]").isDisabled());
  await limits.first().fill("15");
  assert.ok(await page.locator("[data-budget]").isEnabled());
  await page.locator("[data-budget-undo]").click();
  assert.equal(await limits.first().inputValue(), "");
  await tab("translation").click();
  await page.locator("[data-style=Technical]").click();
  await page.locator("#glossary").fill("Support=支持");
  await page.locator("#glossary").fill("");
  await page.locator("[data-style=Auto]").click();
  await tab("ai").click();
  await nav("ai").click();
  console.log("设置页面检查次数", visits, "下拉展开与取消次数", menus);
  const editors = page.locator(".key-list [title=编辑密钥]");
  await editors.last().click();
  assert.equal(
    await page.locator(".model-editor input[type=password]").inputValue(),
    "",
  );
  assert.equal(
    await page.locator(".model-editor input").first().inputValue(),
    "备用连接",
  );
  await page.locator(".model-editor input").first().fill("未保存修改");
  await page.locator(".model-editor .lucide-x").click();
  assert.equal(
    await page.locator(".key-list").getByText("未保存修改").count(),
    0,
  );
  await editors.first().click();
  assert.equal(
    await page.locator(".model-editor input[type=password]").inputValue(),
    "",
  );
  assert.equal(await page.locator(".model-editor [data-standby]").count(), 0);
  await capture("edit-active");
  await page.locator(".model-editor .lucide-x").click();
  await page.locator(".settings .primary").click();
  const fields = page.locator(".model-editor label :is(input,select)");
  await fields.first().waitFor();
  assert.equal(await fields.count(), 5);
  const positions = await fields.evaluateAll((items) =>
    items.map((el) => el.getBoundingClientRect().left),
  );
  assert.ok(Math.max(...positions) - Math.min(...positions) < 1);
  await capture("model-editor");
  const menu = page.locator("[data-providers]");
  await menu.click();
  const entries = page.locator("#owl-choices [role=option]");
  await entries.nth(2).hover();
  assert.equal(await entries.count(), 5);
  assert.equal(await entries.locator(".provider-mark").count(), 4);
  assert.equal(await entries.locator(".lucide-check").count(), 1);
  await capture("provider-menu");
  await page.keyboard.press("Escape");
  assert.equal(await menu.inputValue(), "0");
  await menu.click();
  await fields.first().click();
  assert.equal(await entries.count(), 0);
  await fields.nth(3).fill("discard-me");
  await menu.focus();
  await page.keyboard.press("Enter");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  assert.equal(await menu.inputValue(), "1");
  assert.equal(await fields.nth(3).inputValue(), "");
  assert.equal(await fields.last().inputValue(), "deepseek-flash");
  await page
    .locator(".model-editor input[type=password]")
    .fill("offline-dummy");
  await page.locator("[data-catalog]").click();
  await page.locator(".catalog-item").first().waitFor();
  assert.equal(await page.locator(".catalog-item").count(), 5);
  await capture("model-catalog");
  await page.getByRole("button", { name: "下一页模型" }).click();
  assert.equal(await page.locator(".catalog-item").count(), 5);
  await page.getByRole("button", { name: "下一页模型" }).click();
  assert.equal(await page.locator(".catalog-item").count(), 1);
  assert.ok(
    await page.getByRole("button", { name: "下一页模型" }).isDisabled(),
  );
  await page.getByRole("button", { name: "上一页模型" }).click();
  assert.equal(await page.locator(".catalog-item").count(), 5);
  await page.getByPlaceholder("搜索模型").fill("model-10");
  await page.locator(".catalog-item").click();
  assert.equal(
    await page.locator(".model-editor label input").last().inputValue(),
    "qa-model-10",
  );
  await page.evaluate(() => {
    window.pendingTest = true;
  });
  await page.locator("[data-test-key]").click();
  await page.locator("[data-cancel-model]").click();
  await page.locator("[data-cancel-model]").waitFor({ state: "detached" });
  assert.ok(
    await page.evaluate(
      () =>
        window.operations.find((v) => v.op === "stopModel")?.input.ticket ===
        window.operations.find((v) => v.input?.action === "modelTest")?.input
          .ticket,
    ),
  );
  await page.locator("[data-test-key]").click();
  await page.getByText("连接成功，尚未保存更改。").waitFor();
  await page.locator(".model-editor .lucide-x").click();
  await page.locator(".settings .primary").click();
  assert.equal(
    await page.locator(".model-editor input[type=password]").inputValue(),
    "",
  );
  await tab("calls").click();
  await page.getByText(/qa-run-1/).waitFor();
  await page
    .locator(".call-history")
    .getByText(/连接超时/)
    .waitFor();
  await capture("call-history");
  const state = page.locator(".activity select").last();
  await state.click();
  await page
    .locator("#owl-choices")
    .getByRole("option", { name: "失败", exact: true })
    .click();
  assert.equal(await page.locator(".call-history .ruled-title").count(), 1);
  await page.getByText("存储管理", { exact: true }).click();
  await page.locator(".usage-overview").waitFor();
  await nav("permissions").click();
  await tab("execution").click();
  const runs = page.locator(".activity details");
  await runs.nth(2).waitFor();
  await runs.first().locator("summary").click();
  await runs.nth(1).locator("summary").click();
  assert.equal(await page.locator(".execution-list details[open]").count(), 1);
  const tones = await runs
    .nth(1)
    .locator(".run-state")
    .evaluateAll((els) => els.map((el) => getComputedStyle(el).color));
  assert.equal(tones.length, 4);
  assert.equal(tones[0], tones[3]);
  assert.equal(new Set(tones).size, 3);
  assert.notEqual(
    tones[0],
    await runs
      .first()
      .locator(".execution-row .run-state")
      .evaluate((el) => getComputedStyle(el).color),
  );
  assert.equal(await runs.locator("[data-resolve=retry]").count(), 1);
  assert.equal(await runs.locator("[data-resolve=finish]").count(), 2);
  assert.equal(await runs.nth(1).locator("[data-resolve=retry]").count(), 0);
  assert.ok(
    await runs
      .nth(1)
      .locator(".run-step")
      .evaluateAll((rows) =>
        rows.every(
          (row) =>
            row.children[0].getBoundingClientRect().right + 4 <=
            row.children[1].getBoundingClientRect().left,
        ),
      ),
  );
  await capture("execution-detail");
  await tab("permissions").click();
  const toggle = page.locator(".permission-title").first();
  await toggle.focus();
  await page.keyboard.press("Space");
  assert.equal(await toggle.getAttribute("aria-expanded"), "false");
  await page.keyboard.press("Enter");
  const decision = page.locator(".permission-card select").first();
  const color = (el) => getComputedStyle(el).color;
  const denyColor = await decision.evaluate(color);
  await decision.click();
  const modes = page.locator(".choice-layer [data-level]");
  await modes.first().waitFor();
  const menuColors = await modes.evaluateAll((items) =>
    items.map((el) => getComputedStyle(el).color),
  );
  assert.equal(new Set(menuColors).size, 3);
  await capture("permission-colors");
  await page.keyboard.press("Escape");
  await decision.selectOption("ask");
  assert.notEqual(await decision.evaluate(color), denyColor);
  assert.ok(await page.locator("[data-save-decisions]").isEnabled());
  await page.locator("[data-discard-decisions]").click();
  assert.equal(await decision.inputValue(), "deny");
  await tab("data").click();
  assert.equal(await page.locator(".permission-card select").count(), 1);
  await page.locator(".permission-card select").selectOption("ask");
  await page.locator("[data-save-decisions]").click();
  await page.waitForFunction(() =>
    window.operations.some(
      (v) =>
        v.op === "settings" &&
        v.input.action === "decisions" &&
        v.input.value[0].id === "read" &&
        v.input.value[0].next === "ask",
    ),
  );
  await nav("storage").click();
  await tab("auto").click();
  const cap = page.locator("[data-picture-cap]");
  assert.equal(await cap.inputValue(), "256");
  await cap.selectOption("0");
  assert.equal(await page.locator("[data-picture-days]").count(), 0);
  assert.match(await cap.locator("option:checked").innerText(), /关闭/);
  await page.locator("[data-maintenance-reset]").click();
  assert.equal(await cap.inputValue(), "256");
  assert.ok(await page.locator("[data-maintenance-save]").isDisabled());
  await nav("accounts").click();
  await page.locator(".settings .lucide-ellipsis").click();
  // WebKit 曾在按下时聚焦外层滚动区，先关闭菜单，松手又误点下层。
  const linkAction = page.getByText("操作联动", { exact: true });
  await linkAction.hover();
  await page.mouse.down();
  assert.ok(
    await linkAction.evaluate(
      (el) => document.activeElement === el && el.closest("details").open,
    ),
  );
  await page.mouse.up();
  const master = page.locator("[data-link-master]");
  assert.ok(await page.locator("[data-save-links]").isDisabled());
  assert.equal(
    await page.locator(".link-rows [role=switch]:disabled").count(),
    5,
  );
  await master.check();
  assert.ok(await page.locator("[data-save-links]").isEnabled());
  assert.equal(await page.locator(".link-rows label").count(), 1);
  await page.locator(".link-rows [role=switch]").nth(1).check();
  assert.equal(await page.locator(".link-rows label").count(), 2);
  for (const width of [800, 1320]) {
    await page.setViewportSize({ width, height: 820 });
    const button = await page.locator("[data-save-links]").boundingBox();
    assert.ok(button.width >= 75 && button.height >= 30 && button.height <= 34);
    assert.equal(
      await page
        .locator(".settings")
        .evaluate(
          (e) => e.parentElement.scrollWidth - e.parentElement.clientWidth,
        ),
      0,
    );
  }
  await capture("account-link");
  await master.uncheck();
  assert.equal(await page.locator(".link-rows label").count(), 0);
  await page.locator("[data-close-links]").click();
  assert.equal(
    await page.evaluate(
      () =>
        window.operations.filter(
          (v) => v.op === "account" && v.input.action === "link",
        ).length,
    ),
    0,
  );
}

// 同一宿主下覆盖助手侧停、下停及设置窄栏；使用真实导航与页内控件，不修改数据。
async function checkDockedSettings(page, capture) {
  const previous = page.viewportSize();
  const toggle = page.locator(".top > button .lucide-sparkles");
  await toggle.click();
  await page.locator(".assistant:visible").waitFor();
  for (const [width, height] of [
    [800, 500],
    [940, 680],
    [1121, 545],
  ]) {
    await page.setViewportSize({ width, height });
    for (const [id, children] of Object.entries(pages)) {
      await page.locator("[data-section=" + id + "]").click();
      for (const [sub, selector] of Object.entries(children)) {
        if (sub) await page.locator("button[data-subpage=" + sub + "]").click();
        await page
          .locator(".settings " + selector)
          .first()
          .waitFor();
        const result = await page.locator(".settings-pane").evaluate((el) => {
          const { width, height, right, bottom } = el.getBoundingClientRect();
          const dock = document
            .querySelector(".assistant")
            .getBoundingClientRect();
          return {
            width,
            height,
            overflow: el.scrollWidth - el.clientWidth,
            overlap: right > dock.left + 1 && bottom > dock.top + 1,
          };
        });
        assert.ok(
          result.width >= 380 &&
            result.height > 180 &&
            result.overflow <= 1 &&
            !result.overlap,
          [id, sub, width, height, JSON.stringify(result)].join(" "),
        );
        if (width === 800 && id === "ai" && sub === "usage")
          await capture("settings-docked-usage");
      }
    }
  }
  await toggle.click();
  await page.setViewportSize(previous);
}

// 将数据返回时机固定在按下与松开之间，不能依靠第二次点击或固定延时让测试通过。
async function checkFirstClick(page) {
  const previous = page.viewportSize();
  await page.setViewportSize({ width: 800, height: 500 });
  await page.evaluate(() => {
    const driver = window.__TAURI_INTERNALS__;
    const invoke = driver.invoke;
    const gate = (window.settingsGate = {
      restore: () => {
        driver.invoke = invoke;
      },
    });
    driver.invoke = async (cmd, request) => {
      if (
        request?.op === "config" &&
        gate.page &&
        request.input?.page === gate.page
      ) {
        gate.page = "";
        await new Promise((resolve) => {
          gate.resume = () => {
            delete gate.resume;
            resolve();
          };
        });
      }
      return invoke.call(driver, cmd, request);
    };
  });
  const hold = (id) =>
    page.evaluate((id) => (window.settingsGate.page = id), id);
  const resume = () => page.evaluate(() => window.settingsGate.resume());
  const ready = () => page.waitForFunction(() => !!window.settingsGate.resume);
  try {
    for (const [id, tab] of [
      ["ai", "translation"],
      ["activity", "runs"],
    ]) {
      await hold(id);
      await page.locator("[data-section=" + id + "]").click();
      await ready();
      const target = page.locator("button[data-subpage=" + tab + "]");
      await target.hover();
      const before = await target.boundingBox();
      await page.mouse.down();
      await resume();
      await page.locator(".settings .pinned-results").first().waitFor();
      const after = await target.boundingBox();
      await page.mouse.up();
      assert.ok(Math.abs(after.y - before.y) < 1, tab + " moved on load");
      assert.equal(
        await target.getAttribute("aria-pressed"),
        "true",
        tab + " first click",
      );
    }
    // 刷新日志会重写时间范围的相同 value。选择器应保持打开，真正改变选项则关闭。
    const loaded = page.locator('.activity[aria-busy="false"]');
    await loaded.waitFor();
    await hold("activity");
    await page.locator("button[data-subpage=logs]").click();
    await ready();
    const range = page.locator(".activity select").first();
    await range.click();
    const list = page.locator("#owl-choices");
    await list.waitFor();
    await resume();
    await loaded.waitFor();
    assert.ok(await list.isVisible());
    await range.evaluate((el) =>
      el.parentElement.dispatchEvent(new Event("scroll")),
    );
    assert.ok(await list.isVisible());
    await range.evaluate((el) => (el.options[1].value = "changed"));
    await list.waitFor({ state: "detached" });
  } finally {
    await page.evaluate(() => {
      window.settingsGate.resume?.();
      window.settingsGate.restore();
      delete window.settingsGate;
    });
    await page.setViewportSize(previous);
  }
}
