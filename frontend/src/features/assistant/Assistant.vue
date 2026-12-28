<script setup lang="ts">
import {
  plainKey,
  confirmEnter,
  contextKey,
} from "../../shared/composables/keyboard";
import { viewLabel } from "../../shared/composables/mailboxScope";
import { translationLanguages } from "../../bridge";
import SegmentGroup from "../../shared/ui/SegmentGroup.vue";
// 不同邮件隔离上下文。知识库默认离线，不携带表单。@author Andersen
import { nextTick, ref, computed, watch, onBeforeUnmount } from "vue";
import {
  Grid2x2,
  ArrowDownLeft,
  Search,
  History,
  Ellipsis,
  Trash2,
  Inbox,
  WandSparkles,
  Clock,
  CalendarDays,
  ChevronRight,
  ShieldCheck,
  Pin,
  PinOff,
  Pencil,
  Check,
  Sparkles,
  ExternalLink,
  PanelRight,
  FileText,
  Languages,
  ListPlus,
  X,
  Plus,
  Send,
  Info,
  Reply,
  Settings,
  Paperclip,
  Mail,
  MessageSquare,
  ChevronDown,
  ChevronUp,
} from "lucide-vue-next";
import ProviderMark from "../../shared/icons/ProviderMark.vue";
import SettingsGuide from "./SettingsGuide.vue";
import ActionMenu from "../../shared/ui/ActionMenu.vue";
import ChatPicker from "./ChatPicker.vue";
import type { ChatMail } from "../../platform/dock";
import { call, t, initial, save, date, warn } from "../../bridge";
import type { Conversation, HistoryItem, Original } from "../../platform/dock";

const props = defineProps<{
  page: string;
  guideTopic?: string;
  guideProvider?: string;
  detached?: boolean;
  row?: ChatMail;
  current?: ChatMail;
  attached?: ChatMail[];
  action: { kind: string; id: number };
}>();
const emit = defineEmits<{
  close: [];
  detach: [];
  reply: [string];
  bindings: [ChatMail[]];
  settings: [];
  tool: [string];
}>();
const topics: Record<string, string> = {
  credentials: "凭据安全",
  safety: "安全防护",
  accounts: "邮箱管理",
  appearance: "外观",
  ai: "AI 助手",
  storage: "本地存储",
  permissions: "权限管理",
  rules: "邮件自动化",
  notifications: "通知管理",
  proxy: "网络与代理",
  activity: "活动记录",
  about: "关于 Owl",
};
const toolbox = ref(false),
  minimized = ref(false);
const inSettings = computed(() => !!props.page);
const guideActive = ref(!!props.page),
  guideUsed = ref(!!props.page),
  guideBusy = ref(false);
const transcript = ref<HTMLElement>();
const questionField = ref<HTMLInputElement>(),
  historyField = ref<HTMLInputElement>();
const currentModel = computed(() =>
  initial.value?.models?.find((m) => m.id === initial.value?.activeModel),
);
const guideView = ref<InstanceType<typeof SettingsGuide>>();
const topic = computed(
  () => props.guideTopic || topics[props.page] || "邮箱管理",
);
import { focusRow } from "../workspace/rowFocus";
import ChatTurn from "./ChatTurn.vue";
import MailBindings from "./MailBindings.vue";
import IconButton from "../../shared/ui/IconButton.vue";
import type { Proposal, Turn } from "./turn";
async function accept(v: Proposal) {
  if (!props.row || v.busy || v.added) return;
  v.busy = true;
  try {
    await call("tasks", {
      action: "proposal",
      title: v.title,
      person: v.person,
      due: v.due,
      quadrant: v.quadrant,
      mail: { id: props.row.id, owner: props.row.owner },
    });
    v.added = true;
  } finally {
    v.busy = false;
  }
}
const target = ref("");
const prompt = ref(""),
  waiting = ref(false),
  session = ref<string>(),
  history = ref<HistoryItem[]>(),
  turns = ref<Turn[]>([]);
// 只保存当前窗口最近使用的未发问题和会话引用。正文和历史按需从宿主读取。
const recent = new Map<
  string,
  { prompt: string; session?: string; title: string }
>();
const originals = ref<Original[]>();
const originalMode = computed(
  () => originals.value !== undefined && !readOnly.value,
);
const bound = computed(() =>
  originalMode.value
    ? originals.value!
    : props.attached?.length
      ? props.attached
      : props.row
        ? [props.row]
        : [],
);
const picking = ref(false),
  changing = ref(false),
  addButton = ref<HTMLButtonElement>();
const refsOf = (items: ChatMail[]) => items.map((m) => [m.owner, m.id]);
// Session.draft 不进数据库。与最近邮件相同，只保留本次助手中最近 12 个会话。
const drafts = new Map<string, { mailRefs: string; prompt: string }>();
function stashDraft() {
  const id = session.value;
  if (!id || readOnly.value || waiting.value) return;
  drafts.delete(id);
  if (!prompt.value) return;
  drafts.set(id, {
    mailRefs: JSON.stringify(refsOf(bound.value)),
    prompt: prompt.value,
  });
  if (drafts.size > 12) drafts.delete(drafts.keys().next().value!);
}
function resumeDraft(id: string) {
  const saved = drafts.get(id);
  if (
    !saved ||
    saved.mailRefs !== JSON.stringify(refsOf(bound.value)) ||
    readOnly.value
  )
    return;
  prompt.value = saved.prompt;
  drafts.delete(id);
}
function continueOriginals() {
  readOnly.value = false;
  if (session.value) resumeDraft(session.value);
  void nextTick(focusCurrent);
}
const sameMail = (a: ChatMail, b: ChatMail) =>
  a.id === b.id && a.owner === b.owner;
const available = computed(
  () => props.current && !bound.value.some((r) => sameMail(r, props.current!)),
);
let keepContext: string | undefined;
function finishPicking() {
  picking.value = false;
  nextTick(() => addButton.value?.focus());
}
async function demand(value: boolean) {
  if (changing.value || waiting.value) return;
  changing.value = true;
  try {
    await call("settings", { action: "demand", value });
    forgetPermit();
    if (initial.value) initial.value = { ...initial.value, onDemand: value };
    if (props.detached)
      await call("fromAssistant", { kind: "refreshPreferences" });
  } finally {
    changing.value = false;
  }
}
function toggleMail(mail: ChatMail) {
  return updateMails(
    bound.value.some((r) => sameMail(r, mail))
      ? bound.value.filter((r) => !sameMail(r, mail))
      : [...bound.value, mail],
  );
}
// 从邮件列表追加时，与面板选信共享会话边界、数量限制和临时授权撤销。
async function appendMails(items: ChatMail[]) {
  if (guideActive.value) await openTab("chat");
  const next = bound.value.slice();
  for (const mail of items)
    if (!next.some((r) => sameMail(r, mail))) next.push(mail);
  if (next.length !== bound.value.length) await updateMails(next);
  history.value = undefined;
  toolbox.value = minimized.value = picking.value = false;
}
async function updateMails(next: ChatMail[]) {
  if (changing.value || waiting.value || readOnly.value || guideActive.value)
    throw t(
      "请先结束当前操作或返回可编辑会话",
      "Finish the current action or resume an editable chat",
    );
  if (next.length > 20) throw t("最多关联 20 封邮件", "Up to 20 messages");
  const previous = refsOf(bound.value);
  // 绑定已交给宿主，旧会话不得在保存中途替换本次绑定对象。
  turnRequest++;
  const n = generation;
  changing.value = true;
  try {
    const keys = refsOf(next);
    await call("settings", {
      action: "bindMail",
      session: session.value,
      keys,
      previous,
    });
    if (n !== generation) return;
    forgetPermit();
    recent.clear();
    markContextBoundary();
    for (const turn of turns.value) {
      turn.replyable = false;
      turn.proposals = undefined;
    }
    const incoming = props.attached ?? (props.row ? [props.row] : []);
    keepContext =
      JSON.stringify(refsOf(incoming)) === JSON.stringify(keys)
        ? undefined
        : JSON.stringify(keys);
    originals.value = undefined;
    emit("bindings", next);
  } finally {
    changing.value = false;
  }
}
const switching = ref(false);
async function activate(event: Event) {
  const e = event.target as HTMLSelectElement;
  const id = e.value;
  e.value = initial.value?.activeModel ?? "";
  if (id === "__manage__") {
    emit("settings");
    return;
  }
  if (!id || switching.value || id === initial.value?.activeModel) return;
  switching.value = true;
  try {
    if (props.detached) {
      await call("settings", { action: "activate", value: null, id });
      await call("fromAssistant", { kind: "refreshPreferences" });
    } else await save("activate", null, { id });
    clear();
  } finally {
    switching.value = false;
  }
}

