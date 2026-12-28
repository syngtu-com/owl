<script setup lang="ts">
import type { ListRequest, ListResult } from "../platform/commands";
import { composingKey, plainKey } from "../shared/composables/keyboard";
import {
  enabledAccounts as accounts,
  visibleAccounts as active,
} from "../shared/composables/mailboxScope";
import { provide } from "vue";
import { selectedRun } from "../features/activity/navigation";
import { folders } from "../features/mail/folders";
import MailboxPicker from "../features/mail/MailboxPicker.vue";
import SplitHandle from "../shared/ui/SplitHandle.vue";
import MailSortMenu from "../features/mail/MailSortMenu.vue";
import MailRow from "../features/mail/MailRow.vue";
import FolderNavigation from "../layouts/FolderNavigation.vue";
import IconButton from "../shared/ui/IconButton.vue";
import EmptyState from "../shared/ui/EmptyState.vue";
import ActionMenu from "../shared/ui/ActionMenu.vue";
import TaskAlerts from "../features/tasks/TaskAlerts.vue";
import StatusBar from "../layouts/StatusBar.vue";
import TitleBar from "../layouts/TitleBar.vue";
// 三栏窗口。分页只保留当前视口前后的行，关闭 WebView 后重新从宿主读取。@author Andersen
import {
  ref,
  shallowRef,
  computed,
  watch,
  onMounted,
  onUnmounted,
  defineAsyncComponent,
  nextTick,
} from "vue";
import {
  ListPlus,
  PanelLeft,
  Search,
  Sparkles,
  Palette,
  Coffee,
  Moon,
  Waves,
  Sun,
  SunMoon,
  RefreshCw,
  Settings,
  FilePenLine,
  ShieldCheck,
  ListChecks,
  SquarePen,
  X,
  Grid2x2,
  Check,
  ChevronLeft,
  Plus,
  MailOpen,
  LoaderCircle,
  CircleAlert,
} from "lucide-vue-next";
import {
  initial as prefs,
  desktop,
  reload,
  pulse,
  call,
  warn,
  dismissError,
  theme,
  palette,
  skins,
  t,
  save,
  quadrants,
  type Account,
  type MailSort,
  type Draft,
  type Row,
} from "../bridge";
import Planner from "../features/tasks/Planner.vue";
const TaskEditor = defineAsyncComponent(
  () => import("../features/tasks/TaskEditor.vue"),
);
import {
  createTask,
  type Task,
  type Priority,
} from "../features/tasks/planner";
import Reader from "../features/mail/Reader.vue";
const Preferences = defineAsyncComponent(
  () => import("../features/settings/Preferences.vue"),
);
import Assistant from "../features/assistant/Assistant.vue";
const Security = defineAsyncComponent(
  () => import("../features/security/Security.vue"),
);
import Workspace from "../features/workspace/Workspace.vue";

import { connect, type DockEvent, type ChatMail } from "../platform/dock";
const Compose = defineAsyncComponent(
  () => import("../features/compose/Compose.vue"),
);
const search = ref<HTMLInputElement>(),
  scroller = ref<HTMLElement>();
// 工作区直达的子页仅用于本次打开，切换设置页即清除。
const section = ref("");
const activityRun = ref("");
provide(selectedRun, activityRun);
// 先切换页面，再提交待定位编号，避免重置页签时丢失。
function inspectRun(id: string) {
  openSection("activity", "runs");
  activityRun.value = id;
}
function openSection(page: string, tab = "") {
  settings.value = page;
  section.value = tab;
}
const pageName = ref(""),
  rulesDirty = ref(false);
/// 切换或关闭设置页前保护编辑中的规则。取消确认保留当前页。
const settings = computed({
  get: () => pageName.value,
  set: (value: string) => {
    if (pageName.value === value) return;
    if (rulesDirty.value) {
      call("discardRules")
        .then(() => {
          rulesDirty.value = false;
          pageName.value = value;
        })
        .catch(warn);
    } else {
      pageName.value = value;
      rulesDirty.value = false;
    }
  },
});
const help = ref<{ topic: string; provider?: string }>();
const settingsStatus = ref("");
watch(
  pageName,
  () => {
    settingsStatus.value = "";
    help.value = undefined;
    dismissError();
  },
  { flush: "sync" },
);
watch(rulesDirty, (dirty) => call("rulesDirty", { dirty }).catch(warn));
const folder = ref("Inbox"),
  query = ref(""),
  sort = ref<MailSort>("newest"),
  picker = ref(false),
  assistant = ref(false);
const collapsed = ref<boolean | null>(null),
  listWidth = ref(360),
  width = ref(innerWidth);
const floating = ref(false),
  chat = ref<InstanceType<typeof Assistant>>(),
  dockWidth = ref(0),
  dockHeight = ref(0);
const compact = computed(
  () => width.value < (assistant.value && !floating.value ? 1240 : 1060),
);
const narrow = computed(() => collapsed.value ?? compact.value);
const work = computed(() =>
  ["Tasks", "Reports", "Security"].includes(folder.value),
);
const title = computed(
  () => folders.value.find(([k]) => k === folder.value)?.[1],
);
const selected = shallowRef<Row>(),
  draft = ref<Draft>(),
  initialBody = ref(""),
  aiAction = ref({ kind: "", id: 0 });
const reviewDrafts = ref(false);
const rows = shallowRef<Row[]>([]),
  counts = ref<Record<string, number>>({}),
  total = ref(0),
  displayedCount = ref(0),
  offset = ref(0),
  top = ref(0);
const height = computed(() =>
  prefs.value?.appearance.density === "compact"
    ? 69
    : prefs.value?.appearance.density === "comfortable"
      ? 104
      : 89,
);
const range = computed(() =>
  Math.max(0, Math.floor(top.value / height.value) - 4),
);
// 底部助手收放会独立改变列表高度，及时补齐虚拟视口而不等待下一次滚动。
const listViewport = ref(0);
// 设置或写信会卸载列表。新容器在布局完成后复用同一行和行内偏移，避免虚拟行悬在视口以外。
function restoreList(element: HTMLElement) {
  if (!element.clientHeight || !total.value || element !== scroller.value)
    return;
  element.scrollTop = top.value;
  top.value = element.scrollTop;
  if (
    !listBusy.value &&
    !listFailed.value &&
    (range.value < offset.value ||
      range.value >= offset.value + rows.value.length)
  )
    load().catch(warn);
}
watch(
  height,
  (size, previous) => {
    top.value = (top.value / previous) * size;
    if (scroller.value) restoreList(scroller.value);
  },
  { flush: "post" },
);
watch(
  scroller,
  (element, _, cleanup) => {
    if (!element) return;
    restoreList(element);
    const observer = new ResizeObserver(() => {
      listViewport.value = element.clientHeight;
    });
    observer.observe(element);
    cleanup(() => observer.disconnect());
  },
  { flush: "post" },
);
// 宿主已返回末页时无需因滚动阈值再次读取同一批数据。
function outsideWindow() {
  return (
    range.value < offset.value ||
    (range.value > offset.value + 45 &&
      offset.value + rows.value.length < total.value)
  );
}
const windowRows = computed(() =>
  rows.value.slice(
    Math.max(range.value - offset.value, 0),
    Math.max(
      0,
      range.value -
        offset.value +
        Math.ceil((listViewport.value || innerHeight) / height.value) +
        10,
    ),
  ),
);

