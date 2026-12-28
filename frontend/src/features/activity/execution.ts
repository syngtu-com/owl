// 执行记录与邮件详情共用同一状态字典。在读取时取当前语言，避免初始化前固化为中文。@author Andersen
import { t } from "../../app/state";
import type { StatusTone } from "../../shared/ui/status";

// 仅翻译执行状态，不改写宿主比较用的原始状态值。
export const statuses: Record<string, string> = {
  get queued() {
    return t("排队中", "Queued");
  },
  get running() {
    return t("执行中", "Running");
  },
  get retrying() {
    return t("等待重试", "Waiting to retry");
  },
  get approved() {
    return t("已批准", "Approved");
  },
  get waiting() {
    return t("待审批", "Pending approval");
  },
  get submitting() {
    return t("提交中", "Submitting");
  },
  get done() {
    return t("已完成", "Completed");
  },
  get rejected() {
    return t("已拒绝", "Rejected");
  },
  get partial() {
    return t("部分失败", "Partial failure");
  },
  get failed() {
    return t("失败", "Failed");
  },
  get expired() {
    return t("已过期", "Expired");
  },
  get uncertain() {
    return t("需核对", "Needs review");
  },
  get interrupted() {
    return t("已中断", "Interrupted");
  },
  get cancelled() {
    return t("已取消", "Cancelled");
  },
  get skipped() {
    return t("已跳过", "Skipped");
  },
};
export function runTime(at: number) {
  const d = new Date(at * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return (
    pad(d.getMonth() + 1) +
    "-" +
    pad(d.getDate()) +
    " " +
    [d.getHours(), d.getMinutes(), d.getSeconds()].map(pad).join(":")
  );
}
export function runTone(state: string): StatusTone {
  switch (state) {
    case "done":
      return "success";
    case "running":
    case "approved":
    case "submitting":
      return "info";
    case "queued":
    case "rejected":
      return "sub";
    case "failed":
      return "error";
    case "retrying":
    case "partial":
    case "waiting":
    case "uncertain":
    case "interrupted":
      return "star";
    default:
      return "dim";
  }
}
export const display = (n: number) =>
  new Date(n * 1000).toLocaleString(document.documentElement.lang || undefined);
