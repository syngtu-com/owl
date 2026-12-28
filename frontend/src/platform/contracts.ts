// @author Andersen
// 仅描述宿主可公开的跨窗口数据。邮件附件只传摘要。
export type Key = { owner: string; id: string };
export type Row = Key & {
  folder: string;
  title: string;
  sender: string;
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
  events: [number, string, string][];
};
export type Reading = {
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
  links: { id: number; host: string; address?: string; blocked?: boolean }[];
  reason: string | null;
};
export type Account = {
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
  lang: string;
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
    Pick<Account, "syncStatus" | "syncLevel" | "linkError">
  >;
  dueBatch?: number;
  revision: number;
  syncing: boolean;
  reporting?: boolean;
  status: string;
  update: string;
  checked?: boolean;
  updateError?: string;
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
