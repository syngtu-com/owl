// 收信策略和预计时间共用展示规则。@author Andersen
import { currentLanguage, type DeliveryPreferences, msg } from "../../bridge";

/** 只有宿主支持的间隔才会出现在两个设置入口。 */
export const minutes = [1, 3, 5, 15, 30] as const;
/** 全局和单邮箱使用同一单位。 */
export function modeTitle(mode: DeliveryPreferences["mode"]) {
  if (mode === "smart") return msg("ui.accounts.smart");
  if (mode === "manual") return msg("ui.accounts.manualOnly");
  return msg("ui.accounts.interval", { count: Number(mode) });
}
/** 宿主提供 Unix 秒，跨天时显示日期。 */
export function deliveryTime(seconds?: number | null) {
  if (!seconds) return "—";
  const value = new Date(seconds * 1000);
  const today = value.toDateString() === new Date().toDateString();
  return value.toLocaleTimeString(currentLanguage.value.format, {
    ...(!today ? ({ month: "numeric", day: "numeric" } as const) : {}),
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  });
}
