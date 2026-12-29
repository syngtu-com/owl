// 执行记录与邮件详情共用同一状态字典。在读取时取当前语言，避免初始化前固化为中文。@author Andersen
import { msg } from "../../app/state";
import type { StatusTone } from "../../shared/ui/status";

// 仅翻译执行状态，不改写宿主比较用的原始状态值。
export const statuses: Record<string, string> = {
  get queued() {
    return msg("ui.activity.queued");
  },
  get running() {
    return msg("ui.activity.running");
  },
  get retrying() {
    return msg("ui.activity.waitingToRetry");
  },
  get approved() {
    return msg("ui.activity.approved");
  },
  get waiting() {
    return msg("ui.activity.pendingApproval");
  },
  get submitting() {
    return msg("ui.activity.submitting");
  },
  get done() {
    return msg("ui.activity.completed");
  },
  get rejected() {
    return msg("ui.activity.rejected");
  },
  get partial() {
    return msg("ui.activity.partialFailure");
  },
  get failed() {
    return msg("ui.common.failed");
  },
  get expired() {
    return msg("ui.activity.expired");
  },
  get uncertain() {
    return msg("ui.activity.needsReview");
  },
  get interrupted() {
    return msg("ui.activity.interrupted");
  },
  get cancelled() {
    return msg("ui.activity.cancelled");
  },
  get skipped() {
    return msg("ui.activity.skipped");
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