const choices = computed<Record<string, string>>(() => ({
  summary: t("总结", "Summary"),
  translate: t("翻译", "Translate"),
  tasks: t("提取待办", "Tasks"),
  reply: t("起草回复", "Draft reply"),
}));
// 仅预填一个个人写作问题。不给已有草稿追加内容，不发起模型请求。
function startQuestion(text: string) {
  if (!prompt.value) prompt.value = text;
  questionField.value?.focus();
}
const tips = computed<Record<string, string>>(() => ({
  summary: t("提炼关键结论", "Find key points"),
  translate: t("按所选语言翻译", "Use selected language"),
  tasks: t("找出行动项", "Identify next steps"),
  reply: t("准备回复草稿", "Prepare a response"),
}));
const historyQuery = ref(""),
  renaming = ref(""),
  title = ref(""),
  currentTitle = ref(""),
  readOnly = ref(false);
// 会话列表搜索保留完整标题集合，只挂载当前窗口。
const historyLimit = ref(50);
const turnStart = ref(0);
const paging = ref(false);
const matching = computed(() =>
  history.value
    ?.filter((h) =>
      h.title.toLowerCase().includes(historyQuery.value.trim().toLowerCase()),
    )
    .sort(
      (a, b) =>
        Number(b.pinned) - Number(a.pinned) ||
        Number(!b.time) - Number(!a.time) ||
        b.time - a.time,
    ),
);
function markContextBoundary() {
  const last = turns.value.at(-1);
  if (last) last.contextEnded = true;
}
const historyMenu = ref<InstanceType<typeof ActionMenu>>();
const managed = ref<HistoryItem>();
function manage(
  event: MouseEvent | KeyboardEvent,
  h: HistoryItem,
  point = false,
) {
  if (h.pending) return;
  managed.value = h;
  void historyMenu.value?.show(event, point);
}
let generation = 0,
  lastAction = 0;
