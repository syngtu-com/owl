// @author Andersen
// 只读仓库内的静态资源。两端独立构建，生成物各自写入构建目录。
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";

const root = fileURLToPath(new URL("../locales/", import.meta.url));
// 参数只允许具名纯文本或数值，翻译不能注入表达式。
const placeholder = /\{([a-z][a-zA-Z0-9]*)\}/g;
const encode = JSON.stringify;
const read = (path) => JSON.parse(readFileSync(path, "utf8"));
const files = (dir) =>
  readdirSync(dir)
    .filter((name) => name.endsWith(".json"))
    .sort();

// 校验语言注册、完整键集合、参数和复数分支。测试用临时目录不参与产品构建。
export function compileResources(dir = root) {
  const { defaultLocale, languages } = read(join(dir, "manifest.json"));
  const domains = files(join(dir, "schema"));
  const schema = {};
  for (const file of domains) {
    for (const [key, spec] of Object.entries(read(join(dir, "schema", file)))) {
      assert.match(key, /^[a-z][a-zA-Z0-9]*(\.[a-z][a-zA-Z0-9]*)+$/);
      assert(!Object.hasOwn(schema, key), key);
      assert(["native", "web", "both", "ai"].includes(spec.target), key);
      for (const [name, type] of Object.entries(spec.params ?? {})) {
        assert.match(name, /^[a-z][a-zA-Z0-9]*$/);
        assert(["string", "number"].includes(type), key);
      }
      // 只有经声明的写信模板和表格示例允许在网页资源中出现换行。
      if (spec.multiline !== undefined)
        assert(
          spec.multiline === true &&
            file === "ui-compose.json" &&
            spec.target === "web",
          key,
        );
      if (spec.plural)
        assert(spec.target === "web" && spec.params?.count === "number", key);
      schema[key] = { ...spec, file };
    }
  }
  // 缺少任意文章字段、重复文章标识或空主题都会使构建失败。
  const articles = new Set();
  const topics = new Set();
  for (const [key, spec] of Object.entries(schema)) {
    if (spec.target === "ai")
      assert(["generation.json", "guide.json"].includes(spec.file), key);
    if (spec.file !== "guide.json") continue;
    assert.match(key, /^guide\.\w+\.\w+\.(title|keywords|body)$/);
    const [, topic, id, part] = key.split(".");
    assert(
      spec.target === "ai" &&
        !spec.params &&
        schema["topic." + topic]?.target === "web",
      key,
    );
    topics.add(topic);
    for (const field of ["title", "keywords", "body"])
      assert(schema["guide." + topic + "." + id + "." + field], key);
    if (part === "title") {
      assert(!articles.has(id), key);
      articles.add(id);
    }
  }
  for (const key of Object.keys(schema).filter((k) => k.startsWith("topic.")))
    assert(topics.has(key.slice(6)), key);
  assert(languages.some((l) => l.id === defaultLocale));
  assert(
    languages.some((l) => l.id === "zh-Hans" && l.value === "zh"),
    "旧任务依赖简体中文标识",
  );
  const catalogs = {};
  const aliases = new Map();
  for (const { id, value, name, dir: direction, format } of languages) {
    assert.equal(Intl.getCanonicalLocales(id)[0], id);
    assert.match(value, /^[a-zA-Z][a-zA-Z0-9-]*$/);
    assert(
      !Object.hasOwn(catalogs, value) &&
        name.trim() &&
        ["ltr", "rtl"].includes(direction),
    );
    for (const alias of new Set([id, value])) {
      assert(!aliases.has(alias), alias);
      aliases.set(alias, value);
    }
    assert(Intl.PluralRules.supportedLocalesOf(format).length);
    const plural = new Intl.PluralRules(format)
      .resolvedOptions()
      .pluralCategories.sort();
    const catalog = (catalogs[value] = {});
    assert.deepEqual(files(join(dir, id)), domains, id);
    for (const file of domains) {
      const contents = read(join(dir, id, file));
      const keys = Object.keys(schema).filter((k) => schema[k].file === file);
      assert.deepEqual(
        Object.keys(contents).sort(),
        keys.sort(),
        id + "/" + file,
      );
      for (const key of keys) {
        const spec = schema[key],
          msg = contents[key],
          context = id + "/" + key;
        if (spec.plural)
          assert.deepEqual(Object.keys(msg).sort(), plural, context);
        for (const text of spec.plural ? Object.values(msg) : [msg]) {
          assert(
            typeof text === "string" &&
              text.trim() &&
              !/[{}\p{Cc}]/u.test(
                (spec.target === "native" || spec.multiline
                  ? text.replaceAll("\n", "")
                  : text
                ).replace(placeholder, ""),
              ),
            context,
          );
          const params = Array.from(text.matchAll(placeholder), (m) => m[1]);
          assert.deepEqual(
            [...new Set(params)].sort(),
            Object.keys(spec.params ?? {}).sort(),
            context,
          );
        }
        catalog[key] = msg;
      }
    }
  }
  return { defaultLocale, languages, schema, catalogs };
}