const position = ref(-1),
  version = ref(0),
  editing = ref<Task>(),
  multi = ref(false),
  picked = ref<Row[]>([]),
  attached = ref<ChatMail[]>();
const origin = ref<{ folder: string; query: string }>(),
  reading = ref(false);
const plannerOpen = computed(
  () =>
    !reading.value &&
    (folder.value === "Tasks" ||
      (!!origin.value &&
        !["Security", "Reports"].includes(origin.value.folder))),
);
const menu = shallowRef<{ r: Row }>(),
  mailMenu = ref<InstanceType<typeof ActionMenu>>();
watch(menu, (v) => {
  if (!v) mailMenu.value?.close(false);
});
watch(
  settings,
  () => {
    section.value = "";
    activityRun.value = "";
  },
  { flush: "sync" },
);
const reportsView = ref<InstanceType<typeof Workspace>>();
const isMac = navigator.platform.includes("Mac");
const appearanceMenu = ref<HTMLDetailsElement>();
// 缩略色条复用已解析的主题色，不修改当前选项。
function skinSample(id: string) {
  const { side, list, page, accent } = palette(id);
  return {
    background: `linear-gradient(to right, ${side} 28%, ${list} 28% 56%, ${page} 56% 76%, ${accent} 76%)`,
  };
}
// 清空后将焦点交还输入框，支持连续搜索。
function clearSearch() {
  query.value = "";
  search.value?.focus({ preventScroll: true });
}
// 使用与设置页相同的保存路径，保留列表密度及自定义配色。
async function chooseSkin(skin: string) {
  if (appearanceMenu.value) appearanceMenu.value.open = false;
  if (!prefs.value || skin === prefs.value.appearance.skin) return;
  await save("appearance", () => ({ ...prefs.value!.appearance, skin }));
}
const byOwner = computed(() => new Map(accounts.value.map((a) => [a.key, a])));
const same = (a: ChatMail, b: ChatMail) => a.owner === b.owner && a.id === b.id;
const has = (r: Row) => picked.value.some((v) => same(v, r));
function resetMulti() {
  multi.value = false;
  picked.value = [];
}
function pick(r: Row, e: MouseEvent) {
  if (!multi.value && !e.metaKey && !e.ctrlKey) return select(r);
  multi.value = true;
  if (has(r)) picked.value = picked.value.filter((v) => !same(v, r));
  else if (r.restricted || r.folder === "Spam")
    warn(t("受限邮件无法关联到助手", "Restricted message"));
  else if (picked.value.length >= 20)
    warn(t("最多关联 20 封邮件", "Up to 20 messages"));
  else picked.value.push(r);
}
function bindingInfo({
  id,
  owner,
  title,
  time,
  sender,
  folder,
  restricted,
}: ChatMail) {
  return { id, owner, title, time, sender, folder, restricted };
}
async function attach(extra: Row[]) {
  const items = extra.map(bindingInfo);
  if (items.length > 20 || !items.length) return;
  if (floating.value)
    await call("toAssistant", { kind: "append", attached: items });
  else if (assistant.value && chat.value) await chat.value.appendMails(items);
  else {
    attached.value = items;
    assistant.value = true;
  }
  resetMulti();
}
function menuAt(e: MouseEvent | KeyboardEvent, r: Row) {
  menu.value = { r };
  mailMenu.value?.show(e, true);
}
function toTask(r: Row) {
  editing.value = createTask((r.quadrant || "Q2") as Priority, r);
}
const plannerView = ref<InstanceType<typeof Planner>>();
/// 在工作区新建后展示新任务，编辑、移除及从邮件创建时保留原检索。
function savedTask(due: number | null) {
  if (!editing.value?.id && folder.value === "Tasks" && !reading.value) {
    query.value = "";
    plannerView.value?.revealNew(due);
  }
  return changed();
}
function changed() {
  editing.value = undefined;
  version.value++;
  return load();
}
function showMatrix() {
  resetMulti();
  origin.value = { folder: folder.value, query: query.value };
}
async function readFromBoard(r: Row) {
  if (!origin.value) showMatrix();
  reading.value = true;
  if (["Tasks", "Security", "Reports"].includes(folder.value)) {
    folder.value = r.folder;
    query.value = "";
  }
  clearTimeout(timer);
  await nextTick();
  await select(r, true);
}
async function back() {
  const v = origin.value;
  if (!v) return;
  if (!reading.value) {
    origin.value = undefined;
    return load(true);
  }
  reading.value = false;
  folder.value = v.folder;
  query.value = v.query;
  if (v.folder === "Security" || v.folder === "Reports")
    origin.value = undefined;
  selected.value = undefined;
  resetMulti();
}
const listBusy = ref(false),
  listFailed = ref(false);
// 排序时保留阅读区和邮件双键，列表从新顺序的第一行展示。
let holdUnread = false;
let sortRequest = 0;
function applySort(value: MailSort) {
  sort.value = value;
  holdUnread = false;
  clearTimeout(timer);
  top.value = 0;
  if (scroller.value) scroller.value.scrollTop = 0;
  load().catch(warn);
}
// 同步切换界面，保存复用串行队列。旧请求的失败不能回滚后续选择。
async function chooseSort(value: MailSort) {
  if (value === sort.value) return;
  const request = ++sortRequest;
  applySort(value);
  try {
    await save("mailSort", value);
  } catch (e) {
    if (request !== sortRequest) return;
    applySort(prefs.value?.mailSort ?? "newest");
    warn(e);
  }
}
let listDelay = 0;
let generation = 0,
  timer = 0,
  poll = 0;