// 历史读取与模型请求互不取消。新问题、绑定或切换会话会使旧的读取失效。
let turnRequest = 0;
// 临时授权不写入快照、历史或浏览器存储。只有宿主能核验范围和剩余时间。
type Permit = { token: string; seconds: number; kind: string };
const permit = ref<Permit>();
let permitTimer = 0;
function forgetPermit() {
  window.clearTimeout(permitTimer);
  permit.value = undefined;
}
async function revokePermit() {
  forgetPermit();
  await call("revokeGrant");
}
function disposePermit() {
  if (permit.value || waiting.value) void revokePermit();
}
onBeforeUnmount(disposePermit);
// 阅读选择只改变对话上下文，不打断历史搜索、标题编辑或工具操作。
function clear(keepPanel = false) {
  picking.value = false;
  keepContext = undefined;
  disposePermit();
  if (!keepPanel) {
    toolbox.value = false;
    history.value = undefined;
    historyQuery.value = "";
    renaming.value = "";
  }
  generation++;
  turnRequest++;
  readOnly.value = false;
  originals.value = undefined;
  currentTitle.value = "";
  waiting.value = false;
  turns.value = [];
  turnStart.value = 0;
  session.value = undefined;
  prompt.value = "";
}
async function submit(kind = "chat") {
  if (waiting.value || readOnly.value || changing.value || picking.value)
    return;
  const question = choices.value[kind] ?? prompt.value.trim();
  if (!question) return;
  turnRequest++;
  const n = generation;
  const input = prompt.value;
  toolbox.value = false;
  minimized.value = false;
  waiting.value = true;
  history.value = undefined;
  try {
    if (guideActive.value) return;
    const mail =
      props.row && !originalMode.value
        ? { owner: props.row.owner, id: props.row.id }
        : null;
    const answer = await call<{
      session: string;
      permit?: Permit;
      keyName?: string;
      model?: string;
      time?: number;
      answer: string;
      proposals?: Proposal[];
    }>("ask", {
      kind,
      mail,
      mails:
        originalMode.value || props.attached?.length
          ? bound.value.map(({ owner, id }) => ({ owner, id }))
          : undefined,
      target: target.value,
      session: session.value,
      permit: permit.value?.token,
      prompt: question,
    });
    if (n === generation) {
      session.value = answer.session;
      forgetPermit();
      if (answer.permit) {
        permit.value = answer.permit;
        permitTimer = window.setTimeout(
          forgetPermit,
          answer.permit.seconds * 1000,
        );
      }
      turns.value.push({
        ask: question,
        answer: answer.answer,
        keyName: answer.keyName,
        model: answer.model,
        time: answer.time,
        proposals: answer.proposals,
      });
      if (kind === "chat" && input === prompt.value) prompt.value = "";
      // 只滚动当前会话的内容区，长回复从问题处开始读，不改变输入焦点。
      void nextTick(() => {
        const area = transcript.value;
        if (
          n !== generation ||
          !area ||
          guideActive.value ||
          history.value ||
          minimized.value
        )
          return;
        const latest = area.querySelector<HTMLElement>(
          ".chat-turn:last-of-type",
        );
        if (latest)
          area.scrollTop +=
            latest.getBoundingClientRect().top -
            area.getBoundingClientRect().top -
            12;
      });
    }
  } finally {
    if (n === generation) waiting.value = false;
  }
}
async function clearHistory() {
  await call("settings", { action: "clearHistory" });
  recent.clear();
  drafts.clear();
  clear();
  await showHistory();
}
async function showHistory() {
  toolbox.value = false;
  history.value = [];
  // 目录是独立的全局列表。切邮件不丢结果，反复打开时只接收最近一次。
  const list = history.value;
  const rows = await call<HistoryItem[]>("config", { page: "history" });
  if (history.value === list)
    history.value = rows.map((h) => ({
      ...h,
      hasDraft:
        h.hasDraft ||
        drafts.has(h.id) ||
        (h.id === session.value && !waiting.value && !!prompt.value),
    }));
}
async function changeHistory(
  action: string,
  id: string,
  value?: string | boolean,
) {
  await call("settings", { action, id, value });
  if (action === "deleteSession") {
    drafts.delete(id);
    for (const [key, v] of recent) if (v.session === id) recent.delete(key);
  }
  if (id === session.value) {
    if (action === "deleteSession") {
      clear();
      return showHistory();
    }
    if (action === "renameSession") currentTitle.value = String(value);
  }
  if (!history.value) return;
  renaming.value = "";
  await showHistory();
  if (history.value) await nextTick(focusCurrent);
}
// 切换到历史只显示原范围，遇到来源错位须另行确认。不可用的来源只能阅读历史。
async function previous(
  h: Pick<HistoryItem, "id" | "title">,
  restoring = false,
) {
  const n = ++turnRequest;
  const list = history.value;
  const saved = await call<{
    mails: [string, string][];
    turns: typeof turns.value;
    start?: number;
    originals?: Original[];
    pending?: boolean;
    contextEmpty?: boolean;
  }>("config", { page: "turns", id: h.id });
  if (n !== turnRequest || (!restoring && (!list || list !== history.value)))
    return;
  // 自动恢复前已清空上一封邮件。不要在异步结果返回时再次重置用户的面板和输入。
  if (!restoring) {
    stashDraft();
    clear();
  }
  readOnly.value =
    JSON.stringify(saved.mails) !==
      JSON.stringify(bound.value.map((m) => [m.owner, m.id])) ||
    !!saved.pending;
  if (readOnly.value && !saved.pending && saved.originals)
    originals.value = saved.originals;
  session.value = h.id;
  if (!readOnly.value && !restoring) resumeDraft(h.id);
  currentTitle.value = h.title;
  turns.value = saved.turns;
  turnStart.value = saved.start ?? 0;
  if (saved.contextEmpty) markContextBoundary();
  if (!restoring)
    await nextTick(() => {
      if (readOnly.value)
        transcript.value
          ?.querySelector<HTMLElement>(".history-readonly")
          ?.focus({ preventScroll: true });
      else focusCurrent();
      if (transcript.value) transcript.value.scrollTop = 0;
    });
}
// 向前翻页不触发模型、授权或上下文变更，保留视口中的消息。
async function earlier() {
  const id = session.value,
    before = turnStart.value,
    current = turns.value;
  if (!id || !before || paging.value) return;
  paging.value = true;
  try {
    const result = await call<{ start: number; turns: typeof turns.value }>(
      "config",
      { page: "turns", id, before },
    );
    if (
      session.value !== id ||
      current !== turns.value ||
      before !== turnStart.value
    )
      return;
    const area = transcript.value;
    const height = area?.scrollHeight ?? 0;
    current.unshift(...result.turns);
    turnStart.value = result.start;
    await nextTick();
    if (area && current === turns.value)
      area.scrollTop += area.scrollHeight - height;
  } finally {
    paging.value = false;
  }
}
// 区分邮箱、原信和附件顺序，设置助手独立，禁止自动重发。
watch(
  () =>
    JSON.stringify([
      props.row?.owner,
      props.row?.id,
      props.attached?.map((v) => [v.owner, v.id]),
    ]),
  async (key, old) => {
    // 设置子页变化只更新指南，不改变邮件会话。
    if (
      keepContext !== undefined &&
      keepContext === JSON.stringify(refsOf(bound.value))
    ) {
      keepContext = undefined;
      return;
    }
    if (
      old &&
      !readOnly.value &&
      !originalMode.value &&
      (prompt.value || session.value)
    ) {
      recent.set(old, {
        prompt: prompt.value,
        session: session.value,
        title: currentTitle.value,
      });
      if (recent.size > 12) recent.delete(recent.keys().next().value!);
    }
    clear(true);

    const remembered = recent.get(key);
    recent.delete(key);
    if (
      remembered &&
      !props.row?.restricted &&
      !props.attached?.some((m) => m.restricted)
    ) {
      prompt.value = remembered.prompt;
      if (
        remembered.session &&
        (!props.action.id || props.action.id === lastAction)
      )
        await previous(
          { id: remembered.session, title: remembered.title },
          true,
        );
    }
  },
  { immediate: true },
);
watch(
  () => props.action,
  async () => {
    lastAction = props.action.id;
    if (props.action.id) {
      guideActive.value = false;
      // 阅读器的快捷操作只能作用于当前原信。
      if (readOnly.value || originalMode.value) clear();
      await submit(props.action.kind);
    }
  },
  { immediate: true },
);
// 切换窗口不重新调用模型，只传递用户可见的对话内容。
function snapshot(): Conversation {
  disposePermit();
  return {
    guide: guideView.value?.snapshot(),
    guideActive: guideActive.value,
    originals: originals.value,
    readOnly: readOnly.value,
    title: currentTitle.value,
    historyQuery: historyQuery.value,
    drafts: Array.from(drafts.entries()),
    prompt: prompt.value,
    turns: turns.value,
    turnStart: turnStart.value,
    session: session.value,
    history: history.value,
    target: target.value,
    toolbox: toolbox.value,
  };
}
function restore(v: Conversation) {
  clear();
  originals.value = v.originals;
  readOnly.value = !!v.readOnly;
  currentTitle.value = v.title ?? "";
  historyQuery.value = v.historyQuery ?? "";
  drafts.clear();
  for (const [id, draft] of v.drafts?.slice(-12) ?? []) drafts.set(id, draft);
  prompt.value = v.prompt;
  turns.value = v.turns;
  turnStart.value = v.turnStart ?? 0;
  session.value = v.session;
  history.value = v.history;
  target.value = v.target;
  toolbox.value = v.toolbox;
  guideActive.value = !!v.guideActive;
  guideUsed.value = !!v.guide || guideActive.value;
  if (v.guide)
    nextTick(() => {
      if (v.guide) guideView.value?.restore(v.guide);
    });
}
function copy(value: string) {
  return navigator.clipboard.writeText(value);
}
// 限定两种单次历史处理。候选数量和确认内容均由宿主确定。
const batch = ref(false),
  stopping = ref(false),
  batchStatus = ref("");
