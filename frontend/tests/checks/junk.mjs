// @author Andersen
// 复用离线邮件，故意返回获准的图片和富文本，验证垃圾邮件仍不触发加载和写回。
import { expect } from "@playwright/test";

// 分别验证垃圾箱未读、实际分类来源、已删除中的保护及普通邮件的打开即读。
export async function checkJunk(browser, url, hostScript) {
  const page = await browser.newPage({
    viewport: { width: 1120, height: 750 },
  });
  const failures = [];
  try {
    page.setDefaultTimeout(5000);
    page.on("pageerror", (error) => failures.push(error.message));
    await page.route("**/*", (route) => {
      if (new URL(route.request().url()).hostname === "127.0.0.1")
        return route.continue();
      failures.push(route.request().url());
      return route.abort();
    });
    await page.addInitScript(...hostScript);
    await page.goto(url);
    const first = page.locator('[data-mail-index="0"]');
    await first.waitFor();
    await page.evaluate(() => {
      const host = window.__TAURI_INTERNALS__;
      const invoke = host.invoke;
      window.operations = [];
      let unread = true;
      host.invoke = async (cmd, request) => {
        const result = await invoke(cmd, request);
        const { op, input } = request;
        if (op === "mutate" && input.action === "seen") unread = !input.value;
        if (op === "read")
          return {
            ...result,
            spamSource: { Spam: "server", other: "ai", Trash: "manual" }[
              input.id
            ],
            reason: input.id === "other" ? "QA risk" : null,
            serverReadOnly: input.id === "Spam",
          };
        if (op !== "list") return result;
        // 同步后选中行已经移出当前目录，其余邮件仍存在。
        if (window.movedToJunk && input.folder === "Inbox")
          return {
            ...result,
            rows: [
              { ...result.rows[0], id: "replacement", title: "QA replacement" },
            ],
            total: 1,
            position: null,
            focusFolder: null,
          };
        const { folder } = input;
        const rows = result.rows
          .slice(0, folder === "Spam" ? 2 : 1)
          .map((r, i) => ({
            ...r,
            id: i ? "other" : folder,
            title: folder + " " + i,
            folder,
            unread: !i && (folder !== "Spam" || unread),
            junk: folder === "Trash",
          }));
        return {
          rows,
          total: rows.length,
          counts: { Inbox: 1, Unread: 1, Spam: 2, SpamUnread: unread ? 1 : 0 },
        };
      };
    });
    const folder = (id) => page.locator("nav [data-folder=" + id + "]");
    const junk = folder("Spam");
    await junk.click();
    await expect(junk.locator("small")).toHaveText("1");
    await expect(junk).toHaveAttribute("aria-description", "垃圾箱 · 1 封未读");
    await expect(first).toContainText("Spam 0");
    await first.press("Enter");
    const notice = page.locator(".safety-notice");
    await expect(notice).toContainText("来自邮箱服务商的垃圾邮件文件夹");
    await expect(notice).toContainText("更改仅保存在本机");
    await expect(notice.locator("button")).toHaveText("移到本机收件箱");
    await expect(first).toHaveClass(/\bunread\b/);
    await expect(
      page.locator(".message iframe, .remote-images, .message .quick"),
    ).toHaveCount(0);
    await page.locator("[data-settings-button]").click();
    await page.locator("[data-section=appearance]").click();
    await page
      .locator("[data-interface-language]")
      .selectOption("en", { force: true });
    await page.locator(".settings-frame > .tools button").click();
    await expect(junk).toHaveAttribute("title", "Junk · 1 unread");
    await page.setViewportSize({ width: 800, height: 650 });
    await expect(notice).toContainText(
      "From your email provider’s junk folder",
    );
    await expect(notice).toContainText("Changes stay on this device");
    await expect(notice.locator("button")).toHaveText("Move to local inbox");
    expect(
      await notice.evaluate((node) => node.scrollWidth <= node.clientWidth),
    ).toBe(true);
    const actions = () =>
      page.evaluate(() =>
        window.operations
          .filter((v) => ["mutate", "images", "ask"].includes(v.op))
          .map((v) =>
            v.op === "mutate" ? [v.input.id, v.input.action] : v.op,
          ),
      );
    expect(await actions()).toEqual([]);
    await page.locator(".read-state[title='Mark read']").click();
    await expect(junk.locator("small")).toHaveCount(0);
    await expect(folder("Unread").locator("small")).toHaveText("1");
    await page.locator('[data-mail-index="1"]').click();
    await expect(notice).toContainText("Marked as junk by Owl AI");
    await expect(notice).toContainText("QA risk");
    await expect(notice.locator("button")).toHaveText("Move to inbox");
    await folder("Trash").click();
    await expect(first).toContainText("Trash 0");
    await first.click();
    await expect(notice).toContainText("Manually marked as junk in Owl");
    await expect(notice).not.toContainText("Changes stay on this device");
    expect(await actions()).toEqual([["Spam", "seen"]]);
    await folder("Inbox").click();
    await expect(first).toContainText("Inbox 0");
    await first.click();
    await expect.poll(actions).toContainEqual(["Inbox", "opened"]);
    await expect(page.locator(".read-state")).toHaveCount(1);
    await page.evaluate(() => {
      window.movedToJunk = true;
      window.revision = (window.revision ?? 1) + 1;
    });
    await expect(first).toContainText("QA replacement");
    await expect(page.locator(".read-state")).toHaveCount(0);
    expect(failures).toEqual([]);
  } finally {
    await page.close();
  }
}
