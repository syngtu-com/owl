// @author Andersen
// 复现同步期间打开版本页、安装前再次同步和取消确认。全程使用本地模拟宿主。
import { expect } from "@playwright/test";

// 只接受回环预览资源，核对安装请求次数，不发起下载。
export async function checkUpdate(browser, url, hostScript) {
  const page = await browser.newPage({ viewport: { width: 800, height: 650 } });
  try {
    page.setDefaultTimeout(5000);
    await page.route("**/*", (route) =>
      new URL(route.request().url()).hostname === "127.0.0.1"
        ? route.continue()
        : route.abort(),
    );
    await page.addInitScript(...hostScript);
    await page.addInitScript(() => {
      window.statusFixture = {
        update: "2.0.4",
        checked: true,
        syncing: true,
        updateBlock: "error.updateSync",
      };
    });
    await page.goto(url);
    await page.locator("footer.bar").getByText("2.0.4").click();
    const install = page.locator(".version-check button.primary");
    const status = page.locator("#update-status");
    const checks = () =>
      page.evaluate(() =>
        window.operations
          .filter((v) => v.op === "upgrade")
          .map((v) => v.input.install),
      );
    await expect(install).toBeDisabled();
    await expect(status).toContainText("正在同步邮件");
    await page.locator(".version-check button.outline").click();
    await expect.poll(checks).toEqual([false]);
    await expect(install).toBeDisabled();

    // 让同步自行结束。不点击底栏关闭按钮，也不能自动发起安装。
    await page.evaluate(() => {
      window.statusFixture.syncing = false;
      window.statusFixture.updateBlock = null;
      window.syncAtInstall = true;
    });
    await expect(install).toBeEnabled();
    expect(await checks()).toEqual([false]);
    await install.click();
    await expect(status).toContainText("正在同步邮件");
    await expect(install).toBeDisabled();
    await expect(page.locator("footer .status-error")).toHaveCount(0);
    await page.evaluate(() => {
      window.statusFixture.syncing = false;
      window.statusFixture.updateBlock = null;
    });
    await expect(install).toBeEnabled();
    await expect(status).toContainText("重新点击");
    expect(await checks()).toEqual([false, true]);
    await install.click();
    await expect(install).toBeEnabled();
    await expect(page.locator("footer .status-error")).toHaveCount(0);
    expect(await checks()).toEqual([false, true, true]);

    await page.locator("[data-section=appearance]").click();
    await page
      .locator("[data-interface-language]")
      .selectOption("en", { force: true });
    await expect(page.locator("html")).toHaveAttribute("lang", "en");
    await page.locator("[data-section=about]").click();
    for (const [code, text] of [
      ["error.draft", "Save and close the draft"],
      ["error.updateSettings", "Save or discard"],
      ["error.updateSync", "Mail is syncing"],
    ]) {
      await page.evaluate((reason) => {
        window.statusFixture.updateBlock = reason;
        window.statusFixture.syncing = reason === "error.updateSync";
      }, code);
      await expect(status).toContainText(text);
      await expect(install).toBeDisabled();
    }
    expect(await checks()).toEqual([false, true, true]);
  } finally {
    await page.close();
  }
}