async function processHistory(skill: "Quadrant" | "Extract") {
  if (batch.value) return;
  batch.value = true;
  batchStatus.value = "";
  try {
    const result = await call<{
      applied: number;
      pending: number;
      failed: number;
      stopped: boolean;
    }>("historyBatch", { skill });
    batchStatus.value =
      (result.stopped ? t("已停止 · ", "Stopped · ") : "") +
      t("已处理 ", "Processed ") +
      result.applied +
      t(" · 待审批 ", " · Pending ") +
      result.pending +
      t(" · 失败 ", " · Failed ") +
      result.failed;
  } finally {
    batch.value = false;
    stopping.value = false;
  }
}
async function stopHistory() {
  await call("cancelAutomation");
  stopping.value = true;
}
// 同一套标题栏和导航供停靠与独立窗口复用。指南的草稿始终与邮件问题隔离。
const tabs = computed(() => [
  { id: "chat", icon: MessageSquare, label: t("对话", "Chat") },
  { id: "history", icon: Clock, label: t("历史", "History") },
  { id: "tools", icon: Grid2x2, label: t("工具箱", "Tools") },
  ...(props.page || guideActive.value
    ? [{ id: "guide", icon: Info, label: t("设置指南", "Guide") }]
    : []),
]);
const tab = computed(() =>
  guideActive.value
    ? "guide"
    : history.value
      ? "history"
      : toolbox.value
        ? "tools"
        : "chat",
);
// 页签切换和独立窗口恢复时只聚焦当前可见的输入框，不提交、不触发检索。
function focusCurrent() {
  if (minimized.value || picking.value) return;
  if (tab.value === "guide") guideView.value?.focus();
  else if (tab.value === "chat")
    questionField.value?.focus({ preventScroll: true });
  else if (tab.value === "history")
    historyField.value?.focus({ preventScroll: true });
}
watch(historyQuery, () => {
  historyLimit.value = 50;
  if (history.value && transcript.value) transcript.value.scrollTop = 0;
});
function historyKeys(event: KeyboardEvent, item?: HistoryItem) {
  if (item && contextKey(event)) return manage(event, item);
  if (!plainKey(event)) return;
  if (event.key === "Escape" && historyQuery.value) {
    event.preventDefault();
    event.stopPropagation();
    historyQuery.value = "";
    historyField.value?.focus();
    return;
  }
  focusRow(
    event,
    transcript.value,
    ".history-item > button.grow",
    historyField.value,
  );
}
function editTitle(h: HistoryItem) {
  renaming.value = h.id;
  title.value = h.title;
  void nextTick(() =>
    transcript.value
      ?.querySelector<HTMLInputElement>(".history-item input")
      ?.select(),
  );
}
// 输入法确认候选词时不要阻断回车，也不要把它当作保存标题。
function titleKey(event: KeyboardEvent, id: string) {
  if (!plainKey(event)) return;
  if (event.key === "Escape") {
    event.stopPropagation();
    cancelTitle();
  } else if (confirmEnter(event)) {
    event.stopPropagation();
    if (title.value.trim())
      void changeHistory("renameSession", id, title.value.trim()).catch(warn);
  }
}
function cancelTitle() {
  renaming.value = "";
  void nextTick(focusCurrent);
}
async function openTab(id: string) {
  if (changing.value || switching.value) return;
  if (id !== "guide" && guideActive.value) guideView.value?.stopPending();
  picking.value = false;
  renaming.value = "";
  guideActive.value = id === "guide";
  if (guideActive.value) guideUsed.value = true;
  // 焦点跟随面板首帧。历史查询可能在用户移到其他输入框后才返回。
  if (id === "history") {
    const loading = showHistory();
    void nextTick(() => {
      if (tab.value === "history") focusCurrent();
    });
    return loading;
  } else {
    history.value = undefined;
    toolbox.value = id === "tools";
  }
  await nextTick();
  if (id !== tab.value) return;
  focusCurrent();
}
// 新会话不复用旧的模型许可或正在编辑的标题。
function newChat() {
  stashDraft();
  guideView.value?.reset();
  clear();
  minimized.value = false;
  void openTab("chat");
}
defineExpose({
  focusCurrent,
  stopGuide: () => guideActive.value && guideView.value?.stopPending(),
  snapshot,
  restore,
  appendMails,
});
</script>
<template>
  <aside class="assistant" :class="{ minimized }">
    <div class="assistant-head">
      <div class="bar tools">
        <span class="bar assistant-title"
          ><Sparkles /><b>{{ t("AI 助手", "AI assistant") }}</b></span
        >
        <div class="assistant-model">
          <ProviderMark
            v-if="currentModel?.provider"
            :provider="currentModel.provider"
          />
          <select
            data-assistant-model
            :title="
              currentModel
                ? currentModel.name + ' · ' + currentModel.model
                : t('选择 API Key', 'Select API Key')
            "
            :aria-label="t('当前模型', 'Active model')"
            :disabled="waiting || switching || guideBusy || page === 'ai'"
            :value="initial?.activeModel || ''"
            @change="activate"
          >
            <option disabled hidden value="">
              {{ t("选择 API Key", "Select API Key") }}
            </option>
            <option
              v-for="m in initial?.models"
              :key="m.id"
              :data-provider-icon="m.provider"
              :value="m.id"
            >
              {{ m.name }} · {{ m.model }}
            </option>
            <option value="__manage__">
              {{ t("管理 API Key…", "Manage API keys…") }}
            </option>
          </select>
        </div>
        <IconButton
          :label="t('新会话', 'New chat')"
          :disabled="changing || switching"
          @click="newChat"
        >
          <Plus />
        </IconButton>
        <IconButton :label="t('模型设置', 'Models')" @click="$emit('settings')">
          <Settings />
        </IconButton>
        <IconButton
          :label="
            detached
              ? t('停靠到邮件工作区', 'Dock assistant')
              : t('在独立窗口打开', 'Open in separate window')
          "
          :disabled="waiting || changing || guideBusy || switching"
          @click="$emit('detach')"
        >
          <PanelRight v-if="detached" /><ExternalLink v-else />
        </IconButton>
        <IconButton
          v-if="!detached"
          :label="
            minimized
              ? t('展开助手', 'Expand assistant')
              : t('收起助手', 'Collapse assistant')
          "
          :aria-expanded="!minimized"
          @click="minimized = !minimized"
        >
          <ChevronUp v-if="minimized" /><ChevronDown v-else /></IconButton
        ><IconButton
          v-if="!detached || !initial?.platform?.startsWith('windows')"
          :label="t('关闭助手', 'Close assistant')"
          @click="$emit('close')"
        >
          <X />
        </IconButton>
      </div>
      <SegmentGroup
        as="nav"
        v-if="!minimized"
        class="bar ai-tabs"
        :aria-label="t('助手功能', 'Assistant panels')"
      >
        <button
          v-for="item in tabs"
          :key="item.id"
          :data-panel="item.id"
          :class="{ active: tab === item.id }"
          :aria-pressed="tab === item.id"
          :disabled="changing || switching"
          @click="openTab(item.id)"
        >
          <component :is="item.icon" />{{ item.label }}
        </button>
      </SegmentGroup>
    </div>
    <section
      v-if="guideUsed"
      v-show="guideActive && !minimized"
      class="guide-panel"
    >
      <SettingsGuide
        ref="guideView"
        :topic="topic"
        :provider="guideProvider"
        @busy="guideBusy = $event"
      />
    </section>
    <ChatPicker
      v-if="!guideActive && !minimized && picking"
      :bound="bound"
      :busy="changing || waiting"
      :in-settings="inSettings"
      @toggle="toggleMail"
      @done="finishPicking"
      @demand="demand"
    />
    <template v-else-if="!guideActive && !minimized">
      <div class="bindings" v-if="!history && !readOnly && !toolbox">
        <div class="bar wrap" v-if="permit">
          <small class="grow"
            ><ShieldCheck /> {{ permit.kind }} ·
            {{ t("本会话临时允许", "Session access") }}</small
          >
          <button @click="revokePermit">
            {{ t("撤销授权", "Revoke access") }}
          </button>
        </div>
        <b
          class="session-label ellipsis"
          :title="currentTitle || turns[0]?.ask"
          >{{ currentTitle || turns[0]?.ask || t("新会话", "New chat") }}</b
        >
        <div class="bar binding-controls">
          <small class="grow" v-if="bound.length"
            >{{
              initial?.onDemand
                ? t("按需读取", "On demand")
                : t("关联邮件", "Linked mail")
            }}
            ·
            {{ bound.length }}
            {{ t("封", "messages") }}</small
          >
          <small v-if="!bound.length" class="grow">{{
            t("未附带邮件", "No messages attached")
          }}</small><button
            v-if="available"
            :title="t('附带当前邮件', 'Attach current message')"
            :disabled="waiting || changing || bound.length >= 20"
            @click="toggleMail(current!)"
          >
            <Mail />
          </button>
          <button
            ref="addButton"
            class="attach-action"
            :disabled="waiting || changing"
            @click="picking = true"
          >
            <Paperclip />{{ t("添加邮件", "Add mail") }}
          </button>
        </div>
        <MailBindings
          :bound="bound"
          :busy="waiting || changing"
          @remove="toggleMail"
        />
      </div>
      <div v-if="history && !toolbox" class="history-header">
        <h3 class="bar section-caption">
          <History />{{ t("会话历史", "Conversations")
          }}<small>{{ matching?.length ?? 0 }}</small
          ><span class="grow local-history">{{
            t("仅保存到本机", "On this device")
          }}</span>
        </h3>
        <div class="bar search-history">
          <Search />
          <input
            ref="historyField"
            @keydown="historyKeys"
            :aria-label="t('搜索会话标题', 'Search conversations')"
            v-model="historyQuery"
            type="search"
            :placeholder="t('搜索会话标题', 'Search conversations')"
          />
        </div>
      </div>
      <div v-if="toolbox" class="stack scroll toolbox">
        <h3 class="bar section-caption">
          <CalendarDays />{{ t("报告与日程", "Reports and schedules") }}
        </h3>
        <small>{{
          viewLabel +
          t(
            " · 选择报告后可调整生成范围",
            " · Choose a report to adjust its scope",
          )
        }}</small>
        <button
          v-for="weekly in [true, false]"
          :key="String(weekly)"
          :data-tool="weekly ? 'weekly' : 'daily'"
          class="bar outline tool-card"
          :disabled="waiting || inSettings"
          @click="$emit('tool', weekly ? 'weekly' : 'daily')"
        >
          <CalendarDays v-if="weekly" /><Clock v-else />
          <span class="grow"
            ><b>{{
              weekly
                ? t("本周工作报告", "Weekly report")
                : t("昨日重要邮件汇总", "Yesterday’s important mail")
            }}</b>
            <small>{{
              weekly
                ? t("进展、风险和下一步", "Progress, risks and next steps")
                : t("昨天仍未处理的重要来信", "Important mail awaiting a reply")
            }}</small></span
          ><ChevronRight />
        </button>
        <div class="bar wrap">
          <button
            data-tool="library"
            :disabled="inSettings"
            @click="$emit('tool', 'library')"
          >
            <FileText />{{ t("查看智能报告", "Reports") }}
          </button>
          <button
            data-tool="scheduled"
            :disabled="inSettings"
            @click="$emit('tool', 'scheduled')"
          >
            <Settings />{{ t("定时设置", "Schedule") }}
          </button>
        </div>
        <div class="stack panel">
          <b class="bar section-caption"
            ><Inbox />{{ t("处理历史收件", "Process past mail") }}</b
          >
          <small>{{
            viewLabel +
            t(
              " · 每次最多 50 封，跳过已处理和受限邮件。不改变自动化开关。",
              " · Up to 50 eligible messages. Automation settings stay unchanged.",
            )
          }}</small>
          <div class="bar wrap">
            <button
              data-tool="quadrant"
              :disabled="batch || waiting"
              @click="processHistory('Quadrant')"
            >
              <Grid2x2 />{{ t("四象限分类", "Prioritize") }}
            </button>
            <button
              data-tool="extract"
              :disabled="batch || waiting"
              @click="processHistory('Extract')"
            >
              <ListPlus />{{ t("提取待办", "Extract tasks") }}
            </button>
          </div>
          <small role="status" v-if="batchStatus">{{ batchStatus }}</small>
          <button v-if="batch" :disabled="stopping" @click="stopHistory">
            {{
              stopping
                ? t("正在停止…", "Stopping…")
                : t("停止后续处理", "Stop after current item")
            }}
          </button>
          <button
            data-tool="approvals"
            :disabled="inSettings"
            @click="$emit('tool', 'approvals')"
          >
            <ShieldCheck />{{ t("审批记录", "Approvals") }}
          </button>
        </div>
        <b class="bar section-caption"
          ><Mail />{{ t("当前邮件", "Current mail") }}</b
        >
        <button
          v-for="(label, kind) in choices"
          class="outline"
          :disabled="
            waiting ||
            originalMode ||
            (!row && (kind !== 'summary' || !attached?.length)) ||
            row?.restricted
          "
          @click="submit(kind)"
        >
          <component
            :is="
              (
                {
                  summary: FileText,
                  translate: Languages,
                  tasks: ListPlus,
                  reply: Reply,
                } as Record<string, unknown>
              )[kind]
            "
          />{{ label }}
        </button>
        <small>{{
          t(
            "多封邮件可综合总结或直接提问。翻译、提取待办和回复需选择单封邮件。",
            "Select one message for translation, tasks or replies.",
          )
        }}</small>
      </div>
      <div
        v-else
        class="stack scroll transcript"
        :class="{
          'new-session': !turns.length && !history && !waiting && !readOnly,
          'history-list': !!history,
        }"
        ref="transcript"
      >
        <div
          v-if="!turns.length && !history && !waiting && !readOnly"
          class="welcome"
        >
          <div class="bar welcome-brand">
            <img src="../../../../assets/owl.png" alt="" width="44" />
            <h3>{{ t("需要我帮你处理什么？", "How can I help?") }}</h3>
          </div>
          <small>{{
            t(
              "总结邮件、整理待办，或告诉我怎样回复。",
              "Summarize mail, extract tasks or draft a reply.",
            )
          }}</small>
          <div v-if="!row && !attached?.length && !prompt" class="starters">
            <button
              v-for="item in [
                t('帮我写一封礼貌的跟进邮件', 'Draft a polite follow-up'),
                t(
                  '帮我拟一个简短的会议邀请',
                  'Draft a short meeting invitation',
                ),
              ]"
              :key="item"
              :title="t('填入问题，确认后提问', 'Fill in question for review')"
              @click="startQuestion(item)"
            >
              <WandSparkles /><span class="grow">{{ item }}</span
              ><ArrowDownLeft />
            </button>
          </div>
        </div>
        <template v-if="history">
          <small class="no-history" v-if="!matching?.length">{{
            t("没有符合条件的会话", "No matching conversations")
          }}</small>
          <button
            class="danger"
            v-if="!detached && history?.length"
            :disabled="waiting"
            @click="clearHistory"
          >
            {{ t("清空全部对话", "Clear all chats") }}
          </button>
          <template
            v-for="(h, i) in matching?.slice(0, historyLimit)"
            :key="h.id"
          >
            <small
              class="history-group"
              v-if="!i || matching?.[i - 1]?.pinned !== h.pinned"
            >
              {{
                h.pinned
                  ? t("置顶", "Pinned")
                  : t("最近会话", "Recent conversations")
              }}
            </small>
            <div
              class="bar history-item"
              :class="{ current: session === h.id }"
            >
              <template v-if="renaming === h.id">
                <input
                  class="grow"
                  v-model="title"
                  @keydown="titleKey($event, h.id)"
                  maxlength="80"
                  :aria-label="t('会话标题', 'Title')"
                />
                <button
                  :disabled="!title.trim()"
                  :title="t('保存标题', 'Save title')"
                  @click="changeHistory('renameSession', h.id, title.trim())"
                >
                  <Check />
                </button>
                <button :title="t('取消', 'Cancel')" @click="cancelTitle">
                  <X />
                </button>
              </template>
              <template v-else>
                <button
                  class="grow"
                  @click="previous(h)"
                  @keydown="historyKeys($event, h)"
                  :title="h.title"
                  :aria-current="session === h.id ? 'true' : undefined"
                  @contextmenu.prevent.stop="manage($event, h, true)"
                >
                  <Mail v-if="h.mailCount" /><MessageSquare v-else />
                  <span class="history-summary grow">
                    <span class="ellipsis" dir="auto">{{ h.title }}</span>
                    <small class="ellipsis"
                      >{{
                        h.pending
                          ? t("处理中", "Running")
                          : h.hasDraft
                            ? t("草稿", "Draft")
                            : h.time
                              ? date(h.time / 1000)
                              : t("尚未提问", "No questions yet")
                      }}<template v-if="h.mailCount">
                        · {{ h.mailCount }} {{ t("封", "messages") }}</template
                      ></small
                    >
                  </span>
                </button>
                <button
                  :disabled="h.pending"
                  @click="changeHistory('pinSession', h.id, !h.pinned)"
                  :class="{ active: h.pinned }"
                  :title="h.pinned ? t('取消置顶', 'Unpin') : t('置顶', 'Pin')"
                >
                  <PinOff v-if="h.pinned" /><Pin v-else />
                </button>
                <button
                  :disabled="h.pending"
                  @click="editTitle(h)"
                  :title="t('重命名', 'Rename')"
                >
                  <Pencil />
                </button>
                <button
                  :disabled="h.pending"
                  class="history-more"
                  :aria-label="t('管理会话 ', 'Manage conversation ') + h.title"
                  aria-haspopup="menu"
                  :aria-expanded="managed?.id === h.id"
                  :title="t('管理会话', 'Manage conversation')"
                  @click="manage($event, h)"
                  @keydown.down.prevent="manage($event, h)"
                >
                  <Ellipsis />
                </button>
              </template>
            </div>
          </template>
          <button
            v-if="matching && matching.length > historyLimit"
            @click="historyLimit += 50"
          >
            {{ t("加载更多会话", "Load more conversations") }}
          </button>
          <ActionMenu
            ref="historyMenu"
            :label="t('管理会话', 'Manage conversation')"
            @closed="managed = undefined"
          >
            <template v-if="managed">
              <button
                role="menuitem"
                @click="
                  changeHistory('pinSession', managed.id, !managed.pinned)
                "
              >
                <PinOff v-if="managed.pinned" /><Pin v-else />{{
                  managed.pinned ? t("取消置顶", "Unpin") : t("置顶", "Pin")
                }}
              </button>
              <button role="menuitem" @click="editTitle(managed)">
                <Pencil />{{ t("重命名", "Rename") }}
              </button>
              <button
                role="menuitem"
                class="danger"
                :title="t('删除对话', 'Delete conversation')"
                @click="changeHistory('deleteSession', managed.id)"
              >
                <Trash2 />{{ t("删除对话", "Delete conversation") }}
              </button>
            </template>
          </ActionMenu>
        </template>
        <template v-else>
          <small v-if="readOnly" tabindex="-1" class="history-readonly">{{
            t(
              "当前仅查看历史，不会引入正在阅读的邮件。",
              "Read-only history. Your current selection is excluded.",
            )
          }}</small>
          <div v-if="readOnly && originals" class="panel stack">
            <small v-for="m in originals" class="ellipsis">{{ m.title }}</small>
            <button class="outline" @click="continueOriginals">
              {{
                originals.length
                  ? t("沿用原邮件继续对话", "Continue with original messages")
                  : t("不关联邮件继续对话", "Continue without mail")
              }}
            </button>
          </div>
          <button v-if="turnStart" :disabled="paging" @click="earlier">
            {{ t("查看更早的对话", "Show earlier messages") }}
          </button>
          <ChatTurn
            v-for="(v, index) in turns"
            :key="turnStart + index"
            :v="v"
            :can-edit="!readOnly && !waiting && !prompt && !changing"
            @reuse="startQuestion"
            :can-reply="!!(!originalMode && !readOnly && row && session)"
            @accept="accept"
            @copy="copy"
            @reply="emit('reply', $event)"
          />
          <small
            v-if="turns.at(-1)?.contextEnded && !readOnly"
            class="bar context-note"
            ><Info />{{
              t(
                "上下文已变更。上方历史仅供查看，不会随下次提问发送。",
                "Context changed. Earlier turns are for reference and will not be sent with your next question.",
              )
            }}</small
          > </template
        ><small v-if="waiting" role="status" class="bar working"
          ><Sparkles />{{ t("正在处理…", "Working…") }}</small
        >
      </div>
      <template v-if="!toolbox && !history && !readOnly"
        ><button
          v-if="!originalMode && attached?.length && !toolbox"
          @click="submit('summary')"
          :disabled="waiting"
        >
          <Sparkles />{{ t("综合总结", "Summarize selection") }}
        </button>
        <div
          class="bar wrap suggestions"
          :class="{ 'start-actions': !turns.length && !waiting }"
          v-if="!originalMode && row && !row.restricted && !toolbox"
        >
          <button
            v-for="(label, kind) in choices"
            :aria-label="label"
            :disabled="waiting"
            @click="submit(kind)"
          >
            <component
              :is="
                (
                  {
                    summary: FileText,
                    translate: Languages,
                    tasks: ListPlus,
                    reply: Reply,
                  } as Record<string, unknown>
                )[kind]
              "
            /><span>{{ label }}</span
            ><small v-if="!turns.length && !waiting">{{ tips[kind] }}</small>
          </button>
        </div>
        <select
          v-if="row && !originalMode"
          class="target-language"
          :aria-label="t('译文语言', 'Translation language')"
          v-model="target"
        >
          <option value="">
            {{ t("自动选择译文语言", "Automatic translation language") }}
          </option>
          <option v-for="(v, k) in translationLanguages" :value="k">
            {{ v }}
          </option>
        </select>
        <form class="bar ask-form" @submit.prevent="submit()">
          <MessageSquare aria-hidden="true" />
          <input
            class="grow"
            ref="questionField"
            v-model="prompt"
            :aria-label="t('输入问题', 'Ask a question')"
            :placeholder="t('输入问题…', 'Ask a question…')"
            required
          /><button class="primary" :disabled="waiting">
            <Send />{{ t("提问", "Ask") }}
          </button>
        </form></template
      >
    </template>
  </aside>
