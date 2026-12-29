// 主窗口和独立助手之间的内存通道。没有浏览器持久化或跨来源广播。@author Andersen
import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import type { Initial, Row } from "../bridge";
export type HistoryItem = {
  id: string;
  title: string;
  pinned: boolean;
  /** 只向历史列表传递计数和草稿存在性。 */
  mailCount?: number;
  hasDraft?: boolean;
  pending?: boolean;
  time: number;
};
// 只对可用的原始来源显示恢复入口，恢复时不切换阅读区。
export type Original = Pick<Row, "owner" | "id" | "title">;
export type ChatMail = Original &
  Partial<Pick<Row, "sender" | "time" | "folder" | "restricted">>;
// 只在助手窗口间迁移指南输入和已显示结果，不携带设置表单或重放请求。
export type GuideState = {
  topic: string;
  provider?: string;
  prompt: string;
  query: string;
  response: string;
  /** 离线条目的展示语言，不改变已有模型回答。 */
  language?: string;
  articles: { id: string; title: string; body: string }[];
};
export type Conversation = {
  guide?: GuideState;
  guideActive?: boolean;
  originals?: Original[];
  readOnly?: boolean;
  historyQuery?: string;
  /** 仅在窗口间转移已保存会话的临时输入，禁止写入配置或模型请求。 */
  drafts?: [string, { mailRefs: string; prompt: string }][];
  title?: string;
  prompt: string;
  target: string;
  toolbox: boolean;
  session?: string;
  // 已载入会话的第一轮绝对位置，跨窗口保留向前翻页能力。
  turnStart?: number;
  turns: { ask: string; answer: string; error?: string }[];
  history?: HistoryItem[];
};
export type DockEvent = {
  page?: string;
  help?: { topic: string; provider?: string };
  kind: string;
  value?: string;
  index?: number;
  state?: Conversation;
  row?: ChatMail;
  current?: ChatMail;
  attached?: ChatMail[];
  action?: { kind: string; id: number };
  prefs?: Initial;
};
export async function connect(accept: (data: DockEvent) => void) {
  if (!isTauri()) return;
  const channel = new Channel<DockEvent>();
  channel.onmessage = accept;
  await invoke("listen_window", { channel });
}