// 列表还未挂载时也需清空上一视图的偏移和选中项。
function resetPosition() {
  if (scroller.value) scroller.value.scrollTop = 0;
  top.value = 0;
  selected.value = undefined;
}
// 所有邮箱共用四个窗口，缓存只驻留在当前 WebView，失败和过期请求不写回。
const pages = new Map<string, Promise<ListResult>>();
let preloading = false;
// 以 40 行为步长复用相邻窗口，向前预留十行，单次始终只取 100 封摘要。
function pageStart(row: number) {
  return Math.max(0, Math.floor(row / 40) * 40 - 10);
}
// 搜索、排序和未读固定行都属于窗口身份。
function listRequest(start: number): ListRequest {
  return {
    folder: query.value && !origin.value && !work.value ? "All" : folder.value,
    query: work.value ? "" : query.value,
    countsOnly: work.value,
    sort: sort.value,
    holdUnread: sort.value === "unread" && holdUnread,
    awaiting: reviewDrafts.value,
    offset: start,
    locate: false,
    focus: selected.value && {
      id: selected.value.id,
      owner: selected.value.owner,
    },
    pin:
      folder.value === "Unread" && selected.value
        ? { id: selected.value.id, owner: selected.value.owner }
        : undefined,
  };
}
function cachedPage(request: ListRequest) {
  const key = JSON.stringify([
    active.value.map((a) => a.key),
    pulse.value.revision,
    request,
  ]);
  const hit = pages.get(key);
  if (hit) pages.delete(key);
  const task =
    hit ??
    desktop.list(request).catch((error) => {
      if (pages.get(key) === task) pages.delete(key);
      throw error;
    });
  pages.set(key, task);
  if (pages.size > 4) pages.delete(pages.keys().next().value!);
  return task;
}
// 在越过当前窗口前仅预读滚动方向的一页，禁止链式加载和后台重试。
function preload(down: boolean) {
  if (
    preloading ||
    listBusy.value ||
    listFailed.value ||
    settings.value ||
    draft.value ||
    document.hidden ||
    total.value <= 100
  )
    return;
  const delta = range.value - offset.value;
  if (
    down
      ? delta < 22 || offset.value + rows.value.length >= total.value
      : delta > 22 || offset.value === 0
  )
    return;
  const next = pageStart(offset.value + (down ? 53 : -1));
  preloading = true;
  cachedPage(listRequest(next))
    .catch(() => {})
    .finally(() => {
      preloading = false;
    });
}
/// 忽略已经切换文件夹、账号或搜索条件时返回的旧请求。
async function load(
  reset = false,
  locate = false,
  reason: "refresh" | "scroll" | "sync" = "refresh",
) {
  if (!prefs.value) return;
  const pending = ++generation;
  if (reset) resetPosition();
  if (reason !== "scroll") pages.clear();
  const start = pageStart(range.value);
  const request = listRequest(start);
  request.locate = locate;
  const oldTop = top.value;
  const first = Math.floor(oldTop / height.value);
  const anchor =
    reason === "sync" && first > 0
      ? rows.value[first - offset.value]
      : undefined;
  if (anchor) request.anchor = { owner: anchor.owner, id: anchor.id };
  // 只提示较慢的本地读取。过期请求不得清除新请求的错误或进度。
  clearTimeout(listDelay);
  listDelay = window.setTimeout(() => {
    if (generation === pending) listBusy.value = true;
  }, 180);
  let result: Awaited<ReturnType<typeof desktop.list>>;
  try {
    result =
      locate || anchor
        ? await desktop.list(request)
        : await cachedPage(request);
  } catch (error) {
    if (pending !== generation) return;
    listFailed.value = true;
    throw error;
  } finally {
    if (pending === generation) {
      clearTimeout(listDelay);
      listBusy.value = false;
    }
  }
  if (pending !== generation) return;
  listFailed.value = false;
  rows.value = result.rows;
  counts.value = result.counts;
  total.value = result.total;
  displayedCount.value = result.count ?? result.total;
  offset.value = result.offset ?? start;
  position.value =
    result.position ??
    (rows.value.findIndex(isCurrent) >= 0
      ? offset.value + rows.value.findIndex(isCurrent)
      : -1);
  // 新信插入顶部时保持同一封邮件及行内像素。读取期间继续滚动则尊重最新位置。
  if (
    anchor &&
    result.anchor != null &&
    top.value === oldTop &&
    result.anchor !== first
  ) {
    top.value = oldTop + (result.anchor - first) * height.value;
    await nextTick();
    if (scroller.value && generation === pending) restoreList(scroller.value);
  }
  if (locate && position.value >= 0) {
    top.value = Math.max(0, (position.value - 2) * height.value);
    await nextTick();
    if (scroller.value) scroller.value.scrollTop = top.value;
  }
  if (selected.value) {
    const fresh = rows.value.find(isCurrent);
    if (fresh) selected.value = fresh;
    else if (!total.value || (locate && position.value < 0))
      selected.value = undefined;
  }
}
function isCurrent(r: Row) {
  return r.owner === selected.value?.owner && r.id === selected.value?.id;
}
// 焦点使用虚拟列表的绝对行号，不改变阅读选择、已读状态或多选集合。
async function focusMail(event: KeyboardEvent, index: number) {
  const list = scroller.value;
  if (!list || !total.value) return;
  const size = height.value;
  const page = Math.max(1, Math.floor(list.clientHeight / size));
  const targets: Record<string, number> = {
    ArrowDown: index + 1,
    ArrowUp: index - 1,
    PageDown: index + page,
    PageUp: index - page,
    Home: 0,
    End: total.value - 1,
  };
  const target = Math.max(0, Math.min(total.value - 1, targets[event.key]));
  if (target === index) return;
  const find = () =>
    list.querySelector<HTMLButtonElement>(`[data-mail-index="${target}"]`);
  const visible = find();
  if (visible) {
    visible.focus({ preventScroll: true });
    visible.scrollIntoView({ block: "nearest", inline: "nearest" });
    return;
  }
  const previous = document.activeElement;
  const y = Math.max(
    0,
    Math.min(target * size, total.value * size - list.clientHeight),
  );
  top.value = y;
  const refresh = outsideWindow();
  const request = refresh ? load(false, false, "scroll") : undefined;
  const token = generation;
  if (request) await request;
  await nextTick();
  if (generation !== token || scroller.value !== list || top.value !== y)
    return;
  list.scrollTop = y;
  // 切换页签或用户在等待期间点击其他控件时不抢回焦点。
  if (
    document.activeElement === previous ||
    document.activeElement === document.body
  )
    find()?.focus({ preventScroll: true });
}
function scroll(event: Event) {
  // 旧视图卸载后到达的 scroll 不能重写下一页的位置。
  if (!scroller.value || event.currentTarget !== scroller.value) return;
  const down = scroller.value.scrollTop >= top.value;
  top.value = scroller.value.scrollTop;
  if (outsideWindow()) load(false, false, "scroll").catch(warn);
  else preload(down);
}
watch(
  () => !!settings.value,
  (open) => {
    call("preferencesOpen", { open }).catch(warn);
  },
);
watch(assistant, (open) => {
  if (!open) {
    aiAction.value = { kind: "", id: 0 };
    attached.value = undefined;
  }
});
watch(
  [folder, query, reviewDrafts],
  ([next], [previous]) => {
    // 工作区自行检索，输入关键词不触发隐藏邮件列表的全库搜索。
    if (work.value && next === previous) return;
    dismissError();
    resetMulti();
    menu.value = undefined;
    generation++;
    pages.clear();
    listBusy.value = listFailed.value = false;
    clearTimeout(timer);
    // 切换文件夹时先归位，避免零延时回调覆盖用户刚完成的滚动。
    // 仍允许从看板打开原信时取消这一轮加载，定位交给 select。
    if (!query.value) resetPosition();
    timer = window.setTimeout(
      () => load(!!query.value).catch(warn),
      query.value ? 140 : 0,
    );
  },
  { flush: "sync" },
);
// 地址检索沿用当前邮箱范围及全局搜索，发件详情展开时不扫描历史。
function searchAddress(address: string) {
  navigate("Inbox");
  query.value = address;
  nextTick(() => search.value?.focus({ preventScroll: true }));
}
// 只有明确选择发件人名单时进入信任管理，普通导航始终回到风险复核。
const securityStart = ref<"review" | "trust">("review");
function navigate(key: string, target: "review" | "trust" = "review") {
  securityStart.value = target;
  reviewDrafts.value = false;
  folder.value = key;
  settings.value = "";
  query.value = "";
  resetMulti();
  origin.value = undefined;
  reading.value = false;
  menu.value = undefined;
  picker.value = false;
}
async function choose(action: "visible" | "select" | "all", a?: Account) {
  await desktop.switchMailbox(action, a?.key, a?.index);
  if (action !== "visible") picker.value = false;
  attached.value = undefined;
  resetMulti();
  version.value++;
  await reload();
  await load(true);
}
async function mutate(r: Row, action: string, value?: unknown) {
  await call("mutate", { owner: r.owner, id: r.id, action, value });
  if (isCurrent(r) && action === "seen") holdUnread = false;
  if (isCurrent(r) && ["archive", "trash", "spam"].includes(action))
    selected.value = undefined;
  version.value++;
  await load();
}
async function select(r: Row, locate = false) {
  if (!isCurrent(r)) holdUnread = sort.value === "unread" && r.unread;
  selected.value = r;
  if (r.unread)
    await call("mutate", {
      owner: r.owner,
      id: r.id,
      action: "seen",
      value: true,
    });
  if (isCurrent(r)) await load(false, locate);
}
async function step(dir: number) {
  const i = position.value + dir;
  if (i < 0 || i >= total.value) return;
  top.value = Math.max(0, i * height.value - 100);
  if (scroller.value) scroller.value.scrollTop = top.value;
  if (!rows.value[i - offset.value]) await load();
  const r = rows.value[i - offset.value];
  if (r) await select(r, true);
}
const readerPanel = ref<InstanceType<typeof Reader>>();
const sender = ref("");
async function write(
  mode = "new",
  body = "",
  source: ChatMail | undefined = selected.value,
) {
  const a =
    active.value.find((v) => v.key === sender.value) ??
    active.value.find((v) => v.index === prefs.value?.active) ??
    active.value[0];
  if (!a) {
    settings.value = "accounts";
    return;
  }
  initialBody.value = body;
  draft.value = await call<Draft>("compose", {
    mode,
    index: a.index,
    sender: a.key,
    visiblePictures:
      mode === "reply" || mode === "forward"
        ? readerPanel.value?.visiblePictures(source?.owner, source?.id)
        : undefined,
    owner: source?.owner,
    id: source?.id,
  });
}
function ask(kind: string) {
  attached.value = undefined;
  assistant.value = true;
  aiAction.value = { kind, id: aiAction.value.id + 1 };
}
// 保存账号、清理缓存或收到后台同步后，重新核对手选邮件。用户在等待期间作出的选择优先。
async function validateBindings() {
  const items = attached.value;
  if (!items?.length) return;
  const keys = items.map(({ owner, id }) => [owner, id]);
  try {
    const valid = await call<ChatMail[]>("config", {
      page: "chatSelection",
      keys,
    });
    if (items !== attached.value) return;
    attached.value = valid;
    if (valid.length < items.length)
      warn(
        t("已移除不可用的关联邮件", "Unavailable linked messages were removed"),
      );
  } catch (err) {
    if (items !== attached.value) return;
    attached.value = [];
    throw err;
  }
}
async function refresh() {
  resetMulti();
  version.value++;
  await reload();
  // 刷新当前范围时保留阅读位置，切换范围则不沿用旧邮箱的选中项。
  const reset =
    !!selected.value &&
    !active.value.some((a) => a.key === selected.value?.owner);
  await Promise.all([
    load(reset, !reset && !!selected.value),
    validateBindings(),
  ]);
}
// 保留助手的输入及会话。仅在真正点击快捷操作时传递新的模型请求。
// undefined 跟随阅读，空数组表示明确不关联。单封手选也可以翻译或回复。
const currentMail = computed(() =>
  work.value ||
  plannerOpen.value ||
  selected.value?.restricted ||
  selected.value?.folder === "Spam"
    ? undefined
    : selected.value,
);
const chatRow = computed(() =>
  attached.value === undefined
    ? currentMail.value
    : attached.value.length === 1
      ? attached.value[0]
      : undefined,
);
const multiple = computed(() =>
  attached.value && attached.value.length > 1 ? attached.value : undefined,
);
function bindMails(items: ChatMail[]) {
  if (items.length <= 20) attached.value = items;
}
function syncPanel(first = false, request = false) {
  if (!floating.value) return;
  return call("toAssistant", {
    kind: "context",
    page: settings.value,
    help: help.value,
    row: chatRow.value && bindingInfo(chatRow.value),
    current: currentMail.value && bindingInfo(currentMail.value),
    attached: multiple.value,
    action: request ? aiAction.value : { id: 0, kind: "" },
    state: first ? chat.value?.snapshot() : undefined,
    prefs: first ? prefs.value : undefined,
  });
}
watch([chatRow, currentMail, multiple, settings, help], () => syncPanel());
watch(aiAction, (v) => {
  if (v.id && floating.value) {
    syncPanel(false, true);
    aiAction.value = { kind: "", id: 0 };
  }
});
watch(prefs, () => {
  if (floating.value)
    call("toAssistant", { kind: "theme", prefs: prefs.value }).catch(warn);
});
/// 只接受明确点击的工具入口，不接受模型输出指令或跨窗口直接执行。
async function openTool(tool: string) {
  if (settings.value || draft.value || editing.value) return;
  if (tool === "scheduled") return openSection("rules", "scheduled");
  if (tool === "approvals") return openSection("permissions", "approvals");
  if (!["library", "weekly", "daily"].includes(tool)) return;
  navigate("Reports");
  await nextTick();
  if (tool === "library") reportsView.value?.back();
  else await reportsView.value?.openPlan(tool === "weekly");
}