</template>

<style scoped>
.guide-panel {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
}
.assistant-head {
  flex: none;
  container-type: inline-size;
}
.assistant-title {
  flex: none;
  gap: 5px;
  margin-right: auto;
}
.assistant-title svg {
  color: var(--accent);
}
.assistant-model {
  position: relative;
  flex: 0 1 132px;
  min-width: 0;
}
.assistant-model :deep(.provider-mark),
.assistant-model > svg {
  position: absolute;
  top: 50%;
  transform: translateY(-50%);
  left: 5px;
  pointer-events: none;
  width: 15px;
  height: 15px;
}
.assistant .tools .assistant-model select {
  background-color: transparent;
  border-color: transparent;
  width: 100%;
  margin: 0;
  min-width: 0;
  text-overflow: ellipsis;
  cursor: pointer;
  padding-left: 5px;
  color: var(--sub);
}
.assistant .tools .assistant-model :not(select) + select {
  padding-left: 24px;
}
.assistant .tools .assistant-model select:enabled:hover,
.assistant .tools .assistant-model select[aria-expanded="true"] {
  background-color: var(--wash);
}
.assistant .tools .assistant-model select:disabled {
  cursor: default;
}
.assistant .tools button {
  width: 30px;
  height: 30px;
}
.assistant .tools {
  gap: 3px;
}
.ai-tabs {
  flex: none;
  gap: 3px;
  padding: 6px 10px;
}
.ai-tabs button {
  gap: 4px;
  min-height: 31px;
}
.ai-tabs button.active {
  background: var(--selected);
  color: var(--accent);
}
.assistant .ai-tabs {
  padding: 7px 9px;
  gap: 3px;
  justify-content: stretch;
}
.assistant .ai-tabs button {
  justify-content: center;
  flex: 1 1 auto;
  min-width: 0;
  font-weight: 550;
  padding: 5px;
  color: var(--sub);
  border-radius: var(--radius-control);
}
.assistant .ai-tabs button svg {
  width: 15px;
  height: 15px;
}
.assistant .ai-tabs button.active {
  font-weight: 650;
  color: var(--accent);
}
.assistant-head .tools {
  background: var(--side);
}
.assistant .assistant-title svg {
  width: 18px;
  height: 18px;
}
.assistant .session-label {
  display: block;
  font-size: var(--body-size);
  font-weight: 650;
}
.assistant .bindings .binding-controls {
  gap: 3px;
  min-height: 31px;
}
.assistant .bindings .binding-controls small {
  font-size: var(--caption);
  color: var(--dim);
}
.assistant .binding-controls button {
  min-height: 28px;
  padding: 4px 6px;
}
.assistant .binding-controls .attach-action {
  color: var(--accent);
  gap: 4px;
}
.assistant .transcript {
  gap: 10px;
  padding: 12px;
  scroll-padding: 12px;
}
.transcript > * {
  flex-shrink: 0;
}
.assistant .welcome {
  margin: auto 0;
  padding: 12px 6px;
  line-height: 1.55;
}
.assistant .welcome h3 {
  font-size: var(--section-title);
  letter-spacing: -0.02em;
  margin-top: 9px;
}
.assistant .welcome img {
  border-radius: 12px;
  display: block;
  margin: auto;
}
.assistant .welcome small {
  margin: 0 auto;
  max-width: 235px;
  color: var(--sub);
  font-size: var(--caption);
  text-wrap: balance;
}
.assistant .working {
  color: var(--sub);
  font-size: var(--caption);
}
.assistant .working svg {
  color: var(--accent);
}
.assistant .history-item {
  gap: 2px;
}
.assistant .history-item button {
  text-align: left;
  min-height: 32px;
  padding: 5px;
}
.assistant .history-item button:not(.grow) {
  color: var(--sub);
}
.assistant .history-item button.active {
  color: var(--accent);
}

