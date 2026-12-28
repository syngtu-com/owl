// @author Andersen
// 每个 WebView 独立持有非敏感展示状态。串行保存，失败不覆盖下一次请求。
import { computed, ref, shallowRef } from "vue";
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
export const error = ref("");
export const t = (zh: string, en: string) =>
  initial.value?.lang === "en" ? en : zh;
// 主动取消无需弹窗。真实错误保留在当前视图的状态区，离开后清除。
let dismiss = 0;
export function dismissError() {
  window.clearTimeout(dismiss);
  error.value = "";
}
export function warn(e: unknown) {
  if (e === "操作已取消" || e === "已取消" || e === "已取消登录") return;
  dismissError();
  error.value =
    typeof e === "string"
      ? e
      : t("操作未完成，请重试", "Action failed. Please retry.");
  holdError(false);
}
// 停止或重新开始 12 秒倒计时，不清空正在阅读的内容。
export function holdError(hold: boolean) {
  window.clearTimeout(dismiss);
  if (!hold && error.value) dismiss = window.setTimeout(dismissError, 12000);
}
export async function reload() {
  initial.value = await desktop.initial();
  document.documentElement.lang = initial.value.lang;
}
// 保存跨页串行，执行时才合并单项偏好。前一个请求失败时后续操作仍可继续。
let pendingSave = Promise.resolve();
export function save(action: string, value: unknown, extra: object = {}) {
  const change = pendingSave.then(async () => {
    const next = typeof value === "function" ? value() : value;
    await call("settings", { action, value: next, ...extra });
    await reload();
  });
  pendingSave = change.catch(() => {});
  return change;
}
