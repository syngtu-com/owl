// 在真实沙箱中检查旧缓存、授权图标及固定宽度邮件，不请求外部资源。@author Andersen
import assert from "node:assert/strict";

// 阅读和引用必须共用同一组隔离条件，直接读取生效的策略而非搜索正文。
export async function checkMailFrame(layout) {
  assert.equal(await layout.getAttribute("sandbox"), "");
  assert.equal(await layout.getAttribute("referrerpolicy"), "no-referrer");
  assert.equal(
    await layout.evaluate((el) => el.contentDocument === null),
    true,
  );
  const policy = await layout
    .contentFrame()
    .locator('head meta[http-equiv="Content-Security-Policy"]')
    .getAttribute("content");
  const rules = policy.split(";").map((rule) => rule.trim());
  for (const directive of [
    "default-src",
    "script-src",
    "script-src-attr",
    "worker-src",
    "connect-src",
    "object-src",
    "frame-src",
    "base-uri",
    "form-action",
  ])
    assert.ok(rules.includes(directive + " 'none'"), directive);
}

// 模拟 Rust 输出的安全标记，保留窄状态列、嵌套按钮和两种常见的旧图片槽位。
const workflow = `<style>.cta{display:inline-block;border-radius:6px;background:#1f883d;padding:12px 22px;color:white}.card{border:1px solid #ddd;border-radius:6px;padding:16px}</style>
<div style="max-width:512px;margin:auto" class="card">
<table width="100%"><tr><td style="text-align:center"><h3>Some jobs were not successful</h3>
<table cellpadding="0"><tr><td><a class="cta">View workflow run</a></td></tr></table></td></tr></table>
<table width="100%" cellpadding="6" style="text-align:left"><thead><tr><th width="20">Status</th><th width="100%">Job</th><th>Annotations</th></tr></thead>
<tr><td><img width="22" height="22" src="0.png" alt="plan"></td><td>Owl 客户端验证 / windows-x64</td><td><img style="width:16px;height:16px" src="1.png" alt="图片未加载"> 1</td></tr>
<tr><td><img width="22" height="22" src="0.png" alt=""></td><td>Owl 客户端验证 / macOS</td><td><img width="16" height="16" alt="图片未加载"> 2</td></tr></table></div>`;
// 企业通知常用固定宽度嵌套表格，标题和说明两列都必须在可见范围。
const notice = `<div style="width:640px;min-width:640px;margin:auto">
<table width="640" style="width:640px;min-width:640px;table-layout:fixed" cellspacing="0" cellpadding="0">
<tr><td colspan="2" style="background:#eef5ff;padding:12px">您还有 30 天可以使用额度。</td></tr>
<tr><td width="440" style="width:440px;padding:24px"><h2>已激活月度 Azure 额度</h2></td>
<td width="200" style="width:200px;padding:16px">你收到的费用提醒</td></tr>
<tr><td colspan="2" style="padding:12px;background:#eee"><div style="width:616px;text-align:right">Microsoft</div></td></tr></table></div>
<img data-owl-bg="1" src="2.png"><img width="1" height="1" src="3.png" alt="图片未加载">`;