.assistant .suggestions {
  padding: 6px 8px 1px;
  justify-content: space-between;
  gap: 2px;
}
.assistant .suggestions button {
  font-size: var(--caption);
  padding: 5px 4px;
  gap: 4px;
  flex: 1 1 auto;
  min-height: 30px;
  color: var(--sub);
}
.assistant .suggestions button:hover {
  color: var(--text);
}
.assistant .suggestions button svg {
  width: 14px;
  height: 14px;
  color: var(--accent);
}
.assistant .target-language {
  margin: 3px 10px 7px;
  color: var(--sub);
  background-color: var(--list);
  border-color: var(--edge);
  height: 30px;
}
.assistant form.ask-form {
  gap: 7px;
  padding: 10px;
  background: var(--list);
}
.assistant .ask-form input,
.assistant .ask-form button {
  height: var(--control-height);
}
.assistant .ask-form button {
  padding-inline: 10px;
}
@container (width < 342px) {
  .ai-tabs {
    gap: 1px;
    padding-inline: 6px;
  }
  .assistant .ai-tabs button {
    padding-inline: 3px;
  }
  .assistant .tools {
    gap: 1px;
    padding: 0 5px;
  }
  .assistant .tools button {
    width: 26px;
  }
}
@container (width < 300px) {
  .assistant .ai-tabs button {
    font-size: 11px;
    padding-inline: 3px;
  }
  .assistant .tools button {
    width: 24px;
  }
  .assistant-title b {
    font-size: 13px;
  }
}
.work-area.bottom-dock .assistant:not(.minimized) .assistant-head {
  display: flex;
  align-items: center;
  min-height: 44px;
  gap: 3px;
  padding: 0 7px;
  border-bottom: 1px solid var(--line);
}
.work-area.bottom-dock .assistant:not(.minimized) .assistant-head .tools {
  display: contents;
}
.work-area.bottom-dock .assistant:not(.minimized) .assistant-title {
  order: -2;
  margin-right: 8px;
}
.work-area.bottom-dock .assistant:not(.minimized) .ai-tabs {
  order: -1;
  border: 0;
  padding: 0;
  margin-right: auto;
}
.work-area.bottom-dock .assistant:not(.minimized) .assistant-model {
  flex-basis: 175px;
}