let readyForMenu = false;
let startupAction: string | undefined;
async function dockEvent(v: DockEvent) {
  if (v.kind === "menu") {
    if (!readyForMenu) startupAction = v.value;
    else if (v.value) command(v.value);
    return;
  }
  if (v.kind === "ready") {
    floating.value = true;
    aiAction.value = { kind: "", id: 0 };
    await syncPanel(true);
    await save("dock", null, { detached: true });
  } else if (v.kind === "closed") {
    if (floating.value) {
      assistant.value = false;
      floating.value = false;
    }
  } else if (v.kind === "dock") {
    floating.value = false;
    assistant.value = true;
    chat.value?.restore(v.state!);
    await save("dock", null, { detached: false });
  } else if (v.kind === "settings") {
    settings.value = "ai";
  } else if (v.kind === "tool" && v.value) {
    await openTool(v.value);
  } else if (v.kind === "refreshPreferences") {
    await reload();
  } else if (v.kind === "bindings" && v.attached) {
    bindMails(v.attached);
  } else if (v.kind === "reply" && v.value) {
    // 独立窗口发起回复后，主窗口可能已经切换到另一封原信。
    const row = chatRow.value;
    if (
      !row ||
      row.owner !== v.row?.owner ||
      row.id !== v.row.id ||
      draft.value ||
      editing.value ||
      settings.value
    ) {
      warn(
        t(
          "请返回原邮件后再放入回复草稿",
          "Return to the original message to draft a reply",
        ),
      );
      return;
    }
    await write("reply", v.value, row);
  }
}
async function toggleAssistant() {
  if (floating.value) return call("openAssistant");
  assistant.value = !assistant.value;
  if (assistant.value && !settings.value && prefs.value?.dock?.detached)
    await call("openAssistant");
}
// 按可用窗口范围选择横向或底部停靠，切换方向时独立保留用户尺寸。
const windowHeight = ref(innerHeight);
// 矮窗口避免上下挤压。仅当并排容不下邮件三栏时将助手临时浮在右侧。
const bottomDock = computed(
  // 设置页还需要保留筛选栏与批量操作。并排足够时让列表使用完整高度。
  () =>
    width.value <= 1120 &&
    windowHeight.value >= 640 &&
    !(settings.value && width.value >= 790),
);
const railWidth = computed(() =>
  narrow.value
    ? 62
    : Math.min(228, Math.max(204, Math.ceil(width.value * 0.156))),
);
const dockReserve = computed(() => {
  if (settings.value) return 490;
  if (work.value || plannerOpen.value) return railWidth.value + 420;
  return railWidth.value + 255 + 350;
});
const overlayDock = computed(
  () => !bottomDock.value && width.value < dockReserve.value + 300,
);
const dockLimit = computed(() =>
  bottomDock.value
    ? Math.min(640, Math.floor(windowHeight.value * 0.44))
    : Math.max(
        300,
        Math.min(
          720,
          Math.floor(width.value * 0.36),
          width.value - dockReserve.value,
        ),
      ),
);
const listLimit = computed(() => {
  const side =
    assistant.value &&
    !floating.value &&
    !bottomDock.value &&
    !overlayDock.value
      ? Math.min(dockLimit.value, dockWidth.value || dockDefault.value)
      : 0;
  return Math.max(
    245,
    Math.min(520, width.value - railWidth.value - side - 350),
  );
});
const dockDefault = computed(() =>
  bottomDock.value
    ? 300
    : Math.round(Math.min(360, Math.max(308, width.value / 4))),
);
const dockSize = computed({
  get: () => (bottomDock.value ? dockHeight.value : dockWidth.value),
  set: (n: number) => {
    if (bottomDock.value) dockHeight.value = n;
    else dockWidth.value = n;
  },
});
function storeDock() {
  save(
    "dock",
    null,
    bottomDock.value
      ? { height: dockHeight.value }
      : { width: dockWidth.value },
  ).catch(warn);
}
async function boot() {
  await connect((v) => dockEvent(v).catch(warn));
  await reload();
  dockWidth.value = prefs.value?.dock?.dock_width || 0;
  dockHeight.value = prefs.value?.dock?.dock_height || 0;
  collapsed.value = prefs.value?.layout?.sidebar_collapsed ?? null;
  listWidth.value = prefs.value?.layout?.list_width ?? 360;
  sort.value = prefs.value?.mailSort ?? "newest";
  // 本地列表读取失败不应中断草稿恢复和后台状态轮询。
  await load(true).catch(warn);
  // 仅在页面初始化时查询宿主仍持有的草稿。禁止将邮箱正文落到浏览器存储。
  const activeDraft = await call<Draft | null>("resumeDraft");
  if (activeDraft && !draft.value)
    draft.value = { ...activeDraft, recovered: true };
  readyForMenu = true;
  if (startupAction) command(startupAction);
  startupAction = undefined;
  await heartbeat();
}
// 只上报是否有交互，不收集按键、指针位置或邮件内容。
let interacted = true;
function markInteraction() {
  interacted = true;
}
async function heartbeat() {
  try {
    const previous = pulse.value.revision;
    const active = interacted;
    interacted = false;
    pulse.value = await desktop.state({
      active,
      focused: document.hasFocus() && !document.hidden,
      inbox:
        folder.value === "Inbox" &&
        !settings.value &&
        !draft.value &&
        !selected.value,
    });
    if (previous && previous !== pulse.value.revision) {
      if (folder.value === "Security" || plannerOpen.value) version.value++;
      await Promise.all([load(false, false, "sync"), validateBindings()]);
    }
  } catch (e) {
    warn(e);
  }
  poll = window.setTimeout(heartbeat, 2000);
}
function resize() {
  windowHeight.value = innerHeight;
  width.value = innerWidth;
}
function layout() {
  return save("layout", null, {
    collapsed: collapsed.value,
    width: listWidth.value,
  });
}
import { primaryKey } from "../platform/desktopInput";
const composingPanel = ref<{ save: () => void }>();
let pendingCompose = false;
/// 系统菜单和键盘共用主窗口命令。未完成的确认、编辑和恢复流程优先。
function command(action: string) {
  if (
    !readyForMenu ||
    document.querySelector("dialog[open]") ||
    editing.value ||
    pendingCompose
  )
    return;
  if (action === "save") return composingPanel.value?.save();
  if (draft.value) return;
  if (action === "compose") {
    if (settings.value) return;
    pendingCompose = true;
    void write()
      .catch(warn)
      .finally(() => {
        pendingCompose = false;
      });
  } else if (action === "settings" || action === "about") {
    if (action === "settings" && settings.value) return;
    settings.value = action === "about" ? "about" : "accounts";
  } else if (action === "search" && !rulesDirty.value) {
    settings.value = "";
    // 已在检索时再次按快捷键只选中文本，不清空筛选或切换邮箱。
    if (!work.value && !query.value && !reviewDrafts.value && origin.value)
      navigate("Inbox");
    nextTick(() => {
      search.value?.focus({ preventScroll: true });
      search.value?.select();
    });
  }
}
/// 关闭设置后回到原操作点。若路由已销毁该节点，退回主窗口的设置按钮。
let settingsOrigin: HTMLElement | undefined;
// 首次进入时设置模块异步加载，等导航真正挂载再交接焦点。
function focusSettings() {
  if (
    document.activeElement === document.body ||
    document.activeElement === settingsOrigin
  )
    document
      .querySelector<HTMLElement>(".settingsNav [aria-current=page]")
      ?.focus({ preventScroll: true });
}
// 在 DOM 替换前记录位置，关闭后等新一帧 Vue 更新完成再恢复重建的搜索框。
let returnToSearch = false;
watch(
  () => !!settings.value,
  (open) => {
    if (open) {
      settingsOrigin =
        document.activeElement instanceof HTMLElement
          ? document.activeElement
          : undefined;
      returnToSearch = settingsOrigin === search.value;
      return;
    }
    const previous = settingsOrigin;
    const restoreSearch = returnToSearch;
    settingsOrigin = undefined;
    returnToSearch = false;
    nextTick(() => {
      if (settings.value || document.activeElement !== document.body) return;
      const target = restoreSearch
        ? search.value
        : previous?.isConnected && previous !== document.body
          ? previous
          : undefined;
      (
        target ??
        document.querySelector<HTMLElement>(".top [data-settings-button]")
      )?.focus({ preventScroll: true });
    });
  },
);
function keys(e: KeyboardEvent) {
  if (
    e.defaultPrevented ||
    composingKey(e) ||
    document.querySelector("dialog[open]")
  )
    return;
  if (draft.value && primaryKey(e) && e.key.toLowerCase() === "s") {
    e.preventDefault();
    if (!e.repeat) command("save");
    return;
  }
  if (draft.value || editing.value) return;
  if (e.key === "Escape" && plainKey(e)) {
    if (e.repeat) return;
    if (menu.value) menu.value = undefined;
    else if (picker.value) picker.value = false;
    else if (e.target === search.value && query.value) query.value = "";
    else if (!floating.value && chat.value?.stopGuide()) return;
    else if (settings.value) settings.value = "";
    else if (multi.value) resetMulti();
    else if (assistant.value && !floating.value) assistant.value = false;
    else if (origin.value) back().catch(warn);
    else if (folder.value !== "Reports" || !reportsView.value?.escape())
      query.value = "";
    return;
  }
  if (!primaryKey(e)) return;
  const key = e.key.toLowerCase();
  const action =
    key === "k"
      ? "search"
      : key === ","
        ? "settings"
        : key === "n"
          ? "compose"
          : "";
  if (action) {
    e.preventDefault();
    if (!e.repeat) command(action);
  }
}
onMounted(() => {
  window.addEventListener("keydown", keys);
  window.addEventListener("keydown", markInteraction, true);
  window.addEventListener("pointerdown", markInteraction, true);
  window.addEventListener("wheel", markInteraction, true);
  window.addEventListener("resize", resize);
  boot().catch(warn);
});
onUnmounted(() => {
  pages.clear();
  generation++;
  window.removeEventListener("keydown", keys);
  window.removeEventListener("keydown", markInteraction, true);
  window.removeEventListener("pointerdown", markInteraction, true);
  window.removeEventListener("wheel", markInteraction, true);
  window.removeEventListener("resize", resize);
  clearTimeout(timer);
  clearTimeout(poll);
  clearTimeout(listDelay);
});
import ChoiceLayer from "../shared/ui/ChoiceLayer.vue";
</script>
<template>
  <main
    :data-dark="theme.colorScheme === 'dark' ? '' : undefined"
    :style="theme"
    @click="
      picker = false;
      menu = undefined;
    "
  >
    <ChoiceLayer /><TitleBar>
      <IconButton
        v-if="!settings && !draft"
        :label="
          narrow
            ? t('展开侧边栏', 'Expand sidebar')
            : t('收起侧边栏', 'Collapse sidebar')
        "
        :aria-expanded="!narrow"
        @click="
          collapsed = !narrow;
          layout();
        "
      >
        <PanelLeft />
      </IconButton>
      <div v-if="settings" id="settings-finder" />
      <div v-if="!settings && !draft" class="search bar">
        <Search /><input
          ref="search"
          v-model="query"
          :aria-label="
            t('搜索邮件、报告或待办', 'Search mail, reports or tasks')
          "
          :placeholder="
            t('搜索邮件、报告或待办…', 'Search mail, reports or tasks…')
          "
        /><IconButton
          :label="t('清空搜索', 'Clear search')"
          v-if="query"
          @click="clearSearch"
          ><X /></IconButton
        ><kbd v-else>{{ isMac ? "⌘ K" : "Ctrl K" }}</kbd>
      </div>
      <div class="grow" />
      <IconButton
        v-if="!draft"
        :pressed="assistant"
        :label="t('AI 助手', 'AI assistant')"
        @click="toggleAssistant"
      >
        <Sparkles />
      </IconButton>
      <template v-if="!settings && !draft"
        ><details v-if="prefs" ref="appearanceMenu" class="relative skin-menu">
          <summary
            :title="t('切换外观', 'Switch appearance')"
            :aria-label="t('切换外观', 'Switch appearance')"
          >
            <Palette />
          </summary>
          <div class="popover links">
            <template v-for="(name, id) in skins" :key="id">
              <button
                v-if="id !== 'custom' || prefs.appearance.custom"
                :data-skin="id"
                :aria-pressed="prefs.appearance.skin === id"
                @click="chooseSkin(id)"
              >
                <component
                  :is="
                    {
                      system: SunMoon,
                      night: Moon,
                      snow: Sun,
                      violet: Sparkles,
                      ocean: Waves,
                      amber: Coffee,
                      custom: Palette,
                    }[id]
                  "
                />
                <span class="grow">{{ name }}</span><span
                  class="skin-sample"
                  aria-hidden="true"
                  :style="skinSample(id)"
                /><Check v-if="prefs.appearance.skin === id" />
              </button>
            </template>
            <button class="skin-settings" @click="settings = 'appearance'">
              <Settings />{{ t("外观设置", "Appearance settings") }}
            </button>
          </div>
        </details>
        <IconButton
          :label="
            pulse.syncing
              ? t('取消同步', 'Cancel sync')
              : t('同步邮件', 'Sync mail')
          "
          @click="desktop.sync(pulse.syncing)"
        >
          <X v-if="pulse.syncing" /><RefreshCw v-else />
        </IconButton>
        <IconButton
          :label="
            settings ? t('关闭设置', 'Close settings') : t('设置', 'Settings')
          "
          data-settings-button
          @click="settings = settings ? '' : 'accounts'"
        >
          <X v-if="settings" /><Settings v-else />
        </IconButton>
      </template>
    </TitleBar>
    <TaskAlerts
      v-if="prefs && pulse.dueBatch && !draft && !editing && !settings"
      :batch="pulse.dueBatch"
    />
    <div
      :inert="!!draft"
      class="body work-area"
      :class="{
        'bottom-dock': bottomDock,
        'overlay-dock': overlayDock,
        'has-dock': assistant && !floating,
      }"
      :style="{
        '--dock-w': dockWidth ? dockWidth + 'px' : undefined,
        '--dock-limit': dockLimit + 'px',
        '--dock-h': dockHeight ? dockHeight + 'px' : undefined,
      }"
      v-if="prefs"
    >
      <section class="settings-frame page" v-if="settings">
        <div class="tools bar">
          <h2 class="grow">{{ t("设置", "Settings") }}</h2>
          <button
            @click="settings = ''"
            :title="t('关闭设置', 'Close settings')"
            :aria-label="t('关闭设置', 'Close settings')"
          >
            <ChevronLeft />
          </button>
        </div>
        <div class="body">
          <Preferences
            @vue:mounted="focusSettings"
            @security="navigate('Security', $event)"
            @help="help = $event"
            :section="section"
            @status="settingsStatus = $event"
            v-model="settings"
            @dirty="rulesDirty = $event"
            @changed="refresh"
          />
        </div>
      </section>
      <template v-else>
        <aside :class="['sidebar', { narrow }]">
          <button
            class="primary"
            :title="t('写邮件', 'Compose')"
            @click="write()"
          >
            <SquarePen /><span>{{ t("写邮件", "Compose") }}</span
            ><kbd aria-hidden="true">{{ isMac ? "⌘ N" : "Ctrl N" }}</kbd>
          </button>
          <FolderNavigation
            :folder="folder"
            :counts="counts"
            @navigate="navigate"
          />
          <MailboxPicker
            :accounts="accounts"
            :active="active"
            :all="prefs.all"
            v-model:open="picker"
            @choose="choose"
            @manage="settings = 'accounts'"
          />
        </aside>
        <Planner
          ref="plannerView"
          :key="origin?.folder ?? folder"
          v-if="
            plannerOpen ||
            (origin && !['Security', 'Reports'].includes(origin.folder))
          "
          v-show="plannerOpen"
          :folder="origin?.folder ?? folder"
          :sort="sort"
          :query="reading ? (origin?.query ?? '') : query"
          :version="version"
          @edit="editing = $event"
          @rules="settings = 'rules'"
          @open="readFromBoard"
          @menu="menuAt"
          @back="back"
          @changed="changed"
        />
        <Security
          :start="securityStart"
          v-if="folder === 'Security' || origin?.folder === 'Security'"
          v-show="!reading"
          :query="reading ? (origin?.query ?? '') : query"
          :version="version"
          @settings="settings = 'safety'"
          @open="readFromBoard"
        />
        <template v-if="!plannerOpen && !work">
          <section
            class="list"
            :style="{
              width: (compact ? 255 : Math.min(listWidth, listLimit)) + 'px',
            }"
          >
            <div class="bar tools">
              <template v-if="multi"
                ><b class="grow"
                  >{{ t("已选", "Selected") }} {{ picked.length }}</b
                ><button
                  class="primary"
                  :disabled="!picked.length"
                  @click="attach(picked)"
                >
                  <Sparkles />{{ t("添加到助手", "Attach") }}</button
                ><IconButton
                  :label="t('退出多选', 'Exit selection mode')"
                  @click="resetMulti"
                  ><X /></IconButton
              ></template>
              <template v-else>
                <button
                  v-if="reading"
                  @click="back"
                  :title="
                    origin?.folder === 'Reports'
                      ? t('返回报告', 'Back to reports')
                      : origin?.folder === 'Security'
                        ? t('返回安全中心', 'Back to security')
                        : origin?.folder === 'Tasks'
                          ? t('返回待办事项', 'Back to tasks')
                          : t('返回四象限', 'Back to matrix')
                  "
                >
                  <ChevronLeft /><ShieldCheck
                    v-if="origin?.folder === 'Security'"
                  /><ListChecks
                    v-else-if="origin?.folder === 'Tasks'"
                  /><Grid2x2 v-else-if="origin?.folder !== 'Reports'" />
                </button>
                <b class="ellipsis">{{
                  query
                    ? t("搜索结果", "Results")
                    : folder === "Inbox" && active.length > 1
                      ? t("统一收件箱", "Unified inbox")
                      : title
                }}</b><LoaderCircle
                  v-if="listBusy && total"
                  class="spin"
                  role="status"
                  :aria-label="t('正在读取邮件', 'Loading messages')"
                /><small v-else>{{ displayedCount }}</small>
                <div class="grow" />
                <button
                  v-if="
                    folder === 'Drafts' && (counts.ReviewDrafts || reviewDrafts)
                  "
                  :title="
                    reviewDrafts
                      ? t('显示全部草稿', 'Show all drafts')
                      : t('只看待核对的草稿', 'Show drafts for review')
                  "
                  @click="reviewDrafts = !reviewDrafts"
                >
                  <FilePenLine />{{
                    reviewDrafts
                      ? t("全部草稿", "All drafts")
                      : t("待核对", "For review")
                  }}
                </button>
                <button
                  :title="t('多选邮件', 'Select messages')"
                  @click="multi = true"
                >
                  <ListChecks />
                </button>
                <button
                  v-if="!reading && ['Inbox', 'Unread'].includes(folder)"
                  class="show-matrix"
                  @click="showMatrix"
                >
                  <Grid2x2 />{{ t("四象限", "Matrix") }}
                </button>
                <MailSortMenu :sort="sort" @choose="chooseSort" />
              </template>
            </div>
            <div v-if="listFailed" class="list-feedback bar" role="alert">
              <CircleAlert /><span class="grow">{{
                t("无法读取邮件列表", "Unable to load messages")
              }}</span
              ><button
                class="outline"
                @click="
                  dismissError();
                  load();
                "
                :disabled="listBusy"
              >
                <LoaderCircle v-if="listBusy" class="spin" /><RefreshCw
                  v-else
                />{{ t("重试", "Retry") }}
              </button>
            </div>
            <div
              v-show="!listFailed"
              class="scroll"
              ref="scroller"
              @scroll="scroll"
              :aria-busy="listBusy"
            >
              <EmptyState
                v-if="listBusy && !total"
                role="status"
                :title="t('正在读取邮件…', 'Loading messages…')"
                ><template #icon><LoaderCircle class="spin" /></template
              ></EmptyState>
              <EmptyState
                v-else-if="!total && !listFailed"
                class="empty"
                :title="
                  query
                    ? t('没有匹配的邮件', 'No matches')
                    : t('暂无邮件', 'No messages')
                "
              >
                <template #icon
                  ><Search v-if="query" /><MailOpen v-else
                /></template>
                <button v-if="query" class="outline" @click="clearSearch">
                  {{ t("清空搜索", "Clear search") }}
                </button>
              </EmptyState>
              <div
                :style="{ height: total * height + 'px', position: 'relative' }"
              >
                <div
                  :style="{
                    transform:
                      'translateY(' + Math.max(offset, range) * height + 'px)',
                  }"
                >
                  <MailRow
                    v-for="(r, i) in windowRows"
                    :index="Math.max(offset, range) + i"
                    @navigate="focusMail"
                    :key="JSON.stringify([r.owner, r.id])"
                    :r="r"
                    :height="height"
                    :folder="folder"
                    :multi="multi"
                    :active="multi ? has(r) : isCurrent(r)"
                    :account="byOwner.get(r.owner)"
                    :avatars="!prefs.appearance.hide_avatars"
                    @pick="pick(r, $event)"
                    @menu="menuAt($event, r)"
                  />
                </div>
              </div>
            </div>
            <SplitHandle
              v-if="!compact"
              class="resize"
              v-model="listWidth"
              :min="245"
              :max="listLimit"
              :fallback="360"
              :label="t('调整邮件列表宽度', 'Resize mail list')"
              @commit="layout"
              @reset="
                listWidth = 360;
                save('layout', null, { collapsed, width: null });
              "
            />
          </section>
          <Reader
            ref="readerPanel"
            v-if="selected"
            :key="JSON.stringify([selected.owner, selected.id])"
            :row="selected"
            :position="position"
            :total="total"
            @activity="inspectRun"
            @search="searchAddress"
            @task="toTask(selected!)"
            @edit-task="editing = $event"
            @attach="attach([selected!])"
            @move="step"
            @write="write"
            @mutate="(a, v) => selected && mutate(selected, a, v)"
            @ask="ask"
          />
          <section v-else class="center page">
            <div class="welcome-mark" aria-hidden="true">
              <i /><img
                src="../../../assets/owl.png"
                alt=""
                draggable="false"
              />
            </div>
            <h2>
              {{
                active.length
                  ? t("选择一封邮件", "Select a message")
                  : t("添加你的第一个邮箱", "Add your first account")
              }}
            </h2>
            <small>{{
              active.length
                ? t(
                    "在左侧列表中选择邮件进行阅读",
                    "Choose a message in the list",
                  )
                : t(
                    "使用授权登录，或手动配置 IMAP 和 SMTP",
                    "Sign in or configure IMAP and SMTP",
                  )
            }}</small>
            <button
              v-if="!active.length"
              class="primary"
              @click="settings = 'accounts'"
            >
              <Plus />{{ t("添加邮箱", "Add account") }}
            </button>
          </section>
        </template></template
      >
      <Workspace
        ref="reportsView"
        v-if="folder === 'Reports' || origin?.folder === 'Reports'"
        v-show="!settings && !reading"
        :hidden="!!settings || reading"
        :query="reading ? (origin?.query ?? '') : query"
        @source="readFromBoard"
        @settings="openSection"
        @clear-search="clearSearch"
      />
      <SplitHandle
        v-if="assistant && !floating && !overlayDock"
        class="dock-resize"
        reverse
        :horizontal="bottomDock"
        :label="t('调整助手大小', 'Resize assistant')"
        v-model="dockSize"
        :min="bottomDock ? 270 : 300"
        :max="dockLimit"
        :fallback="dockDefault"
        @commit="storeDock"
        @reset="
          dockSize = dockDefault;
          storeDock();
        "
      />
      <Assistant
        ref="chat"
        v-if="assistant"
        v-show="!floating"
        :page="settings"
        :guide-topic="help?.topic"
        :guide-provider="help?.provider"
        @detach="call('openAssistant')"
        :attached="multiple"
        :current="currentMail"
        @bindings="bindMails"
        @tool="openTool"
        @settings="settings = 'ai'"
        :row="chatRow"
        :action="floating ? { id: 0, kind: '' } : aiAction"
        @close="assistant = false"
        @reply="(v) => write('reply', v, chatRow)"
      />
    </div>
    <TaskEditor
      v-if="editing"
      :item="editing"
      @close="editing = undefined"
      @saved="savedTask"
    />
    <ActionMenu
      ref="mailMenu"
      :label="t('邮件操作', 'Mail actions')"
      @closed="menu = undefined"
      ><template v-if="menu">
        <button @click="toTask(menu.r)">
          <ListPlus />{{ t("转为待办", "Create task") }}
        </button>
        <hr />
        <small>{{ t("设置象限", "Set priority") }}</small>
        <button
          v-for="(label, key) in quadrants"
          :data-q="key"
          @click="mutate(menu.r, 'quadrant', key)"
        >
          <span class="priority grow">{{ label }}</span><Check
            v-if="menu.r.quadrant === key"
          />
        </button>
        <button @click="mutate(menu.r, 'quadrant', null)">
          {{ t("取消分类", "Clear priority") }}
        </button>
      </template></ActionMenu
    >
    <StatusBar
      :settings="settings"
      :settings-status="settingsStatus"
      :folder="folder"
      :draft="!!draft"
      :unread="counts.Unread || 0"
      @update="settings = 'about'"
    />
    <Compose
      ref="composingPanel"
      v-if="draft"
      :draft="draft"
      v-model:preferred="sender"
      :body="initialBody"
      @close="
        draft = undefined;
        load();
      "
    />
  </main>
</template>
