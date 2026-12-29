// 汇总宿主已脱敏的任务、审批、调用和运行日志。相同时间按来源顺序展示。@author Andersen
import { msg } from "../../app/state";
import { runTone } from "./execution";
import type { StatusTone } from "../../shared/ui/status";

export type RecordItem = {
  /** 宿主返回的固定日志等级，展示文本放在 state。 */
  severity?: "error" | "warning" | "info";
  /** 保留复制原诊断证据的语义。 */
  original?: string;
  // 复制权限记录时保留当时的原文。
  originalAction?: string;
  originalResult?: string;
  /** 调用是否失败由计量结果决定。 */
  failed?: boolean;
  code?: string;
  help?: string;
  context?: string;
  version?: string;
  system?: string;
  localTime?: string;
  provider?: string;
  model?: string;
  id?: number;
  // 运行编号与系统日志编号分开，只有前者允许复核写回。
  run?: string;
  parent?: string;
  owner?: string;
  remote?: boolean;
  time: number;
  title: string;
  category: string;
  state: string;
  detail: string;
  events?: [number, string, string][];
};
export type Entry = RecordItem & {
  origin: "runs" | "audit" | "calls" | "logs";
};
export type Snapshot = {
  modules?: string[];
  temporary?: boolean;
  failed?: boolean;
  logs?: RecordItem[];
  runs?: RecordItem[];
  audit?: {
    time: number;
    action: string;
    result: string;
    originalAction?: string;
    originalResult?: string;
  }[];
  calls?: {
    time: number;
    task: string;
    name: string;
    model: string;
    ms: number;
    input: number | null;
    output: number | null;
    provider: string;
    error?: string;
    run?: string;
    attempt?: number;
    source?: string;
    notice?: string;
    preparation?: number;
    reuse?: number;
    sync?: boolean;
    timing?: {
      waiting?: string;
      queue_ms: number;
      client_ms: number;
      credential_ms: number;
      vault_db_ms?: number;
      vault_unlock_ms?: number;
      record_us?: number;
    };
    failed: boolean;
  }[];
};
function describe(c: NonNullable<Snapshot["calls"]>[number]) {
  const s = c.timing;
  const lines = [
    [
      c.error ||
        (c.failed ? msg("ui.common.failed") : msg("ui.activity.success")),
      c.ms + " ms",
      msg("ui.common.input") +
        " " +
        (c.input ?? "—") +
        " / " +
        msg("ui.common.output") +
        " " +
        (c.output ?? "—") +
        " Token",
    ].join(" · "),
  ];
  if (c.preparation != null)
    lines.push(
      msg("ui.activity.localSetup") +
        c.preparation +
        " ms" +
        (c.reuse
          ? " · " +
            msg("ui.activity.reused") +
            c.reuse +
            msg("ui.activity.glossaryMatches")
          : ""),
    );
  if (s) {
    lines.push(
      [
        c.sync == null
          ? msg("ui.activity.syncStatusUnknown")
          : c.sync
            ? msg("ui.activity.syncing")
            : msg("ui.activity.notSyncing"),
        s.waiting === "Credential"
          ? msg("ui.activity.waitingForCredentials")
          : s.waiting === "Client"
            ? msg("ui.activity.waitingForNetworkClient")
            : [
                msg("ui.activity.queue") + s.queue_ms + " ms",
                msg("ui.activity.credentials") + s.credential_ms + " ms",
                msg("ui.activity.client") + s.client_ms + " ms",
              ].join(" · "),
      ]
        .filter(Boolean)
        .join(" · "),
    );
    if (s.vault_db_ms != null && s.vault_unlock_ms != null)
      lines.push(
        msg("ui.activity.sessionSetupVault") +
          s.vault_db_ms +
          " ms · " +
          msg("ui.activity.unlock") +
          s.vault_unlock_ms +
          " ms · " +
          msg("ui.activity.read") +
          (s.record_us == null
            ? msg("ui.activity.incomplete")
            : s.record_us + " μs"),
      );
  }
  if (c.run)
    lines.push(
      (c.source || msg("ui.activity.call")) +
        msg("ui.activity.attempt") +
        (c.attempt ?? 1) +
        msg("ui.activity.run2") +
        c.run,
    );
  if (c.notice) lines.push(c.notice);
  return lines.join("\n");
}
// 与旧版按状态对应到主题色，不用固定 RGB，也不依赖当前界面语言。
export function tint(r: Entry): StatusTone {
  if (r.origin === "logs") {
    const level = r.severity;
    return level === "error" ? "error" : level === "warning" ? "star" : "info";
  }
  if (r.origin === "audit") return "accent";
  if (r.origin === "calls") return r.failed ? "star" : "sub";
  return runTone(r.state);
}
export function entries(s: Snapshot): Entry[] {
  return [
    ...(s.runs ?? []).map((r) => ({ ...r, origin: "runs" as const })),
    ...(s.audit ?? []).map((a) => ({
      time: a.time,
      title: a.action,
      originalAction: a.originalAction,
      originalResult: a.originalResult,
      origin: "audit" as const,
      category: msg("ui.common.access"),
      state: a.result,
      detail: a.result,
    })),
    ...(s.calls ?? []).map((c) => ({
      time: c.time,
      title: c.task,
      origin: "calls" as const,
      category: c.name || msg("ui.common.model"),
      failed: c.failed,
      state: c.failed ? msg("ui.common.failed") : msg("ui.activity.success"),
      provider: c.provider,
      model: c.model,
      detail: describe(c),
    })),
    ...(s.logs ?? []).map((r) => ({ ...r, origin: "logs" as const })),
  ].sort((a, b) => b.time - a.time);
}