.toolbox {
  gap: 9px;
}
.toolbox > * {
  flex-shrink: 0;
}
.toolbox .panel {
  gap: 8px;
  padding: 10px;
  background: var(--list);
}
.tool-card {
  padding: 10px;
  gap: 10px;
  text-align: left;
}
.tool-card > svg:first-child {
  color: var(--accent);
}
.work-area.bottom-dock .assistant:not(.minimized) .bindings {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 2px 8px;
  padding: 4px 9px;
}
.work-area.bottom-dock .assistant .session-label {
  max-width: 28%;
}
.work-area.bottom-dock .assistant .binding-controls {
  flex: 1 1 54%;
  min-width: 192px;
}
.work-area.bottom-dock .assistant .bindings :deep(.attached-mail) {
  flex: 1 1 42%;
  min-width: 0;
}
.work-area.bottom-dock .assistant .welcome {
  padding: 0;
}
.work-area.bottom-dock .assistant .welcome img {
  display: none;
}
.work-area.bottom-dock .assistant .welcome h3 {
  font-size: 14px;
  margin: 0;
}
.work-area.bottom-dock .assistant .welcome small {
  max-width: none;
}
.work-area.bottom-dock .assistant .suggestions {
  justify-content: center;
  gap: 10px;
}
.work-area.bottom-dock .assistant .suggestions button {
  flex: none;
}
.work-area.bottom-dock .assistant form.ask-form {
  padding: 6px 9px;
}
.work-area.bottom-dock .assistant .target-language {
  align-self: center;
  margin: 0 8px 4px;
  height: 27px;
}

