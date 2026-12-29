// @author Andersen
// 只操作临时复制的静态资源。额外语言、故障样本和生成物不进入发行包。
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  cpSync,
  mkdtempSync,
  readFileSync,
  writeFileSync,
  rmSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  aiResources,
  compileResources,
  rust,
  typescript,
} from "../../scripts/locales.mjs";

// 隔离测试目录，允许构造缺键、参数错位和未知语言。
function fixture(ctx) {
  const dir = mkdtempSync(join(tmpdir(), "owl-language-"));
  ctx.after(() => rmSync(dir, { recursive: true, force: true }));
  cpSync("../locales", dir, { recursive: true });
  return dir;
}
// 仅替换本次测试副本中的 JSON。
function update(dir, path, edit) {
  const file = join(dir, path);
  const data = JSON.parse(readFileSync(file, "utf8"));
  edit(data);
  writeFileSync(file, JSON.stringify(data));
}

test("原生和网页共享命令，拒绝空译文、缺键和错误参数", (ctx) => {
  const dir = fixture(ctx);
  const data = compileResources(dir);
  assert.match(rust(data), /Sync mail/);
  assert.match(typescript(data), /Sync mail/);
  assert.doesNotMatch(typescript(data), /task.deleteBody/);
  for (const invalid of ["", "Open {title}", "Open {name}}", undefined]) {
    update(dir, "en/native.json", (d) => (d["tray.open"] = invalid));
    assert.throws(() => compileResources(dir));
  }
});

test("第三语言可独立注册，两端生成相同语言，复数分支必须齐全", (ctx) => {
  const dir = fixture(ctx);
  const { schema } = compileResources(dir);
  cpSync(join(dir, "en"), join(dir, "pl"), { recursive: true });
  // 英语副本缺少波兰语必需的分支，仅在隔离副本中补齐。
  for (const [key, spec] of Object.entries(schema)) {
    if (!spec.plural) continue;
    update(dir, "pl/" + spec.file, (d) => {
      d[key].many = d[key].other;
      d[key].few = d[key].other;
    });
  }
  update(dir, "manifest.json", (d) =>
    d.languages.push({
      id: "pl",
      value: "pl",
      name: "Polski",
      format: "pl-PL",
      dir: "ltr",
    }),
  );
  update(
    dir,
    "schema/desktop.json",
    (d) =>
      (d["test.count"] = {
        target: "web",
        params: { count: "number" },
        plural: true,
      }),
  );
  for (const [id, forms] of [
    ["zh-Hans", ["other"]],
    ["en", ["one", "other"]],
    ["pl", ["one", "few", "many", "other"]],
  ]) {
    update(
      dir,
      id + "/desktop.json",
      (d) =>
        (d["test.count"] = Object.fromEntries(
          forms.map((f) => [f, f + " {count}"]),
        )),
    );
  }
  const data = compileResources(dir);
  assert.match(rust(data), /"pl"=>Some/);
  assert.match(typescript(data), /Polski/);
  const generated = aiResources(data);
  assert.match(generated, /"pl"=>Some/);
  assert.equal(generated.match(/Article \{/g)?.length, 34 * 3);
  assert.ok(data.catalogs.pl["guide.accounts.folders.body"]);
  const article = "guide.appearance.theme.body";
  update(dir, "pl/guide.json", (d) => delete d[article]);
  assert.throws(() => compileResources(dir));
  update(dir, "pl/guide.json", (d) => (d[article] = data.catalogs.pl[article]));
  update(dir, "pl/desktop.json", (d) => delete d["test.count"].few);
  assert.throws(() => compileResources(dir));
});

test("高风险操作不接受缺失后果、错置参数或控制字符", (ctx) => {
  const dir = fixture(ctx);
  for (const [file, key] of [
    ["confirm", "send.body"],
    ["confirm", "access.mailBody"],
    ["confirm", "credentials.allBody"],
    ["cleanup", "cleanup.eraseBody"],
    ["security", "security.allowBody"],
    ["approval", "queue.allowBatch"],
    ["errors", "error.budget"],
  ]) {
    for (const locale of ["zh-Hans", "en"]) {
      const path = locale + "/" + file + ".json";
      const original = JSON.parse(readFileSync(join(dir, path), "utf8"))[key];
      for (const value of [
        undefined,
        " ",
        original + "{token}",
        original + "\0",
      ]) {
        update(dir, path, (d) => (d[key] = value));
        assert.throws(() => compileResources(dir));
      }
      update(dir, path, (d) => (d[key] = original));
    }
  }
});

// 多行写信模板保留段落，普通文字不可借同名标记插入控制字符。
test("设置搜索和单行控件必须有完整的本地化资源", (ctx) => {
  const dir = fixture(ctx);
  for (const locale of ["zh-Hans", "en"]) {
    const path = locale + "/search.json";
    const key = "search.appearance";
    const original = JSON.parse(readFileSync(join(dir, path), "utf8"))[key];
    for (const value of [undefined, original + "\nNext", original + "{hint}"]) {
      update(dir, path, (d) => (d[key] = value));
      assert.throws(() => compileResources(dir));
    }
    update(dir, path, (d) => (d[key] = original));
  }
  update(
    dir,
    "schema/search.json",
    (d) => (d["search.appearance"].multiline = true),
  );
  assert.throws(() => compileResources(dir));
});
