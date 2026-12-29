// @author Andersen
// 不读取邮箱和模型内容，只使用当前语言格式化界面值。
import { msg, currentLanguage } from "../../app/state";
import { computed } from "vue";
// 邮箱和代理页仅探测服务器连接，与使用已保存凭据的权限检查分开。
export function connectionTestLabel(protocol: "IMAP" | "SMTP") {
  return msg("ui.accounts.testConnection", { protocol });
}
// 长日期按界面区域显示，保留原有时区和日历边界。
function formatCalendarDate(date: Date) {
  return date.toLocaleDateString(currentLanguage.value.format, {
    year: "numeric",
    month: "long",
    day: "numeric",
  });
}
// 邮件列表、选信和阅读页沿用本机日期分界。时间戳单位为秒，昨天按日历计算以兼容夏令时。
export function date(n: number, full = false) {
  const d = new Date(n * 1000);
  if (!Number.isFinite(d.getTime())) return "";
  const now = new Date();
  const pad = (value: number) => String(value).padStart(2, "0");
  const time = pad(d.getHours()) + ":" + pad(d.getMinutes());
  if (full) return formatCalendarDate(d) + "  " + time;
  if (d.toDateString() === now.toDateString()) return time;
  const yesterday = new Date(
    now.getFullYear(),
    now.getMonth(),
    now.getDate() - 1,
  );
  if (d.toDateString() === yesterday.toDateString())
    return msg("ui.shared.yesterday");
  return pad(d.getMonth() + 1) + "/" + pad(d.getDate());
}
export const size = (n: number) =>
  n >= 1048576
    ? (n / 1048576).toFixed(1) + " MB"
    : n >= 1024
      ? (n / 1024).toFixed(1) + " KB"
      : n + " B";
export const quadrants = computed(() => ({
  Q1: msg("ui.shared.doFirst"),
  Q2: msg("ui.shared.schedule"),
  Q3: msg("ui.shared.delegate"),
  Q4: msg("ui.shared.later"),
}));