.assistant .section-caption {
  gap: 7px;
  font-size: var(--body-size);
  color: var(--text);
  font-weight: 620;
}
.section-caption > svg {
  color: var(--accent);
}
.section-caption > small {
  margin-left: auto;
  font-size: var(--caption);
}
.assistant .toolbox .tool-card {
  padding: 12px;
  white-space: normal;
  gap: 10px;
  line-height: 1.5;
}
.assistant .toolbox .tool-card > svg:first-child {
  width: 32px;
  height: 32px;
  padding: 7px;
  border-radius: 10px;
  background: var(--selected);
  color: var(--accent);
}
.tool-card > span b {
  font-size: var(--body-size);
}
.tool-card > span small {
  margin-top: 3px;
  color: var(--sub);
}
.assistant .toolbox > .panel {
  border-radius: var(--radius-panel);
  padding: 13px;
  line-height: 1.6;
  gap: 10px;
}
.assistant .toolbox > button:not(.tool-card) {
  justify-content: flex-start;
  gap: 9px;
  min-height: var(--control-height);
  border: 0;
  background: var(--list);
  font-size: var(--body-size);
  padding-inline: 11px;
}
.assistant .toolbox > button:not(.tool-card):hover:enabled {
  background: var(--hover);
}
.toolbox > button:not(.tool-card) svg {
  color: var(--accent);
}
.assistant .history-list {
  gap: 4px;
}
.history-header .local-history {
  text-align: end;
  font-weight: 400;
  font-size: 12px;
  color: var(--sub);
}
.history-header {
  flex: none;
  padding: 10px 12px 8px;
  border-bottom: 1px solid var(--edge);
}
.history-header .section-caption {
  margin-bottom: 6px;
}
.search-history {
  position: relative;
}
.search-history svg {
  position: absolute;
  left: 10px;
  color: var(--dim);
  pointer-events: none;
}
.assistant .search-history input {
  width: 100%;
  padding-left: 34px;
  height: var(--control-height);
}
.assistant .history-list .no-history {
  padding: 24px 8px;
  text-align: center;
}
.assistant .history-list > .danger {
  order: 2;
  align-self: center;
  margin-top: auto;
}
.history-list .history-item {
  min-height: 38px;
  padding: 2px;
  border-radius: var(--radius-control);
  background: var(--list);
}
.history-list .history-item button.grow {
  font-size: var(--body-size);
  text-align: left;
}

.assistant .ask-form {
  position: relative;
}
.assistant .ask-form > svg {
  position: absolute;
  left: 21px;
  width: 15px;
  height: 15px;
  pointer-events: none;
  color: var(--dim);
}
.assistant .ask-form:focus-within > svg {
  color: var(--accent);
}
.assistant .ask-form > input {
  padding-left: 33px;
  background: var(--page);
}
.assistant .ask-form > button {
  gap: 5px;
}
.assistant .welcome-brand {
  gap: 10px;
}
.assistant .welcome-brand img {
  height: 36px;
  width: 36px;
  margin: 0;
  border-radius: 10px;
}
.assistant .welcome-brand h3 {
  margin: 0;
  text-align: left;
  line-height: 1.4;
  font-size: 16px;
}
.assistant .new-session .welcome {
  padding: 4px 2px;
  text-align: left;
  margin: 0;
}
.assistant .new-session .welcome > small {
  margin: 9px 0 0;
  max-width: none;
  font-size: var(--body-size);
  line-height: 1.65;
  color: var(--sub);
}
.starters {
  display: grid;
  gap: 8px;
  margin-top: 14px;
}
.assistant .starters button {
  font-size: var(--body-size);
  gap: 9px;
  text-align: left;
  white-space: normal;
  background: var(--list);
  padding: 11px;
  border: 1px solid var(--edge);
}
.starters button svg:first-child {
  color: var(--accent);
}
.assistant .starters button:hover {
  background: var(--hover);
}
.assistant .suggestions.start-actions small {
  display: none;
}
@media (min-height: 680px) and (min-width: 1121px) {
  .assistant .transcript.new-session {
    flex: 0 1 auto;
    min-height: 86px;
    padding: 20px 14px 10px;
  }
  .assistant .suggestions.start-actions {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
    padding: 6px 14px 12px;
    margin-bottom: auto;
  }
  .assistant .start-actions button {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 6px;
    border: 1px solid var(--edge);
    border-radius: 12px;
    padding: 12px;
    background: var(--list);
    text-align: left;
    white-space: normal;
    font-size: var(--body-size);
    font-weight: 600;
    color: var(--text);
  }
  .assistant .suggestions.start-actions button svg {
    width: 17px;
    height: 17px;
  }
  .assistant .suggestions.start-actions button small {
    display: block;
    grid-column: 1/-1;
    font-weight: 400;
    line-height: 1.45;
    color: var(--sub);
    font-size: var(--caption);
  }
  .assistant .start-actions button:enabled:hover {
    background: var(--selected);
    border-color: var(--accent);
  }
  .assistant .new-session ~ .ask-form {
    margin-top: auto;
  }
  .assistant .new-session ~ .target-language + .ask-form {
    margin-top: 0;
  }
}
.work-area.bottom-dock .assistant .new-session .welcome {
  padding: 0;
  text-align: center;
}
.work-area.bottom-dock .assistant .welcome-brand {
  justify-content: center;
}
.work-area.bottom-dock .assistant .new-session .welcome > small {
  margin-top: 3px;
}
.work-area.bottom-dock .starters {
  display: flex;
  justify-content: center;
  gap: 6px;
  margin-top: 6px;
}
.work-area.bottom-dock .assistant .starters button {
  padding: 6px;
}
/* 独立窗口不走底部停靠逻辑，与主窗口侧栏共用可滚动消息区。 */
@media (max-width: 1120px) and (min-height: 620px) {
  .floating .assistant .transcript.new-session {
    flex: 0 1 auto;
    padding: 16px 14px 8px;
  }
  .floating .assistant .new-session ~ .ask-form {
    margin-top: auto;
  }
  .floating .assistant .new-session ~ .target-language + .ask-form {
    margin-top: 0;
  }
  .floating .assistant .suggestions.start-actions {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 7px;
    padding: 6px 14px 12px;
    margin-bottom: auto;
  }
  .floating .assistant .start-actions button {
    display: grid;
    grid-template-columns: auto 1fr;
    text-align: left;
    gap: 6px;
    padding: 10px;
    white-space: normal;
    background: var(--list);
    border: 1px solid var(--edge);
    border-radius: 11px;
    color: var(--text);
    font-size: var(--body-size);
    font-weight: 600;
  }
  .floating .assistant .start-actions button small {
    display: block;
    grid-column: 1/-1;
    color: var(--sub);
    font-weight: 400;
    font-size: var(--caption);
  }
  .floating .assistant .start-actions button:hover {
    background: var(--selected);
    border-color: var(--accent);
  }
}
.assistant .history-item > button.grow {
  min-width: 0;
  overflow: hidden;
}
.assistant .history-item > button.grow span {
  min-width: 0;
  text-overflow: ellipsis;
}
.history-list .history-item.current {
  background: var(--selected);
}
.history-list .history-item.current button.grow > svg,
.assistant .history-item button.history-more:hover {
  color: var(--accent);
}
.history-list .history-item {
  min-height: 52px;
  flex-shrink: 0;
}
.history-summary {
  display: grid;
  gap: 2px;
  text-align: start;
}
.history-group {
  padding: 6px 6px 0;
  font-weight: 600;
}
.context-note {
  padding: 8px;
  background: var(--list);
  border-radius: var(--radius-control);
}
.assistant .history-item input {
  min-width: 0;
}
.assistant .session-label {
  min-width: 0;
}
.assistant .transcript .chat-turn {
  max-width: 100%;
}
.assistant .toolbox .tool-card .grow {
  overflow-wrap: anywhere;
}

/* 侧边停靠时至少显示一条完整的关联标题和移除入口。 */
@media (max-height: 639px) {
  .work-area .assistant:not(.minimized) .bindings {
    max-height: 118px;
    padding-block: 5px;
  }
  .work-area .assistant .ai-tabs {
    padding-block: 4px;
  }
  .work-area .assistant .ask-form {
    padding-block: 7px;
    flex: none;
  }
  .work-area .assistant .suggestions {
    flex: none;
  }
  .work-area .assistant .transcript {
    min-height: 64px;
  }
}
</style>