// 只在本地 Vite 测试页加载实际的生产文档构造器。通过 Playwright 读取沙箱，不给邮件脚本权限。
export async function checkMailLayout(page, engine) {
  // 只传递无执行内容的离线样本。验证清洗前的文档不拥有窗口，超限时不回传 HTML。
  const result = await page.evaluate(async () => {
    const { inertFragment, maxSourceLength } =
      await import("/src/render/inert.ts");
    const { documentFor } = await import("/src/render/mail.ts");
    const { vMarkdown } = await import("/src/render/markdown.ts");
    const content = inertFragment("<b>隔离</b>");
    const host = document.createElement("article");
    vMarkdown.mounted(host, {
      value:
        "**标题** <span class='extra'>正文</span> ![示例](https://example.invalid/example.png)",
    });
    const formatted = host.innerHTML;
    const large = "<b>示例</b>" + "x".repeat(maxSourceLength);
    vMarkdown.updated(host, { value: large, oldValue: "旧内容" });
    const clean = documentFor(
      '<p>正文</p><img src="https://example.invalid/photo.png"><img src="0.png"><img src="data:image/png;base64,AAAA">',
      Object.create({ 0: "AAAA" }),
    );
    return {
      detached:
        !content.isConnected &&
        content.ownerDocument.defaultView === null &&
        content.ownerDocument !== document,
      formatted,
      textOnly: host.childElementCount === 0 && host.textContent === large,
      denied: clean.includes("<p>正文</p>") && !clean.includes("<img"),
      limited:
        documentFor(large, {}) === "" &&
        documentFor("<br>".repeat(16385), {}) === "",
    };
  });
  assert.equal(result.detached, true);
  assert.match(result.formatted, /<strong>标题<\/strong> <span>正文<\/span>/);
  assert.doesNotMatch(result.formatted, /<img|class=/);
  assert.ok(
    result.textOnly && result.denied && result.limited,
    JSON.stringify(result),
  );
  const frame = page.frameLocator("#probe");
  const create = async (html, zoom, loaded) => {
    await page.evaluate(
      async ({ html, zoom, loaded }) => {
        const { documentFor } = await import("/src/render/mail.ts");
        const probe = document.createElement("iframe");
        probe.id = "probe";
        probe.style.cssText = "width:100%;border:0;display:block;height:680px";
        probe.setAttribute("sandbox", "");
        const pixel =
          "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
        probe.srcdoc = documentFor(
          html,
          loaded ? { 0: pixel, 1: pixel } : {},
          zoom,
        );
        document.body.style.cssText = "margin:0;display:block;min-width:0";
        document.body.replaceChildren(probe);
      },
      { html, zoom, loaded },
    );
    await frame.locator("table").first().waitFor();
  };
  for (const [name, html] of [
    ["workflow", workflow],
    ["notice", notice],
  ]) {
    for (const zoom of [100, 130]) {
      await create(html, zoom, false);
      for (const width of [941, 418, 360, 320]) {
        await page.setViewportSize({ width, height: 700 });
        await page.waitForFunction(
          (w) => document.querySelector("#probe").clientWidth === w,
          width,
        );
        await frame.locator("body").evaluate(async (el, w) => {
          for (
            let i = 0;
            i < 20 && el.ownerDocument.defaultView.innerWidth !== w;
            i++
          )
            await new Promise((done) => setTimeout(done, 10));
        }, width);
        const values = await frame.locator("body").evaluate((body) => {
          const doc = body.ownerDocument;
          const w = doc.defaultView.innerWidth;
          const cta = body.querySelector(".cta")?.getBoundingClientRect();
          const icons = Array.from(
            body.querySelectorAll(
              "td img,td [role=img],td [role=presentation]",
            ),
            (el) => el.getBoundingClientRect().width,
          );
          return {
            w,
            overflow: doc.documentElement.scrollWidth - w,
            center: cta ? Math.round(cta.left + cta.width / 2 - w / 2) : 0,
            icons,
            clipped: [...body.querySelectorAll("td,th,div")].filter(
              (el) => el.getBoundingClientRect().right > w + 1,
            ).length,
          };
        });
        const label = [engine, name, zoom, width].join("-");
        if (
          process.env.OWL_LAYOUT_CAPTURE &&
          zoom === 100 &&
          [418, 941].includes(width)
        )
          await page.screenshot({
            path:
              "../target/" +
              process.env.OWL_LAYOUT_CAPTURE +
              "-" +
              label +
              ".png",
          });
        assert.ok(
          values.overflow <= 1 &&
            values.clipped === 0 &&
            Math.abs(values.center) <= 2,
          label + " " + JSON.stringify(values),
        );
        assert.equal(values.w, width);
        if (name === "workflow") {
          assert.deepEqual(
            values.icons.map((v) => Math.round((v * 100) / zoom)),
            [22, 16, 22, 16],
          );
          assert.equal(
            await frame.locator("table").first().getAttribute("width"),
            "100%",
          );
        } else
          assert.equal(
            await frame.locator("td").first().getAttribute("colspan"),
            "2",
          );
      }
    }
  }
  await create(workflow, 100, true);
  assert.equal(await frame.locator("img[src]").count(), 3);
  assert.equal(
    await frame
      .locator("img[src]")
      .first()
      .evaluate((el) => el.naturalWidth),
    1,
  );
}
