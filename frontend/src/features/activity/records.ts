// 汇总宿主已脱敏的任务、审批、调用和运行日志。相同时间按来源顺序展示。@author Andersen
import { t } from "../../app/state";
import { runTone } from "./execution";
import type { StatusTone } from "../../shared/ui/status";

export type RecordItem = {
  severity?: string;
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
  audit?: { time: number; action: string; result: string }[];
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
      c.error || (c.failed ? t("失败", "Failed") : t("成功", "Success")),
      c.ms + " ms",
      t("输入", "Input") +
        " " +
        (c.input ?? "—") +
        " / " +
        t("输出", "Output") +
        " " +
        (c.output ?? "—") +
        " Token",
    ].join(" · "),
  ];
  if (c.preparation != null)
    lines.push(
      t("本机处理 ", "Local setup ") +
        c.preparation +
        " ms" +
        (c.reuse
          ? " · " +
            t("复用 ", "Reused ") +
            c.reuse +
            t(" 段固定译文", " glossary matches")
          : ""),
    );
  if (s) {
    lines.push(
      [
        c.sync == null
          ? t("同步状态未知", "Sync status unknown")
          : c.sync
            ? t("启动翻译时正在同步", "Syncing")
            : t("启动翻译时未同步", "Not syncing"),
        s.waiting === "Credential"
          ? t("等待凭据", "Waiting for credentials")
          : s.waiting === "Client"
            ? t("等待网络客户端", "Waiting for network client")
            : [
                t("排队 ", "Queue ") + s.queue_ms + " ms",
                t("凭据 ", "Credentials ") + s.credential_ms + " ms",
                t("客户端 ", "Client ") + s.client_ms + " ms",
              ].join(" · "),
      ]
        .filter(Boolean)
        .join(" · "),
    );
    if (s.vault_db_ms != null && s.vault_unlock_ms != null)
      lines.push(
        t("本次会话初始化 · 打开库 ", "Session setup · Vault ") +
          s.vault_db_ms +
          " ms · " +
          t("解锁和校验 ", "Unlock ") +
          s.vault_unlock_ms +
          " ms · " +
          t("本次读取 ", "Read ") +
          (s.record_us == null
            ? t("未完成", "Incomplete")
            : s.record_us + " μs"),
      );
  }
  if (c.run)
    lines.push(
      (c.source || t("调用", "Call")) +
        t(" · 第 ", " · Attempt ") +
        (c.attempt ?? 1) +
        t(" 次 · 运行编号 ", " · Run ") +
        c.run,
    );
  if (c.notice) lines.push(c.notice);
  return lines.join("\n");
}
// 与旧版按状态对应到主题色，不用固定 RGB，也不依赖当前界面语言。
export function tint(r: Entry): StatusTone {
  if (r.origin === "logs") {
    const level = r.severity ?? r.state;
    return level === "错误" ? "error" : level === "警告" ? "star" : "info";
  }
  if (r.origin === "audit") return "accent";
  if (r.origin === "calls")
    return r.state === t("失败", "Failed") ? "star" : "sub";
  return runTone(r.state);
}
export function entries(s: Snapshot): Entry[] {
  return [
    ...(s.runs ?? []).map((r) => ({ ...r, origin: "runs" as const })),
    ...(s.audit ?? []).map((a) => ({
      time: a.time,
      title: a.action,
      origin: "audit" as const,
      category: t("权限", "Access"),
      state: a.result,
      detail: a.result,
    })),
    ...(s.calls ?? []).map((c) => ({
      time: c.time,
      title: c.task,
      origin: "calls" as const,
      category: c.name || t("模型", "Model"),
      state: c.failed ? t("失败", "Failed") : t("成功", "Success"),
      provider: c.provider,
      model: c.model,
      detail: describe(c),
    })),
    ...(s.logs ?? []).map((r) => ({ ...r, origin: "logs" as const })),
  ].sort((a, b) => b.time - a.time);
}
