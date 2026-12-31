// @author Andersen
// 每个 WebView 独立持有非敏感展示状态。串行保存，失败不覆盖下一次请求。
import { computed, ref, shallowRef } from "vue";
import { language, translator } from "../shared/i18n";
import { failureCodes, type Messages } from "../shared/i18n/generated";
import { desktop, call } from "../platform/commands";
import type { Initial, Pulse } from "../platform/contracts";
export const initial = shallowRef<Initial>();
export const pulse = ref<Pulse>({
  revision: 0,
  syncing: false,
  status: "",
  update: "",
});
export const readingSize = ref(100);
// 仅在宿主确认写入后更新阅读顺序，首次使用和旧版升级都保持原文在前。
export const translationFirst = computed(
  () => initial.value?.translationFirst ?? false,
);
// 保留错误码，界面切换语言不重新执行失败的命令。
const lastError = shallowRef<unknown>();
export const error = computed(() =>
  lastError.value === undefined ? "" : errorText(lastError.value),
);
// 共享界面区域，日期和计数格式随当前语言切换。
export const currentLanguage = computed(() => language(initial.value?.lang));
const translate = computed(() => translator(currentLanguage.value.value));
// 生成的消息签名在调用处校验键名、参数和参数类型。
export function msg<K extends keyof Messages>(key: K, ...args: Messages[K]) {
  return translate.value(key, ...args);
}
// 主动取消无需弹窗。真实错误保留在当前视图的状态区，离开后清除。
let dismiss = 0;
export function dismissError() {
  window.clearTimeout(dismiss);
  lastError.value = undefined;
}
// 取消必须来自宿主明确的回执，普通失败不依据中文或英文文本判断。
export function isCancelled(e: unknown) {
  return (
    typeof e === "object" &&
    e !== null &&
    "code" in e &&
    (e.code === "login.cancelled" || e.code === "action.cancelled")
  );
}
// 页面内的提示已在调用点翻译。宿主异常只接受构建生成的安全目录。
export function errorText(e: unknown) {
  if (isCancelled(e)) return "";
  if (typeof e === "string") return e;
  if (typeof e === "object" && e && "code" in e) {
    if (e.code === "login.failed") return msg("error.login");
    const key = failureCodes.find((code) => code === e.code);
    if (key) return msg(key);
  }
  return msg("error.retry");
}
// 主动取消保持原有提示，不触发重试或副作用。
export function warn(e: unknown) {
  if (isCancelled(e)) return;
  dismissError();
  lastError.value = e ?? null;
  holdError(false);
}
// 停止或重新开始 12 秒倒计时，不清空正在阅读的内容。
export function holdError(hold: boolean) {
  window.clearTimeout(dismiss);
  if (!hold && error.value) dismiss = window.setTimeout(dismissError, 12000);
}
// 旧响应可以恢复其他设置，但不得回滚已生效的语言。助手和主窗走同一路径。
export function applyInitial(next: Initial) {
  const old = initial.value;
  initial.value =
    old && (old.languageRevision ?? 0) > (next.languageRevision ?? 0)
      ? { ...next, lang: old.lang, languageRevision: old.languageRevision }
      : next;
  const locale = currentLanguage.value;
  document.documentElement.lang = locale.id;
  document.documentElement.dir = locale.dir;
}
// 同时刷新时只接受比已应用快照更新的响应，避免慢请求回滚已保存的偏好。
let requested = 0;
let applied = 0;
export async function reload() {
  const sequence = ++requested;
  const next = await desktop.initial();
  if (sequence <= applied) return;
  applied = sequence;
  applyInitial(next);
}
// 语言切换不请求邮件、模型或重新初始化表单。原生菜单更新失败时仍反映已保存值。
async function saveLanguage(value: unknown) {
  const result = await call<{
    lang: string;
    languageRevision: number;
    menuUpdated: boolean;
  } | null>("settings", { action: "lang", value });
  if (!result || !initial.value) return reload();
  applyInitial({
    ...initial.value,
    lang: result.lang,
    languageRevision: result.languageRevision,
  });
  if (!result.menuUpdated) warn(msg("error.menuRefresh"));
}
// 保存跨页串行，执行时才合并单项偏好。前一个请求失败时后续操作仍可继续。
let pendingSave = Promise.resolve();
export function save(action: string, value: unknown, extra: object = {}) {
  const change = pendingSave.then(async () => {
    const next = typeof value === "function" ? value() : value;
    if (action === "lang") return saveLanguage(next);
    await call("settings", { action, value: next, ...extra });
    await reload();
  });
  pendingSave = change.catch(() => {});
  return change;
}
