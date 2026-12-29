// @author Andersen
// 仅受信任界面调用宿主，消息正文不能选择命令。
import { invoke } from "@tauri-apps/api/core";
import type { Key, Row, Initial, Pulse, MailSort } from "./contracts";
export function call<T = void>(op: string, input: unknown = {}): Promise<T> {
  // IPC 拒绝值只保留代码。Tauri 原始错误、文件路径和服务商文本不能传给展示层。
  return invoke<T>("command", { op, input }).catch((reason: unknown) => {
    const code =
      typeof reason === "object" &&
      reason &&
      "code" in reason &&
      typeof reason.code === "string"
        ? reason.code
        : undefined;
    throw { code };
  });
}

// 分页和定位参数必须带复合键，避免不同邮箱的同名邮件混用。
export type ListRequest = {
  // 独立工作区只更新文件夹角标。
  countsOnly?: boolean;
  folder: string;
  query: string;
  sort: MailSort;
  /** 自动已读后仅保留当前阅读行的位置。 */
  holdUnread: boolean;
  awaiting: boolean;
  offset: number;
  locate: boolean;
  /** 自动刷新时独立定位视口首行，不改变阅读选择。 */
  anchor?: Key;
  focus?: Key;
  pin?: Key;
};
export type ListResult = {
  rows: Row[];
  counts: Record<string, number>;
  /** 过滤后的计数，未读视图不包含暂时固定的已读行。 */
  count?: number;
  total: number;
  offset?: number;
  /** 锚点在过滤排序后的绝对序号，已移除时为空。 */
  anchor?: number | null;
  position?: number | null;
  /** 当前选中邮件实际所在目录，已移出视图时为空。 */
  focusFolder?: string | null;
};
// 固定命令名和响应类型，业务边界负责检查可见性和权限。
export const desktop = {
  initial: () => call<Initial>("initial"),
  state: (activity?: { focused: boolean; inbox: boolean; active: boolean }) =>
    call<Pulse>("state", activity),
  list: (request: ListRequest) => call<ListResult>("list", request),
  sync: (cancel: boolean) => call(cancel ? "cancelSync" : "sync"),
  switchMailbox: (
    action: "visible" | "select" | "all",
    key?: string,
    index?: number,
  ) => call("account", { action, key, index }),
};
