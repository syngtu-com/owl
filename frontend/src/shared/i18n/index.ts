// @author Andersen
// 与业务状态解耦。每个 WebView 使用宿主快照和构建内置的静态词表。
import { catalogs, defaultLocale, languages, type Messages } from "./generated";
export { languages };

// 旧偏好值和规范化语言标签共用同一条注册记录。
export function language(value?: string) {
  return (
    languages.find((l) => l.value === value || l.id === value) ??
    languages.find((l) => l.id === defaultLocale)!
  );
}

// 数字和复数规则只在语言变化时创建，渲染列表时不访问宿主。
export function translator(value?: string) {
  const locale = language(value);
  const numbers = new Intl.NumberFormat(locale.format);
  const plurals = new Intl.PluralRules(locale.format);
  const catalog: Record<
    keyof Messages,
    string | Readonly<Record<string, string>>
  > = catalogs[locale.value];
  // 每条消息按整句替换具名参数。插值结果只交给 Vue 的纯文本绑定。
  return <K extends keyof Messages>(key: K, ...args: Messages[K]): string => {
    const params: Record<string, string | number> = args[0] ?? {};
    const entry = catalog[key];
    const pattern =
      typeof entry === "string"
        ? entry
        : entry[plurals.select(Number(params.count))];
    return pattern.replace(/\{(\w+)\}/g, (_, name: string) => {
      const v = params[name];
      return typeof v === "number" ? numbers.format(v) : v;
    });
  };
}

// 搜索只汇总内置关键词，不能将提示、确认文案或用户数据加入索引。
export function searchAliases(
  key: Extract<keyof Messages, `search.${string}`>,
) {
  return Object.values(catalogs)
    .map((catalog) => catalog[key])
    .join(" ");
}