// 错误码只传标识，禁止第三方文案和未校验参数进入窗口。
function failures(schema) {
  return Object.keys(schema).filter((key) => {
    const spec = schema[key];
    if (spec.file !== "errors.json") return false;
    assert(
      /^error\.[a-z][a-zA-Z0-9]*$/.test(key) &&
        spec.target === "web" &&
        !spec.params,
      key,
    );
    return true;
  });
}

// 前端每个键有独立参数签名，不打包原生专用资源。
export function typescript({ defaultLocale, languages, schema, catalogs }) {
  const web = (record) =>
    Object.fromEntries(
      Object.entries(record).filter(([key]) =>
        ["web", "both"].includes(schema[key].target),
      ),
    );
  const signature = Object.entries(web(schema)).map(([key, spec]) => {
    const args = Object.entries(spec.params ?? {}).map(
      ([p, t]) => p + ": " + t,
    );
    return (
      "  " +
      encode(key) +
      ": " +
      (args.length ? "[params: { " + args.join("; ") + " }]" : "[]")
    );
  });
  const tables = Object.fromEntries(
    Object.entries(catalogs).map(([value, table]) => [value, web(table)]),
  );
  return [
    "// @author Andersen · 由 scripts/locales.mjs 生成，请修改 locales 源文件。",
    "// 首次使用的语言与可选语言元数据。",
    "export const defaultLocale = " + encode(defaultLocale),
    "export const languages = " + encode(languages) + " as const",
    "// 只接受宿主登记的无参数错误码。",
    "export const failureCodes = " + encode(failures(schema)) + " as const",
    "// 只为内置指南生成主题索引，未识别的扩展不允许引入动态键。",
    "export const topics = " +
      encode(
        Object.fromEntries(
          Object.keys(schema)
            .filter((k) => k.startsWith("topic."))
            .map((k) => [k.slice(6), k]),
        ),
      ) +
      " as const",
    "// 每个消息键允许传递的具名参数。",
    "export type Messages = {",
    ...signature,
    "}",
    "// 只含网页可用的纯文本和复数分支。",
    "export const catalogs = " + encode(tables) + " as const",
    "",
  ].join("\n");
}

// Rust 只生成受信任的静态方法。值作为字面量，用户参数不能改写格式串。
export function rust({ defaultLocale, languages, schema, catalogs }) {
  const code = [
    "// @author Andersen · 自动生成的原生语言表。",
    "#[derive(Clone,Copy,Debug,PartialEq,Eq)]",
    "pub(super) enum Locale {",
  ];
  languages.forEach((l, i) => code.push("/// " + l.id, "L" + i + ","));
  code.push(
    "}",
    "impl Locale {",
    "/// 无偏好或未知旧值时的内置默认项。",
    "pub const DEFAULT: Self = Self::L" +
      languages.findIndex((l) => l.id === defaultLocale) +
      ";",
    "/// 识别旧偏好值和规范标签。",
    "pub fn parse(value:&str)->Option<Self>{ match value {",
  );
  languages.forEach(({ id, value }, i) =>
    code.push(
      [...new Set([id, value])].map((x) => encode(x)).join(" | ") +
        "=>Some(Self::L" +
        i +
        "),",
    ),
  );
  code.push(
    "_=>None,}}",
    "/// 保持现有偏好存储格式。",
    "pub fn value(self)->&'static str{match self{",
  );
  languages.forEach(({ value }, i) =>
    code.push("Self::L" + i + "=>" + encode(value) + ","),
  );
  code.push("}}");
  const names = new Set();
  for (const [key, spec] of Object.entries(schema)) {
    if (spec.target === "web" || spec.target === "ai") continue;
    const name = key
      .replaceAll(".", "_")
      .replace(/[A-Z]/g, (c) => "_" + c.toLowerCase());
    assert(!names.has(name), key);
    names.add(name);
    const args = Object.entries(spec.params ?? {})
      .map(([p, t]) => ", " + p + ": " + (t === "string" ? "&str" : "u64"))
      .join("");
    code.push("/// 本地化 " + key + "。");
    // 离线补同步只在调试构建注册，与宿主的模拟入口保持一致。
    if (key === "status.recovered") code.push("#[cfg(debug_assertions)]");
    if (
      spec.file === "native.json" &&
      key.startsWith("menu.") &&
      key !== "menu.quit"
    )
      code.push('#[cfg(target_os="macos")]');
    code.push(
      "pub fn " +
        name +
        "(self" +
        args +
        ")->" +
        (args ? "String" : "&'static str") +
        "{match self{",
    );
    languages.forEach(({ value }, i) => {
      const text = encode(catalogs[value][key]);
      code.push(
        "Self::L" + i + "=>" + (args ? "format!(" + text + ")" : text) + ",",
      );
    });
    code.push("}}");
  }
  code.push(
    "}",
    "/// 已审阅的错误码，窗口只接收枚举值。",
    "#[derive(Clone,Copy,Debug,serde::Serialize)]",
    "pub(super) enum Failure {",
  );
  for (const key of failures(schema)) {
    const id = key.slice(6);
    code.push(
      "/// " + key,
      "#[serde(rename=" + encode(key) + ")]",
      id[0].toUpperCase() + id.slice(1) + ",",
    );
  }
  return [...code, "}", ""].join("\n");
}

