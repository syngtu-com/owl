// @author Andersen
// 仅描述宿主可公开的跨窗口数据。邮件附件只传摘要。
export type Key = { owner: string; id: string };
export type Row = Key & {
  folder: string;
  /** 从垃圾箱移入已删除的邮件仍须遵守垃圾邮件限制。 */
  junk?: boolean;
  title: string;
  sender: string;
  /** 空值标记来自原始信封，仅用于语言切换时重绘占位。 */
  missingTitle?: boolean;
  missingRecipient?: boolean;
  /** 宿主已移除链接，仅保留允许显示的文字。 */
  titleParts?: string[];
  senderParts?: string[];
  time: number;
  starred: boolean;
  unread: boolean;
  files: number;
  restricted: boolean;
  review: boolean;
  awaiting?: boolean;
  quadrant: string | null;
  snippet: string;
};
// 规则保留宿主原始序列化结构，暂停和删除须由宿主比对原记录。
export type SourceRule = {
  owner: string | null;
  scope: "domain" | { message?: string; sender?: string };
  host: string;
  block: boolean;
  paused: boolean;
};
export type ImageSource = {
  host: string;
  count: number;
  approved: boolean;
  blocked: boolean;
  locked: boolean;
  sender: string | null;
  rules: SourceRule[];
};
// 读信、写信和恢复草稿共用附件摘要。只含文件名和字节数，不传内容或路径。
export type Attachment = { blocked?: boolean; name: string; len: number };
// 最新任务只提供当前邮件的标识、时间（秒）与固定事件说明。
export type MailTrace = {
  run: string;
  label: string;
  state: string;
  updated: number;
  /** 展开时按邮件和运行编号读取，旧宿主可内联时间线。 */
  events?: [number, string, string][];
};
export type Reading = {
  /** 仅宿主确认仍能只读回取的旧邮件可补齐。 */
  restoreLayout?: boolean;
  /** 无可用排版时区分纯文本、旧缓存和解析限制。 */
  fallback?: "plain" | "limited" | "invalid" | "missing" | null;
  trace?: MailTrace | null;
  from: string;
  to: string;
  cc: string;
  title: string;
  body: string;
  html: string | null;
  files: Attachment[];
  domains: string[];
  sources?: ImageSource[];
  approved?: string[];
  links: {
    id: number;
    /** 原信锚点只传可见标签，地址需按需回读。 */ label?: string;
    host: string;
    address?: string;
    blocked?: boolean;
  }[];
  reason: string | null;
  /** 由宿主判定的垃圾邮件来源，旧数据缺失时不推断。 */
  spamSource?: "server" | "ai" | "manual" | null;
  /** 服务器只读时，用户操作只更改本机副本。 */
  serverReadOnly?: boolean;
};
/** 所有启用邮箱共用的调度偏好。固定频率以分钟表示。 */
export type DeliveryPreferences = {
  /** 智能、固定分钟或仅手动。 */
  mode: "smart" | "1" | "3" | "5" | "15" | "30" | "manual";
  /** 应用退到后台时继续收信。 */
  background: boolean;
  /** 联网或唤醒后补齐。 */
  reconnect: boolean;
  /** 短时等待新邮件。 */
  boost: boolean;
  /** 电池或节能状态下降低轮询频率。 */
  conserve: boolean;
};
/** 仅在用户展开对应邮箱时获取，令牌仅用于本次选择。 */
export type SkippedMail = {
  /** 随机引用，不暴露服务器编号。 */
  token: string;
  /** 已发送时显示收件地址。 */
  sent: boolean;
  /** 仅展示来源类别，不提供原始服务器目录。 */
  folder?: "Inbox" | "Sent" | "Spam" | "Trash" | "Archive";
  /** 自定义目录在本地归档中显示。 */
  custom?: boolean;
  /** 收件时间，Unix 秒。 */
  time: number | null;
  /** 原信字节数，未知时仅重新查询。 */
  size: number | null;
  /** 宿主提供的固定跳过原因。 */
  reason: string;
  /** 截断的纯文本信封主题。 */
  subject: string;
  /** 截断的首个收发地址。 */
  address: string;
};
export type Account = {
  /** null 或缺省时跟随全局。 */
  deliveryMode?: DeliveryPreferences["mode"] | null;
  /** 目录清单的版本，名称仅展开后按需读取。 */
  folderVersion?: number;
  /** 最近完整检查的目录结果，轻量收信不清空。 */
  folderStatus?: {
    /** 只传固定状态，不展示服务商响应。 */
    junk: "missing" | "failed" | "ambiguous" | "checked";
    /** 本次垃圾邮件下载量。 */
    downloaded: number;
    /** 本次跳过的垃圾邮件数量。 */
    skipped: number;
    /** 任一附加目录失败。 */
    extraError: boolean;
  } | null;
  /** 最近成功检查的 Unix 秒，补收单封不更新。 */
  lastSuccess?: number | null;
  /** 下一次自动检查的预计 Unix 秒。 */
  nextCheck?: number | null;
  /** 最早恢复监听的 Unix 秒。 */
  nextLive?: number | null;
  /** 监听能力独立于收信结果，协议解析失败不能推断为不支持。 */
  liveState?: "unsupported" | "compatible" | "temporary" | null;
  /** 只限制一分钟内重复探测。 */
  probeCooldown?: boolean;
  /** 同步日志变动版本，仅展开详情时拉取。 */
  traceVersion?: number;
  /** 当前仍可查看的遗漏数量。 */
  skippedCount?: number;
  /** 增量刷新信封的版本。 */
  skippedVersion?: number;
  /** 正在补同步的单封引用。 */
  recovering?: string | null;
  /** 当前实际收信状态，和上次同步结果分开。 */
  reception?: string;
  /** 单个邮箱的重试剩余秒数。 */
  retrySeconds?: number | null;
  /** 同步会话内的状态快照，联动异常独立于收信。 */
  syncStatus?: string;
  syncLevel?: "syncing" | "error" | "warning" | "ok";
  linkError?: string;
  hasCredential?: boolean;
  simulated?: boolean;
  icon?: { glyph: string; tone: string };
  email: string;
  key: string;
  provider: string;
  enabled: boolean;
  visible: boolean;
  index: number;
  link: {
    enabled: boolean;
    star: boolean;
    seen: boolean;
    archive: boolean;
    junk: boolean;
    trash: boolean;
    confirm: boolean[];
  };
  oauth: boolean;
  imap: string;
  smtp: string;
};
export type Provider = {
  name: string;
  id: string;
  hint: string;
  imap: string;
  smtp: string;
  domains: string[];
  help: boolean;
  oauth: boolean | null;
};
export type Palette = {
  side: string;
  list: string;
  page: string;
  accent: string;
};
export type Roles = Palette & {
  dark: boolean;
  text: string;
  on_accent: string;
  edge: string;
  hover: string;
  bar: string;
  sub: string;
  dim: string;
  outline: string;
  selected: string;
  field: string;
  switch_off: string;
};
export type Appearance = {
  skin: string;
  density: string;
  hide_avatars: boolean;
  custom: Record<keyof Palette, number> | null;
};
// 顺序名称与 Rust 的 MailSort 序列化约定一致。
export type MailSort = "newest" | "oldest" | "priority" | "unread";
export type Initial = {
  /** 原生调度器保存的收信策略。 */
  delivery?: DeliveryPreferences;
  /** 旧版未设置时，双语对照默认先显示原文。 */
  translationFirst?: boolean;
  mailSort: MailSort;
  models?: { provider?: string; id: string; name: string; model: string }[];
  activeModel?: string;
  canAskGuide?: boolean;
  onDemand?: boolean;
  providers: Provider[];
  name: string;
  version: string;
  platform: string;
  debug: boolean;
  /** 旧配置使用短代码，资源表负责解析规范标签。 */
  lang: string;
  /** 同一进程内单调递增，不用于判断邮件是否变化。 */
  languageRevision?: number;
  accounts: Account[];
  all: boolean;
  active: number;
  auto: boolean;
  notifications: Record<string, boolean>;
  appearance: Appearance;
  palettes: Record<string, Roles | null>;
  proxy: {
    mode: string;
    selected: string[];
    endpoint: string;
    overrides?: Record<string, [string, string]>;
  };
  dock?: { detached: boolean; dock_width?: number; dock_height?: number };
  layout: { list_width: number | null; sidebar_collapsed: boolean | null };
};
export type Picture = { name: string; data: string };
export type Paragraph = { list?: string; align?: string };
export type Block = {
  size?: number;
  color?: number;
  family?: string;
  link?: string;
  picture?: number;
  width?: number;
  table?: string[][];
  text: string;
  bold?: boolean;
  italic?: boolean;
  strike?: boolean;
  underline?: boolean;
};
export type Draft = {
  owner?: string;
  meta?: Paragraph[];
  pictures?: Picture[];
  attachSource?: boolean;
  recovered?: boolean;
  markdown?: string | null;
  id: string;
  from: string;
  to: string;
  cc: string;
  subject: string;
  body: string;
  blocks: Block[][] | null;
  files: Attachment[];
  copy: boolean;
};
export type Pulse = {
  /** 仅传递内存中的同步和联动结果。 */
  deliveries?: Record<
    string,
    Pick<
      Account,
      | "skippedCount"
      | "skippedVersion"
      | "folderStatus"
      | "folderVersion"
      | "recovering"
      | "reception"
      | "retrySeconds"
      | "lastSuccess"
      | "nextCheck"
      | "nextLive"
      | "liveState"
      | "probeCooldown"
      | "traceVersion"
      | "syncStatus"
      | "syncLevel"
      | "linkError"
    >
  >;
  dueBatch?: number;
  revision: number;
  syncing: boolean;
  reporting?: boolean;
  status: string;
  /** 手动同步结果，未迁移的普通状态仍通过 status 展示。 */
  syncStatus?:
    "complete" | "partial" | "cancelled" | "listFailed" | "rulesFailed" | null;
  /** 仅在设备登录时短暂展示。 */
  deviceCode?: string | null;
  update: string;
  checked?: boolean;
  /** 当前阻止安装的原因。只控制提示，安装前宿主仍须重新检查并持锁。 */
  updateBlock?: string | null;
  /** 更新检查的安全错误码。界面切换语言时重新翻译。 */
  updateError?: string | null;
};

// 与 Rust Language::ALL 共用语言代码，阅读器与独立助手显示相同的目标语言。
export const translationLanguages: Readonly<Record<string, string>> = {
  "zh-Hans": "简体中文",
  en: "English",
  "zh-Hant": "繁體中文",
  ja: "日本語",
  ko: "한국어",
  fr: "Français",
  de: "Deutsch",
};
