// 防止业务页面重新进入公共组件，或让邮件、Markdown 渲染层取得宿主调用能力。@author Andersen
import { test } from "node:test";
import assert from "node:assert/strict";
import { readdir, readFile } from "node:fs/promises";
import { posix } from "node:path";
import ts from "typescript";
import { parse } from "vue/compiler-sfc";

// 统一为仓库相对路径，兼容 Windows 路径分隔符与 Vue 的两个脚本块。
async function imports(file) {
  const source = await readFile("src/" + file, "utf8");
  let code = source;
  if (file.endsWith(".vue")) {
    const { descriptor, errors } = parse(source, { filename: file });
    assert.deepEqual(errors, []);
    code = [descriptor.script, descriptor.scriptSetup]
      .map((s) => s?.content ?? "")
      .join("\n");
  }
  return ts
    .preProcessFile(code, true, true)
    .importedFiles.map(({ fileName }) =>
      fileName.startsWith(".")
        ? posix.join(posix.dirname(file), fileName)
        : fileName,
    );
}
test("公共组件和渲染层不反向依赖页面，宿主 API 只由平台层和入口引入", async () => {
  for (const name of await readdir("src", { recursive: true })) {
    const file = name.replaceAll("\\", "/");
    if (!/\.(ts|vue)$/.test(file)) continue;
    for (const dep of await imports(file)) {
      const edge = file + " → " + dep;
      if (!file.startsWith("platform/") && file !== "main.ts")
        assert.doesNotMatch(dep, /^@tauri-apps\//, edge);
      if (/^(shared|platform|render)\//.test(file))
        assert.doesNotMatch(dep, /^(features|layouts)\/|^app\/.*\.vue$/, edge);
      if (file.startsWith("render/"))
        assert.doesNotMatch(
          dep,
          /^(shared|app)\/|^platform\/(commands|dock)|\.vue$/,
          edge,
        );
      assert.doesNotMatch(dep, /^\.\.\/gallery\//, edge);
    }
  }
});

// 对所有业务页执行，防止新增入口绕开统一的清洗和文档隔离。
test("原始标记只在分离模板解析，邮件只在统一沙箱显示", async () => {
  for (const name of await readdir("src", { recursive: true })) {
    const file = name.replaceAll("\\", "/");
    if (!/\.(ts|vue)$/.test(file)) continue;
    const source = await readFile("src/" + file, "utf8");
    assert.doesNotMatch(source, /\bv-html\b|\.insertAdjacentHTML\s*\(/i, file);
    if (file !== "render/inert.ts")
      assert.doesNotMatch(source, /\.(innerHTML|outerHTML)\s*=(?!=)/i, file);
    if (file !== "render/MailFrame.vue")
      assert.doesNotMatch(source, /<iframe\b|\bsrcdoc\s*=/i, file);
  }
});

// 组件脚本、模板和工具函数共用类型化资源，禁止回退到旧双字符串函数。
test("界面不再使用内联双语调用或按中文等级筛选日志", async () => {
  for (const file of await readdir("src", { recursive: true })) {
    if (!/\.(ts|vue)$/.test(file)) continue;
    const source = await readFile("src/" + file, "utf8");
    assert.doesNotMatch(source, /\bt\s*\(/, file);
    assert.doesNotMatch(
      source,
      /(?:level|severity|origin)\s*={1,3}\s*["'](?:错误|警告|信息|手动报告|定时报告)["']/,
      file,
    );
  }
});