// 静态文章按主题和文章标识配对，语言值只从已校验的注册表产生。
export function aiResources({ defaultLocale, languages, schema, catalogs }) {
  const lines = [
    "// @author Andersen · 仅包含离线文章和输出模板。",
    "/// 内置输出语言，序列化与选项顺序无关。",
    "#[derive(Debug, Copy, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]",
    "pub enum Output {",
  ];
  for (const [i, l] of languages.entries())
    lines.push(
      "/// " + l.id,
      (l.id === defaultLocale ? "#[default]" : "") +
        "#[serde(rename=" +
        encode(l.value) +
        ")] L" +
        i +
        ",",
    );
  lines.push(
    "}",
    "impl Output {",
    "/// 历史任务固定沿用简体中文。",
    "pub const LEGACY:Self=Self::L" +
      languages.findIndex((l) => l.value === "zh") +
      ";",
    "/// 本版可读取的任务语言。",
    "pub const ALL: &'static [Self]=&[" +
      languages.map((_, i) => "Self::L" + i).join(",") +
      "];",
    "/// 只解析受信任的内置语言值。",
    "pub fn parse(value:&str)->Option<Self>{match value{",
  );
  for (const [i, l] of languages.entries())
    lines.push(encode(l.value) + "=>Some(Self::L" + i + "),");
  lines.push("_=>None,}}");
  const arms = (fn) =>
    languages.map((l, i) => "Self::L" + i + "=>" + fn(l) + ",").join("\n");
  lines.push(
    "/// 供历史版本匹配的稳定标识。",
    "pub fn value(self)->&'static str{match self{",
    arms((l) => encode(l.value)),
    "}}",
  );
  lines.push(
    "/// 供审批显示的语言自称。",
    "pub fn name(self)->&'static str{match self{",
    arms((l) => encode(l.name)),
    "}}",
  );
  for (const key of Object.keys(schema).filter((k) =>
    k.startsWith("generation."),
  )) {
    const name = key
      .split(".")[1]
      .replace(/[A-Z]/g, (c) => "_" + c.toLowerCase());
    const count = key === "generation.count";
    lines.push(
      "/// " + key,
      "pub fn " +
        name +
        (count ? "(self,count:usize)->String" : "(self)->&'static str") +
        "{match self{",
      arms((l) =>
        count
          ? "format!(" + encode(catalogs[l.value][key]) + ")"
          : encode(catalogs[l.value][key]),
      ),
      "}}",
    );
  }
  const titles = Object.keys(schema).filter(
    (k) => k.startsWith("guide.") && k.endsWith(".title"),
  );
  lines.push(
    "/// 固定本地索引，禁用运行时文章注入。",
    "pub(crate) const fn articles(self)->&'static [Article]{match self{",
    arms((l) => {
      const c = catalogs[l.value];
      return (
        "&[\n" +
        titles
          .map((key) => {
            const [, topic, id] = key.split(".");
            const prefix = "guide." + topic + "." + id + ".";
            return (
              "Article { id:" +
              encode(id) +
              ", section:" +
              encode(topic) +
              ", topic:" +
              encode(c["topic." + topic]) +
              ", title:" +
              encode(c[key]) +
              ", keywords:" +
              encode(c[prefix + "keywords"]) +
              ", answer:" +
              encode(c[prefix + "body"]) +
              " },"
            );
          })
          .join("\n") +
        "\n]"
      );
    }),
    "}}",
    "}",
  );
  return lines.join("\n");
}

// 构建入口，分别供 npm 与 Cargo 调用。只在内容改变时写文件。
if (
  process.argv[1] &&
  resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  const data = compileResources();
  const native = process.argv[2] === "--rust";
  const ai = process.argv[2] === "--ai";
  const out =
    native || ai
      ? process.argv[3]
      : join(root, "../frontend/src/shared/i18n/generated.ts");
  const content = ai
    ? aiResources(data)
    : native
      ? rust(data)
      : typescript(data);
  let old;
  try {
    old = readFileSync(out, "utf8");
  } catch (e) {
    if (e.code !== "ENOENT") throw e;
  }
  if (old !== content) writeFileSync(out, content);
}
