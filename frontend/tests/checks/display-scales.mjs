// 用相同物理像素验证不同桌面缩放，模拟 WebView，不代替真实显示器验收。@author Andersen
import assert from "node:assert/strict";

export async function checkDisplayScales(browser, engine, url, hostScript) {
  for (const scale of [1, 1.25, 1.5, 2]) {
    const page = await browser.newPage({
      viewport: { width: 3840 / scale, height: 2160 / scale },
      deviceScaleFactor: scale,
    });
    try {
      page.setDefaultTimeout(5500);
      await page.route("**/*", (route) =>
        new URL(route.request().url()).origin === new URL(url).origin
          ? route.continue()
          : route.abort(),
      );
      await page.addInitScript(...hostScript);
      await page.goto(url + (scale === 2 ? "?mac-layout" : ""));
      await page.locator(".list .row").first().waitFor();
      const metrics = await page.evaluate(() => {
        const main = document.querySelector("main");
        const side = document.querySelector(".sidebar");
        const icon = side.querySelector("svg.lucide");
        return {
          dpr: devicePixelRatio,
          zoom: window.visualViewport.scale,
          transform: getComputedStyle(main).transform,
          overflow: document.documentElement.scrollWidth - innerWidth,
          border: getComputedStyle(side).borderRightWidth,
          text: parseFloat(
            getComputedStyle(document.querySelector(".list .row")).fontSize,
          ),
          stroke: parseFloat(getComputedStyle(icon).strokeWidth),
        };
      });
      assert.equal(metrics.dpr, scale);
      assert.equal(metrics.zoom, 1);
      assert.equal(metrics.transform, "none");
      assert.equal(metrics.overflow, 0);
      assert.ok(parseFloat(metrics.border) > 0);
      assert.ok(metrics.text >= 13);
      assert.equal(metrics.stroke, scale < 1.5 ? 2 : 1.8);
      const png = await page.screenshot({
        scale: "device",
        ...(process.env.OWL_PREVIEW && {
          path: `../target/parity-4k-${engine}-${scale}.png`,
        }),
      });
      assert.equal(png.readUInt32BE(16), 3840);
      assert.equal(png.readUInt32BE(20), 2160);
      await page.locator("[data-folder=Security]").click();
      await page.getByRole("button", { name: "沙箱说明" }).click();
      const dialog = page.getByRole("dialog", { name: "邮件沙箱" });
      await dialog.waitFor();
      assert.ok(
        await dialog.evaluate((node) => node.scrollWidth <= node.clientWidth),
      );
      await page.keyboard.press("Escape");
      await dialog.waitFor({ state: "hidden" });
      await page.emulateMedia({ contrast: "more" });
      const contrast = await page.locator("main").evaluate((main) => {
        const style = getComputedStyle(main);
        return ["--line", "--outline", "--soft", "--text"].map((role) =>
          style.getPropertyValue(role).trim(),
        );
      });
      assert.ok(contrast.every(Boolean));
      assert.equal(contrast[0], contrast[1]);
      assert.equal(contrast[2], contrast[3]);
      console.log(engine, "3840×2160", scale * 100, "%");
    } finally {
      await page.close();
    }
  }
}
