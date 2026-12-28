<script setup lang="ts">
import SegmentGroup from "../../shared/ui/SegmentGroup.vue";
// 阅读区与宿主之间只交换当前邮件双键、链接索引和已解码图片。@author Andersen
import {
  ref,
  shallowRef,
  computed,
  onMounted,
  onBeforeUnmount,
  watch,
} from "vue";
import {
  ArrowRight,
  Rows3,
  PanelsTopLeft,
  Reply,
  Check,
  RotateCcw,
  Ellipsis,
  Copy,
  Paperclip,
  FileText,
  Forward,
  Mail,
  MailOpen,
  Trash2,
  Archive,
  ArchiveRestore,
  Inbox,
  Star,
  ShieldAlert,
  SquarePen,
  ChevronDown,
  ChevronUp,
  Languages,
  Sparkles,
  ListPlus,
  MailWarning,
} from "lucide-vue-next";
import { call, t, warn, quadrants, type Row, type Reading } from "../../bridge";
import SenderDetails from "./SenderDetails.vue";
import RemoteImages from "./RemoteImages.vue";
import MailTracePanel from "./MailTracePanel.vue";
import ReadingOptions from "./ReadingOptions.vue";
import AttachmentCard from "./AttachmentCard.vue";
import ActionMenu from "../../shared/ui/ActionMenu.vue";
import { type Task } from "../tasks/planner";
import {
  pulse,
  readingSize,
  translationFirst,
  translationLanguages,
} from "../../bridge";
import { orderPair, type TextEdit } from "../../render/mailTranslation";
import MailFrame from "../../render/MailFrame.vue";
import { vMarkdown } from "../../render/index";
const props = defineProps<{ row: Row; position: number; total: number }>();
function copyBody() {
  return navigator.clipboard.writeText(mail.value?.body ?? "");
}
const emit = defineEmits<{
  activity: [string];
  search: [string];
  move: [number];
  task: [];
  editTask: [Task];
  attach: [];
  mutate: [string, unknown?];
  write: [string];
  ask: [string];
}>();
// 普通附件仅挂载首批元数据，后续按原索引交由宿主校验并读取文件。
const attachmentLimit = ref(20);
const readFailed = ref(false);
const mail = shallowRef<Reading>(),
  plain = ref(false),
  images = shallowRef<Record<string, string>>({}),
  loading = ref(false);
const key = { owner: props.row.owner, id: props.row.id };
const blocked = computed(
  () => props.row.restricted || props.row.folder === "Spam",
);
const html = computed(() =>
  !blocked.value && !plain.value ? mail.value?.html : undefined,
);
let generation = 0;
// 仅切换原信或受限状态时使模型请求失效。调整图片权限只重读排版。
let analysisContext = 0;
const expanded = ref(false),
  failed = ref(new Map<string, string>());
const sources = computed(
  () =>
    mail.value?.sources ??
    Array.from(new Set(mail.value?.domains)).map((host) => ({
      host,
      count: 1,
      approved: !!mail.value?.approved?.includes(host),
      blocked: false,
      locked: false,
      sender: null,
      rules: [],
    })),
);
const linked = ref<Task[]>([]);
async function showTasks(
  event: MouseEvent | KeyboardEvent,
  show: (event: MouseEvent | KeyboardEvent) => void,
) {
  show(event);
  const seq = generation;
  const tasks = await call<Task[]>("tasks", { action: "linked", mail: key });
  if (seq === generation && !blocked.value) linked.value = tasks;
}
watch(
  () => pulse.value.revision,
  () => (linked.value = []),
);

onBeforeUnmount(() => generation++);
const loadedHosts = ref<Record<string, string[]>>({});
// 写信只回传仍在当前视图展示的远程图，宿主按原信、槽位和授权复验。
function visiblePictures(owner?: string, id?: string) {
  if (blocked.value || plain.value || key.owner !== owner || key.id !== id)
    return;
  const slots: Record<string, string> = {};
  let length = 0;
  for (const slot of Object.values(loadedHosts.value).flat()) {
    const png = images.value[slot];
    if (!png || length + png.length > Math.ceil((16 * 1024 * 1024) / 3) * 4)
      continue;
    slots[slot] = png;
    length += png.length;
    if (Object.keys(slots).length === 12) break;
  }
  return length ? slots : undefined;
}
defineExpose({ visiblePictures });
// 仅当前邮件有效。即使其他来源修改了权限，也不能自动重载用户刚隐藏的图片。
const hiddenHosts = new Set<string>();
function hideImages(domain: string) {
  hiddenHosts.add(domain);
  const next = { ...images.value };
  for (const slot of loadedHosts.value[domain] ?? []) delete next[slot];
  images.value = next;
  delete loadedHosts.value[domain];
  failed.value.delete(domain);
}
async function loadImages(domain: string, automatic = false) {
  const seq = generation;
  const previous = loadedHosts.value[domain];
  // 重试过程中仍可隐藏图片，迟到的成功或失败都不能重新显示该组。
  const stale = () =>
    seq !== generation ||
    blocked.value ||
    previous !== loadedHosts.value[domain];
  loading.value = true;
  try {
    const loaded = await call<Record<string, string>>("images", {
      ...key,
      domain,
      automatic,
    });
    if (stale()) return;
    const received = Object.keys(loaded);
    if (domain && !received.length) {
      failed.value.set(domain, t("没有匹配的图片", "No matching images"));
      return;
    }
    failed.value.delete(domain);
    const slots = { ...images.value, ...loaded };
    if (
      Object.values(slots).reduce((n, s) => n + s.length, 0) >
      32 * 1024 * 1024
    )
      throw new Error(t("本封邮件已达到图片容量上限", "Image limit reached"));
    images.value = slots;
    if (domain) {
      hiddenHosts.delete(domain);
      // 同域重试可能仅补回缺失的图片，隐藏与引用均须覆盖已显示的全部槽位。
      loadedHosts.value[domain] = [
        ...new Set([...(previous ?? []), ...received]),
      ];
    }
  } catch (e) {
    if (stale()) return;
    // 只展示已知失败阶段，不把下载地址、服务器响应或凭据拼入提示。
    if (domain && !String(e).includes("已取消")) {
      const stages: Record<string, string> = {
        "无法回读原信，请检查邮箱连接和原信是否可用":
          "Check your mailbox connection and whether the message is available",
        "原信与本地排版不一致，已停止加载图片":
          "Images blocked because the message no longer matches the saved layout",
        图片来源解析到了受限地址: "Address blocked by network policy",
        解析图片来源超时: "DNS lookup timed out",
        "无法解析图片来源，请检查网络": "Check DNS and network connection",
        未加载到可显示的图片: "Could not download or decode images",
        图片授权或邮件已变化: "Message or permission changed",
      };
      const reason = String(e);
      failed.value.set(
        domain,
        Object.hasOwn(stages, reason) ? t(reason, stages[reason]) : "",
      );
    }
    throw e;
  } finally {
    if (seq === generation) loading.value = false;
  }
}
async function read() {
  const seq = ++generation;
  images.value = {};
  loadedHosts.value = {};
  failed.value.clear();
  loading.value = false;
  readFailed.value = false;
  let data: Reading;
  try {
    data = await call<Reading>("read", key);
  } catch (error) {
    if (seq === generation) {
      mail.value = undefined;
      readFailed.value = true;
      warn(error);
    }
    return;
  }
  if (seq !== generation) return;
  mail.value = data;
  if (blocked.value || !data.html) return;
  if (data.html.match(/<img[^>]+src="\d+\.png"/i))
    await loadImages("").catch(warn);
  // 仅对已明确授权的普通图片逐域加载。Rust 会在每次请求前重新验证授权。
  for (const domain of new Set(data.approved ?? [])) {
    if (seq !== generation || blocked.value || plain.value || document.hidden)
      return;
    if (domain && !hiddenHosts.has(domain) && data.domains.includes(domain))
      await loadImages(domain, true).catch(warn);
  }
}
// 只在用户请求时回读原信。回读失败保留现有正文，可原地重试。
const restoring = ref(false);
const restoreError = ref("");
const layoutNotice = computed(() => {
  if (restoreError.value) return restoreError.value;
  if (restoring.value)
    return t("正在从邮箱只读获取原信…", "Retrieving the original message…");
  if (mail.value?.restoreLayout)
    return mail.value.html
      ? t(
          "可从邮箱补齐原信排版和链接。",
          "Retrieve the original layout and links from your mailbox.",
        )
      : t(
          "本机仅有文本，可从邮箱只读获取原信。",
          "Only text is saved. Retrieve the original from your mailbox.",
        );
  switch (mail.value?.fallback) {
    case "missing":
      return t(
        "本机未保存原始排版，已显示纯文本。",
        "No saved layout. Showing plain text.",
      );
    case "invalid":
    case "limited":
      return t(
        "原始排版无法安全显示，已切换到纯文本。",
        "The layout could not be displayed safely. Showing plain text.",
      );
    default:
      return "";
  }
});
/// 只传邮箱及邮件编号。权限变化或组件销毁后不把迟到的结果写回界面。
async function restoreLayout() {
  if (restoring.value || blocked.value || !mail.value?.restoreLayout) return;
  const context = analysisContext;
  restoring.value = true;
  restoreError.value = "";
  try {
    await call("restoreLayout", key);
    if (context !== analysisContext) return;
    plain.value = false;
    await read();
  } catch {
    if (context === analysisContext)
      restoreError.value = t(
        "未能补齐排版，请检查邮箱连接和原信是否可用。",
        "Could not restore the layout. Check the connection and original message.",
      );
  } finally {
    restoring.value = false;
  }
}
onMounted(read);
// 当前邮件转入限制状态时，先卸下旧正文和资源操作，避免等待重读时仍显示旧内容。
watch(
  blocked,
  () => {
    analysisContext++;
    restoreError.value = "";
    mail.value = undefined;
    return read();
  },
  { flush: "sync" },
);
const view = ref("original"),
  result = ref(0),
  zoom = ref(100),
  asText = ref(false);
async function removeAnalysis(id: string) {
  const item = analysis.value.find((v) => v.id === id);
  if (item?.temporary) temporary.delete(item.target || "summary");
  else await call("settings", { action: "deleteResult", ...key, result: id });
  analysis.value = analysis.value.filter((r) => r.id !== id);
  result.value = 0;
  view.value = "original";
}
const copyAnalysis = (text: string) => navigator.clipboard.writeText(text);
// 宿主按 snake_case 返回分析类型，不能用界面文案判定新版数据。
type Version = {
  time: number;
  id: string;
  model: string;
  /** 已保存结果的目录不包含正文，只有主动打开后读取当前版本。 */
  lazy?: boolean;
  body?: string;
  title: string;
  kind?: "summary" | "translation";
  target?: string;
  partial?: boolean;
  temporary?: boolean;
  // 仅临时版本携带宿主核验过的原信标识。
  source?: string;
  pairs?: [string, string][];
  structured?: boolean;
  /** 已保存版本按需取回原位映射，临时结果随当前请求返回。 */
  canMap?: boolean;
  /** 受限于当前邮件的安全文本替换。 */
  edits?: TextEdit[];
  revise?: boolean;
  summary?: string;
};
const analysis = ref<Version[]>([]);
const suggested = ref("");
const language = ref("");
// 仅在当前阅读组件中各保留一份摘要和每种语言的最新译文，不写入存储或助手历史。
const temporary = new Map<string, Version>();
onBeforeUnmount(() => {
  analysisContext++;
  analysisRequest++;
  temporary.clear();
});
// 有可用的本地结果时点击快捷动作只切换视图，不发起新的模型请求。
// 保持已选择的历史版本，收起后重新展开不会悄悄改成最新一版。
function matchingVersion(kind: "translation" | "summary", target = "") {
  const matches = (v: Version) =>
    kind === "translation"
      ? !!v.target && (!target || v.target === target)
      : v.kind === "summary" || (!v.kind && v.title === "AI 摘要");
  const current = analysis.value[result.value];
  return current && matches(current)
    ? result.value
    : analysis.value.findIndex(matches);
}
const summaryIndex = computed(() => matchingVersion("summary"));
const translationIndex = computed(() => {
  const preferred = matchingVersion("translation", language.value);
  return preferred >= 0 ? preferred : matchingVersion("translation");
});
const targetLanguage = computed(
  () =>
    language.value ||
    analysis.value[translationIndex.value]?.target ||
    suggested.value,
);
const showingSummary = computed(
  () => view.value !== "original" && result.value === summaryIndex.value,
);
const showingTranslation = computed(
  () => view.value !== "original" && result.value === translationIndex.value,
);
// 选中摘要时也能直接切到已保存的译文，切视图绝不调用模型。
function selectView(next: string) {
  if (next === "paired") {
    if (translationIndex.value < 0) return;
    result.value = translationIndex.value;
  }
  view.value = next;
}
function chooseVersion() {
  language.value = analysis.value[result.value]?.target || language.value;
  view.value = "translated";
}
function quickResult(kind: "summary" | "translate", target = "") {
  const index =
    kind === "summary"
      ? summaryIndex.value
      : target
        ? matchingVersion("translation", target)
        : translationIndex.value;
  if (index < 0) return runReader(kind, target || targetLanguage.value);
  const close = !target && view.value !== "original" && result.value === index;
  result.value = index;
  chooseVersion();
  if (close) view.value = "original";
}
// 进度不包含邮件正文，恢复时仅提交原信标识和进度编号。
type Progress = {
  id: string;
  model: string;
  target: string;
  done: number;
  total: number;
};
const paused = ref<Progress[]>([]),
  running = ref<string>(),
  resuming = ref(false);
// 首次读取本地历史之前，不能把“查看结果”误判为需要联网的新请求。
const analysisReady = ref(false);
const analysisFailed = ref(false);
let analysisRequest = 0;
// 原位排版和段落对照按版本共用一次本机读取。保留原信隔离，不向邮件开放脚本或宿主调用。
type Presentation = {
  /** 与宿主重译索引严格同序。 */
  pairs: [string, string][];
  /** 按原文及链接身份校验的替换。 */
  edits: TextEdit[];
};
const mapped = shallowRef<Presentation>();
const mapping = ref(false);
const paragraphMode = ref(false);
// 原位排版失败时已展示段落对照，避免提供点了没有变化的切换按钮。
const analysisFrame = ref<InstanceType<typeof MailFrame>>();
// 版本菜单与阅读内容分离，只保留正在查看的一份已存结果。
const detail = shallowRef<Version>();
const detailFailed = ref(false);
const retryDetail = ref(0);
const currentVersion = computed(() => {
  const entry = analysis.value[result.value];
  return entry?.lazy && entry.id === detail.value?.id ? detail.value : entry;
});
// 逐段重译只对可修改的版本开放，提示与实际菜单共用同一条件。
const canRevise = computed(() => !!currentVersion.value?.revise);
const paragraphHint = computed(() =>
  canRevise.value
    ? t(
        "右键点击段落或聚焦后按回车，可复制或重译此段。",
        "Right-click a paragraph or focus it and press Enter to copy or retranslate it.",
      )
    : t(
        "右键点击段落或聚焦后按回车，可复制原文或译文。",
        "Right-click a paragraph or focus it and press Enter to copy the original or translation.",
      ),
);
// 只按正在查看的版本标注语言，切到历史译文时不沿用默认目标语。
const pairLabels = computed(() => {
  const code = currentVersion.value?.target;
  const lang =
    code && Object.hasOwn(translationLanguages, code) ? code : undefined;
  const name = lang ? translationLanguages[lang] : "";
  return {
    original: t("原文", "Original"),
    translated: [t("译文", "Translation"), name].filter(Boolean).join(" · "),
    lang,
    name: name || t("译文", "Translation"),
  };
});
// 只交换每一对的展示位置，保持段落索引和复制、重译操作的含义不变。
const pairOrder = computed(() =>
  orderPair<"original" | "translated">(
    "original",
    "translated",
    translationFirst.value,
  ),
);
// 段落和全文对照共用悬停提示与朗读标签，不在正文中插入可复制的标记。
const pairAttrs = computed(() => ({
  original: {
    role: "group",
    title: pairLabels.value.original,
    "aria-label": pairLabels.value.original,
  },
  translated: {
    role: "group",
    title: pairLabels.value.translated,
    "aria-label": pairLabels.value.translated,
    "data-owl-translation": "",
    lang: pairLabels.value.lang,
  },
}));
const pairedRows = computed(
  () => currentVersion.value?.pairs ?? mapped.value?.pairs,
);
const edits = computed(
  () => currentVersion.value?.edits ?? mapped.value?.edits,
);
const translation = computed(() => {
  const paired = view.value === "paired";
  if (
    !html.value ||
    !edits.value?.length ||
    view.value === "original" ||
    (paired ? paragraphMode.value : asText.value)
  )
    return;
  return {
    edits: edits.value,
    paired,
    translationFirst: paired && translationFirst.value,
    labels: pairLabels.value,
    tailLabels: {
      quote: t("历史引用", "Quoted message"),
      subscription: t("订阅页脚", "Subscription details"),
    },
  };
});
// 原文视图只读目录。译文与对照共用详情请求，切信、权限变化和离开阅读区时作废迟到的结果。
watch(
  [
    () => {
      const v = analysis.value[result.value];
      return !blocked.value &&
        view.value !== "original" &&
        (v?.lazy || v?.structured || (v?.canMap && mail.value?.html))
        ? v.id
        : undefined;
    },
    retryDetail,
  ],
  async ([id], _, onCleanup) => {
    let current = true;
    onCleanup(() => {
      current = false;
    });
    detail.value = undefined;
    detailFailed.value = false;
    mapped.value = undefined;
    mapping.value = !!id;
    if (!id) return;
    const lazy = analysis.value[result.value]?.lazy;
    try {
      if (lazy) {
        const data = await call<Version>("config", {
          page: "readerResult",
          version: id,
          ...key,
        });
        if (!current) return;
        if (data?.id !== id || typeof data.body !== "string")
          throw new Error(t("此版本暂时不可用", "Version unavailable"));
        detail.value = data;
      } else {
        const data = await call<Presentation>("config", {
          page: "paragraphs",
          version: id,
          ...key,
        });
        if (current) mapped.value = data;
      }
    } catch (e) {
      if (current) {
        detailFailed.value = !!lazy;
        warn(e);
      }
    } finally {
      if (current) mapping.value = false;
    }
  },
);
watch(view, () => {
  paragraphMode.value = false;
});
async function revise(index: number) {
  const prior = currentVersion.value;
  if (!prior?.revise || blocked.value || resuming.value || running.value)
    return;
  resuming.value = true;
  try {
    const reply = await call<{ version: string }>("ask", {
      kind: "translate",
      mail: key,
      reader: true,
      revision: prior.id,
      paragraph: index,
    });
    await refreshAfterAction();
    if (
      analysis.value[result.value]?.id !== prior.id ||
      view.value !== "paired"
    )
      return;
    const next = analysis.value.findIndex((v) => v.id === reply.version);
    if (next >= 0) result.value = next;
  } finally {
    resuming.value = false;
  }
}
// 同步轮询可能抢先刷新版本。手动生成须等待最后一次有效查询完成再选择结果。
let latestAnalysis: Promise<void> | undefined;
function loadAnalysis() {
  latestAnalysis = queryAnalysis();
  return latestAnalysis;
}
async function refreshAfterAction() {
  let pending = loadAnalysis();
  while (true) {
    await pending;
    if (!latestAnalysis || pending === latestAnalysis) return;
    pending = latestAnalysis;
  }
}
async function queryAnalysis() {
  const seq = ++analysisRequest;
  const data = blocked.value
    ? undefined
    : await call<{
        suggested?: string;
        source?: string;
        versions: Version[];
        paused: Progress[];
        running?: string;
      }>("config", {
        page: "analysis",
        ...key,
        checkSource: temporary.size > 0,
      }).catch((error) => {
        if (seq === analysisRequest) analysisFailed.value = true;
        throw error;
      });
  if (seq !== analysisRequest) return;
  analysisReady.value = !!data;
  analysisFailed.value = false;
  const previous = analysis.value[result.value]?.id;
  // 邮件编号不变也可能收到新正文。权限收紧或原信核验失败时丢弃临时结果。
  for (const [slot, version] of temporary) {
    if (!data?.source || version.source !== data.source) temporary.delete(slot);
  }
  if (!data) language.value = "";
  suggested.value = data?.suggested ?? "";
  analysis.value = data?.versions ?? [];
  for (const version of temporary.values()) analysis.value.unshift(version);
  result.value = Math.max(
    0,
    analysis.value.findIndex((v) => v.id === previous),
  );
  if (previous && analysis.value[result.value]?.id !== previous)
    view.value = "original";
  paused.value = data?.paused ?? [];
  running.value = data?.running;
}
// 复用宿主的邮件权限、预算、分段翻译及进度。仅本次返回的具体版本可以自动展开。
async function runReader(
  kind: "translate" | "summary",
  target = "",
  resume?: string,
) {
  if (
    resuming.value ||
    running.value ||
    blocked.value ||
    !analysisReady.value ||
    analysisFailed.value
  )
    return;
  const seq = analysisContext;
  resuming.value = true;
  try {
    const reply = await call<{ version?: string | null; temporary?: Version }>(
      "ask",
      {
        reader: true,
        kind,
        mail: key,
        resume,
        target: kind === "translate" && !resume ? target : undefined,
      },
    );
    if (seq !== analysisContext || blocked.value) return;
    if (reply.temporary) {
      const slot = reply.temporary.target || "summary";
      temporary.delete(slot);
      temporary.set(slot, reply.temporary);
    }
    const id = reply.temporary?.id || reply.version;
    await refreshAfterAction();
    if (seq !== analysisContext || blocked.value) return;
    const index = analysis.value.findIndex((v) => v.id === id);
    if (index >= 0) {
      result.value = index;
      chooseVersion();
    } else {
      warn(
        t(
          "未找到本次结果，请刷新本地版本。",
          "Result unavailable. Refresh saved versions.",
        ),
      );
    }
  } catch (error) {
    if (seq === analysisContext) warn(error);
  } finally {
    resuming.value = false;
  }
}
watch(() => [pulse.value.revision, blocked.value], loadAnalysis, {
  immediate: true,
});
</script>
<template>
  <section class="reader page" v-if="mail">
    <div
      class="tools bar"
      role="group"
      :aria-label="t('邮件操作', 'Message actions')"
    >
      <button v-if="row.folder === 'Drafts'" @click="emit('write', 'edit')">
        <SquarePen />{{
          row.awaiting ? t("核对草稿", "Review draft") : t("继续编辑", "Edit")
        }}
      </button>
      <button
        v-else-if="row.folder !== 'Trash'"
        :title="t('回复', 'Reply')"
        @click="emit('write', 'reply')"
        :disabled="blocked"
      >
        <Reply /><span>{{ t("回复", "Reply") }}</span>
      </button>
      <button
        v-if="!['Drafts', 'Trash'].includes(row.folder)"
        :title="t('转发', 'Forward')"
        @click="emit('write', 'forward')"
        :disabled="blocked"
      >
        <Forward /><span>{{ t("转发", "Forward") }}</span>
      </button>
      <button
        class="read-state"
        @click="emit('mutate', 'seen', row.unread)"
        :title="
          row.unread ? t('标记已读', 'Mark read') : t('标记未读', 'Mark unread')
        "
      >
        <MailOpen v-if="row.unread" /><Mail v-else />
      </button>
      <button
        v-if="['Inbox', 'Archive'].includes(row.folder)"
        :title="
          row.folder === 'Archive'
            ? t('移回收件箱', 'Move to inbox')
            : t('归档', 'Archive')
        "
        @click="emit('mutate', 'archive')"
      >
        <ArchiveRestore v-if="row.folder === 'Archive'" /><Archive v-else />
      </button>
      <button
        :title="
          row.folder === 'Trash'
            ? t('恢复', 'Restore')
            : t('移到已删除', 'Move to trash')
        "
        @click="emit('mutate', 'trash')"
      >
        <RotateCcw v-if="row.folder === 'Trash'" /><Trash2 v-else />
      </button>
      <ActionMenu
        v-if="row.folder === 'Inbox'"
        :label="t('更多邮件操作', 'More actions')"
      >
        <template #trigger="{ show, open }"
          ><button
            :aria-expanded="open"
            aria-haspopup="menu"
            :title="t('更多邮件操作', 'More actions')"
            @click="show"
            @keydown.up.down.prevent="show"
          >
            <Ellipsis /></button
        ></template>
        <button role="menuitem" @click="copyBody">
          <Copy />{{ t("复制正文", "Copy message") }}
        </button>
        <button role="menuitem" @click="emit('mutate', 'spam')">
          <MailWarning />{{ t("标为垃圾邮件", "Mark as junk") }}
        </button>
      </ActionMenu>
      <button v-else :title="t('复制正文', 'Copy message')" @click="copyBody">
        <Copy />
      </button>
      <div class="grow" />
      <small v-if="position >= 0">{{ position + 1 }} / {{ total }}</small>
      <button
        :title="t('上一封', 'Previous')"
        :disabled="position <= 0"
        @click="emit('move', -1)"
      >
        <ChevronUp /></button
      ><button
        :title="t('下一封', 'Next')"
        :disabled="position < 0 || position + 1 >= total"
        @click="emit('move', 1)"
      >
        <ChevronDown />
      </button>
    </div>
    <!-- 纯文本、分析结果和附件共用外层滚动区，保留浏览器原生翻页键。 -->
    <div
      class="message"
      :class="{ rich: html }"
      role="region"
      :aria-label="t('邮件内容', 'Message content')"
      tabindex="0"
    >
      <div class="bar subject-line">
        <h1 class="grow" dir="auto">
          {{ mail.title || t("（无主题）", "(No subject)") }}
        </h1>
        <button
          v-if="!blocked"
          :title="t('添加到当前会话', 'Attach to conversation')"
          @click="emit('attach')"
        >
          <Sparkles />
        </button>
        <button
          :title="row.starred ? t('取消星标', 'Unstar') : t('添加星标', 'Star')"
          :aria-pressed="row.starred"
          @click="emit('mutate', 'star')"
        >
          <Star :class="{ gold: row.starred }" />
        </button>
      </div>
      <div class="bar identity-line">
        <SenderDetails
          :row="row"
          :mail="mail"
          @search="emit('search', $event)"
        />
        <div class="bar priority-select" :data-q="row.quadrant">
          <span v-if="row.quadrant" class="priority"></span
          ><select
            :aria-label="t('设置象限', 'Set priority')"
            :value="row.quadrant ?? ''"
            @change="
              emit(
                'mutate',
                'quadrant',
                ($event.target as HTMLSelectElement).value || null,
              )
            "
          >
            <option value="">{{ t("未分类", "Unassigned") }}</option>
            <option v-for="(name, k) in quadrants" :data-q="k" :value="k">
              {{ name }}
            </option></select
          ><ChevronDown aria-hidden="true" />
        </div>
      </div>
      <div
        v-if="blocked || row.review"
        class="panel danger bar wrap safety-notice"
      >
        <ShieldAlert /><span class="grow">
          {{
            mail.reason || t("受限内容，仅显示纯文本", "Restricted. Text only.")
          }} </span
        ><button v-if="row.folder === 'Spam'" @click="emit('mutate', 'spam')">
          <Inbox />{{ t("移回收件箱", "Move to inbox") }}
        </button>
        <button v-if="row.review" @click="emit('mutate', 'review', 'ack')">
          {{ t("已核对", "Reviewed") }}
        </button>
      </div>
      <div class="bar wrap action-strip">
        <div
          role="group"
          :aria-label="t('邮件助手', 'Message tools')"
          class="bar wrap quick"
          v-if="!blocked && !['Trash', 'Drafts'].includes(row.folder)"
        >
          <button v-if="analysisFailed" @click="loadAnalysis">
            <RotateCcw />{{
              t("读取失败，重新加载本地结果", "Retry loading saved results")
            }}
          </button>
          <button
            :disabled="resuming || !analysisReady || analysisFailed"
            :aria-pressed="showingSummary"
            @click="quickResult('summary')"
          >
            <FileText />{{
              showingSummary
                ? t("收起摘要", "Hide summary")
                : summaryIndex >= 0
                  ? t("查看摘要", "Show summary")
                  : t("总结邮件", "Summarize")
            }}
          </button>
          <span class="bar translation-actions">
            <button
              v-if="running"
              @click="call('stopTranslation', { ticket: running })"
            >
              <Languages />{{ t("暂停翻译", "Pause translation") }}
            </button>
            <button
              v-else
              :disabled="resuming || !analysisReady || analysisFailed"
              :aria-pressed="showingTranslation"
              @click="quickResult('translate')"
            >
              <Languages />{{
                showingTranslation
                  ? t("返回原文", "Show original")
                  : translationIndex >= 0
                    ? t("查看译文", "Show translation")
                    : targetLanguage
                      ? t("译成", "Translate to ") +
                        translationLanguages[targetLanguage]
                      : t("翻译正文", "Translate")
              }}
            </button>
            <ActionMenu
              v-if="!running"
              :label="t('译文语言', 'Translation language')"
            >
              <template #trigger="{ show, open }">
                <button
                  class="language-picker"
                  :disabled="resuming || !analysisReady || analysisFailed"
                  :aria-label="t('选择译文语言', 'Choose translation language')"
                  aria-haspopup="menu"
                  :aria-expanded="open"
                  @click="show($event)"
                  @keydown.up.down.prevent="show($event)"
                >
                  <ChevronDown />
                </button>
              </template>
              <button
                v-for="(name, code) in translationLanguages"
                :key="code"
                role="menuitemradio"
                :aria-checked="code === targetLanguage"
                @click="quickResult('translate', code)"
              >
                <span class="grow">{{ name }}</span>
                <small>{{
                  matchingVersion("translation", code) >= 0
                    ? t("查看译文", "View")
                    : t("翻译", "Translate")
                }}</small>
                <Check v-if="code === targetLanguage" />
              </button>
            </ActionMenu>
          </span>
          <ActionMenu :label="t('邮件待办', 'Mail tasks')">
            <template #trigger="{ show, open }"
              ><button
                aria-haspopup="menu"
                :aria-expanded="open"
                @click="showTasks($event, show)"
                @keydown.up.down.prevent="showTasks($event, show)"
              >
                <ListPlus />{{ t("待办", "Task") }}<ChevronDown /></button
            ></template>
            <button role="menuitem" @click="emit('task')">
              <ListPlus />{{ t("新建待办", "New task") }}
            </button>
            <button
              role="menuitem"
              :disabled="['Trash', 'Drafts'].includes(row.folder)"
              @click="emit('ask', 'tasks')"
            >
              <Sparkles />{{ t("AI 提取待办", "Extract tasks") }}
            </button>
            <template v-if="linked.length"
              ><hr />
              <small>{{ t("关联待办", "Linked tasks") }}</small><button
                role="menuitem"
                v-for="v in linked"
                :key="v.id"
                @click="emit('editTask', v)"
              >
                <Check v-if="v.done" /><SquarePen v-else />{{ v.title }}
              </button></template
            >
          </ActionMenu>
          <button @click="emit('ask', 'reply')">
            <Reply />{{ t("起草回复", "Draft reply") }}
          </button>
        </div>
        <ReadingOptions
          v-model:plain="plain"
          :mail="mail"
          :blocked="blocked"
          @open="call('link', { ...key, index: $event })"
        />
      </div>
      <div
        v-if="!blocked && !['Trash', 'Drafts'].includes(row.folder)"
        v-for="p in paused"
        :key="p.id"
        class="bar wrap"
      >
        <small class="grow"
          >{{ p.target }} · {{ p.model }} · {{ p.done }} / {{ p.total }}</small
        >
        <button
          v-if="!running"
          :disabled="resuming"
          @click="runReader('translate', '', p.id)"
        >
          <Languages />{{ t("继续翻译", "Resume translation") }}
        </button>
      </div>
      <MailTracePanel
        v-if="mail.trace && !blocked"
        :trace="mail.trace"
        :mail-key="key"
        @activity="emit('activity', $event)"
      />
      <div
        class="bar wrap layout-notice"
        v-if="!blocked && layoutNotice && view === 'original'"
      >
        <span role="status" class="grow">{{ layoutNotice }}</span>
        <button
          v-if="mail.restoreLayout"
          :disabled="restoring"
          @click="restoreLayout"
        >
          <RotateCcw />{{
            restoreError
              ? t("重试", "Retry")
              : mail.html
                ? t("补齐原信链接", "Restore original links")
                : t("补齐排版", "Restore layout")
          }}
        </button>
      </div>
      <RemoteImages
        v-if="
          !blocked &&
          sources.length &&
          html &&
          (view === 'original' || translation)
        "
        v-model:expanded="expanded"
        :row="row"
        :sources="sources"
        :loaded-hosts="loadedHosts"
        :failed="failed"
        :loading="loading"
        @hide="hideImages"
        @load="loadImages"
        @changed="read"
      />
      <SegmentGroup
        class="bar wrap quick versions"
        v-if="!blocked && analysis.length"
      >
        <button
          v-for="(label, k) in {
            original: t('原文', 'Original'),
            translated: t('译文与摘要', 'Translations & summaries'),
            paired: t('双语对照', 'Bilingual'),
          }"
          :aria-pressed="view === k"
          :class="{ active: view === k }"
          @click="selectView(k)"
          :disabled="k === 'paired' && translationIndex < 0"
          :title="
            k === 'paired' && translationIndex < 0
              ? t('请先翻译正文', 'Translate the message first')
              : undefined
          "
        >
          {{ label }}
        </button>
        <select
          v-model="result"
          :aria-label="t('历史版本', 'Version')"
          @change="chooseVersion"
        >
          <option v-for="(v, i) in analysis" :key="v.id" :value="i">
            {{ v.title }}
            {{ v.target ? translationLanguages[v.target] || v.target : "" }} ·
            {{ new Date(v.time * 1000).toLocaleString() }}
          </option>
        </select>
      </SegmentGroup>
      <div
        v-if="!blocked && analysis[result] && view !== 'original'"
        class="stack report-output"
        :class="{ formatted: translation }"
      >
        <div class="bar wrap">
          <small class="grow result-source">
            <span v-if="view === 'paired'" class="pair-key">
              <template v-for="(side, index) in pairOrder" :key="side">
                <ArrowRight v-if="index" aria-hidden="true" />
                <span :class="side" :title="pairLabels[side]">
                  <FileText v-if="side === 'original'" aria-hidden="true" />
                  <Languages v-else aria-hidden="true" />
                  {{
                    side === "original" ? pairLabels.original : pairLabels.name
                  }}
                </span>
              </template>
            </span>
            <span
              >{{ analysis[result].model }}
              {{
                analysis[result].temporary
                  ? t("· 仅本次查看，未保存", "· Temporary, not saved")
                  : ""
              }}</span
            >
          </small>
          <button
            v-if="!['Trash', 'Drafts'].includes(row.folder)"
            :disabled="running != null || resuming"
            @click="
              runReader(
                analysis[result].target ? 'translate' : 'summary',
                analysis[result].target,
              )
            "
          >
            <Sparkles />{{
              analysis[result].target
                ? t("重新翻译", "Translate again")
                : t("重新总结", "Summarize again")
            }}
          </button>
          <button
            :disabled="zoom <= 70"
            @click="zoom -= 10"
            :aria-label="t('缩小字号', 'Zoom out')"
            :title="t('缩小字号', 'Zoom out')"
          >
            −</button
          ><button
            @click="zoom = 100"
            :title="t('恢复默认字号', 'Reset text size')"
            :aria-label="
              t('恢复默认字号', 'Reset text size') + ' · ' + zoom + '%'
            "
          >
            {{ zoom }}%</button
          ><button
            :disabled="zoom >= 180"
            @click="zoom += 10"
            :aria-label="t('放大字号', 'Zoom in')"
            :title="t('放大字号', 'Zoom in')"
          >
            +
          </button>
          <button
            v-if="view !== 'paired'"
            :title="
              asText
                ? t('恢复正文排版', 'Restore formatting')
                : t('仅显示纯文本', 'Show plain text only')
            "
            @click="asText = !asText"
          >
            <PanelsTopLeft v-if="asText" /><FileText v-else />{{
              asText
                ? html && edits?.length
                  ? t("原始排版", "Original layout")
                  : t("格式化显示", "Formatted text")
                : t("纯文本", "Plain text")
            }}
          </button>
          <button
            v-else-if="
              html &&
              edits?.length &&
              pairedRows?.length &&
              !mapping &&
              (paragraphMode || analysisFrame?.hasLayout)
            "
            :title="
              paragraphMode
                ? t(
                    '恢复原邮件的图文排版',
                    'Restore the original message layout',
                  )
                : canRevise
                  ? t(
                      '按段落对照原文和译文，可单独复制或重译',
                      'Compare paragraphs to copy or retranslate them',
                    )
                  : t(
                      '按段落对照原文和译文，可单独复制',
                      'Compare paragraphs to copy either version',
                    )
            "
            @click="paragraphMode = !paragraphMode"
          >
            <PanelsTopLeft v-if="paragraphMode" /><Rows3 v-else />{{
              paragraphMode
                ? t("原始排版", "Original layout")
                : t("段落对照", "Compare paragraphs")
            }}
          </button>
          <button
            :disabled="!currentVersion?.body"
            @click="copyAnalysis(currentVersion?.body ?? '')"
          >
            <Copy />{{
              showingTranslation
                ? t("复制译文", "Copy translation")
                : showingSummary
                  ? t("复制摘要", "Copy summary")
                  : t("复制结果", "Copy result")
            }}
          </button>
          <button
            :title="t('删除此版本', 'Delete version')"
            @click="removeAnalysis(analysis[result].id)"
          >
            <Trash2 />
          </button>
        </div>
        <div class="analysis-body" :style="{ fontSize: zoom + '%' }">
          <small v-if="currentVersion?.partial">{{
            t("仅翻译了部分正文", "Partial translation")
          }}</small>
          <p v-if="currentVersion?.summary">{{ currentVersion?.summary }}</p>
          <small v-if="mapping" role="status">{{
            analysis[result].lazy
              ? t("正在读取本地结果…", "Loading saved result…")
              : t("正在对齐原文…", "Matching paragraphs…")
          }}</small>
          <button v-else-if="detailFailed" @click="retryDetail++">
            {{ t("重新读取此版本", "Reload saved version") }}
          </button>
          <MailFrame
            v-else
            ref="analysisFrame"
            :html="translation ? html : undefined"
            :translation="translation"
            :pictures="images"
            :scale="zoom"
            :title="
              view === 'paired'
                ? t('双语邮件', 'Bilingual message')
                : t('邮件译文', 'Translated message')
            "
          >
            <small
              v-if="
                translation ||
                (html &&
                  !asText &&
                  !paragraphMode &&
                  currentVersion?.target &&
                  !edits?.length)
              "
              role="status"
              >{{
                t(
                  "无法核对原文位置，已显示文本译文。",
                  "Could not match the layout. Showing text.",
                )
              }}</small
            >
            <template v-if="view === 'paired' && pairedRows?.length">
              <small>{{ paragraphHint }}</small>
              <ActionMenu
                v-for="([original, translated], idx) in pairedRows"
                :key="analysis[result].id + '-' + idx"
                :label="t('双语段落', 'Bilingual paragraph')"
              >
                <template #trigger="{ show, open }"
                  ><div
                    class="parallel"
                    tabindex="0"
                    aria-haspopup="menu"
                    :aria-expanded="open"
                    :aria-label="
                      t(
                        `第 ${idx + 1} 段，按回车打开菜单`,
                        `Paragraph ${idx + 1}, press Enter for actions`,
                      )
                    "
                    @contextmenu.prevent.stop="show($event, true)"
                    @keydown.shift.f10.prevent.stop="show"
                    @keydown.context-menu.prevent.stop="show"
                    @keydown.enter.exact.prevent.stop="
                      !$event.repeat && !$event.isComposing && show($event)
                    "
                  >
                    <div
                      v-for="side in pairOrder"
                      :key="side"
                      v-bind="pairAttrs[side]"
                    >
                      <p>{{ side === "original" ? original : translated }}</p>
                    </div>
                  </div></template
                >
                <button
                  v-if="canRevise"
                  role="menuitem"
                  data-retranslate
                  :disabled="!!running || resuming"
                  @click="revise(idx)"
                >
                  <RotateCcw />{{
                    t(
                      "重译此段 · 相同片段同步更新",
                      "Retranslate this paragraph and identical fragments",
                    )
                  }}
                </button>
                <button role="menuitem" @click="copyAnalysis(original)">
                  <Copy />{{ t("复制原文", "Copy original") }}
                </button>
                <button role="menuitem" @click="copyAnalysis(translated)">
                  <Copy />{{ t("复制译文", "Copy translation") }}
                </button>
              </ActionMenu>
            </template>
            <div v-else-if="view === 'paired'" class="parallel">
              <template v-for="side in pairOrder" :key="side">
                <p
                  v-if="side === 'original'"
                  class="plain"
                  v-bind="pairAttrs[side]"
                >
                  {{ mail.body }}
                </p>
                <div v-else v-bind="pairAttrs[side]">
                  <article v-markdown="currentVersion?.body ?? ''"></article>
                </div>
              </template>
            </div>
            <div v-else>
              <p v-if="asText" class="plain">
                {{ currentVersion?.body ?? "" }}
              </p>
              <article v-else v-markdown="currentVersion?.body ?? ''"></article>
            </div>
          </MailFrame>
        </div>
      </div>
      <template v-else>
        <MailFrame
          :html="html"
          :pictures="images"
          :scale="readingSize"
          :title="mail.title || t('（无主题）', '(No subject)')"
        >
          <small v-if="html" role="status">{{
            t(
              "原始排版无法安全显示，已切换到纯文本。",
              "The layout could not be displayed safely. Showing plain text.",
            )
          }}</small>
          <div
            class="plain"
            :style="{ fontSize: (15 * readingSize) / 100 + 'px' }"
          >
            {{ mail.body }}
          </div>
        </MailFrame>
      </template>
      <div class="bar wrap attachments" v-if="!blocked && mail.files.length">
        <small
          ><Paperclip /> {{ mail.files.length }}
          {{ t("个附件", "attachments") }}</small
        ><AttachmentCard
          v-for="(file, index) in mail.files.slice(0, attachmentLimit)"
          :key="index"
          :name="file.name"
          :bytes="file.len"
          :blocked="file.blocked"
          @click="call('file', { ...key, index })"
        />
        <button
          v-if="mail.files.length > attachmentLimit"
          @click="attachmentLimit += 20"
        >
          {{ t("查看更多附件", "Show more attachments") }}
        </button>
      </div>
    </div>
  </section>
  <div v-else class="grow center">
    <button v-if="readFailed" @click="read">
      <RotateCcw />{{
        t("邮件读取失败，重新读取", "Message unavailable. Retry")
      }}
    </button>
    <small v-else>{{ t("读取邮件…", "Loading…") }}</small>
  </div>
</template>
<style scoped>
.reader .tools {
  gap: 4px;
}
.reader .tools button {
  min-height: var(--control-height);
  min-width: var(--control-height);
  padding: 5px 8px;
  border-radius: var(--radius-control);
  border: 1px solid transparent;
}
.reader .tools button:nth-child(2) {
  margin-right: 0;
}
.reader .tools button.read-state:not(:first-child) {
  margin-left: 9px;
  position: relative;
}
.reader .tools button.read-state:not(:first-child)::before {
  position: absolute;
  content: "";
  width: 1px;
  height: 17px;
  left: -8px;
  background: var(--line);
}
.reader .tools button[aria-expanded="true"] {
  background: var(--selected);
  color: var(--accent);
}
.reader .tools small {
  color: var(--dim);
  margin-right: 6px;
}
.reader .message {
  overscroll-behavior: contain;
  padding: 18px clamp(16px, 3.4cqi, 32px) 22px;
  gap: 12px;
}
.reader .message:focus-visible {
  outline-offset: -2px;
}
.message .subject-line {
  align-items: flex-start;
  gap: 3px;
}
.message .subject-line button {
  flex: none;
  width: var(--control-height);
  height: var(--control-height);
  color: var(--sub);
}
.message .subject-line button:hover {
  color: var(--accent);
}
.message h1 {
  min-width: 0;
  line-height: 1.3;
  font-weight: 670;
  font-size: clamp(20px, 3.3cqi, 26px);
  letter-spacing: -0.025em;
  overflow-wrap: anywhere;
  text-wrap: pretty;
  margin-top: 2px;
}
.message .identity-line {
  gap: 10px;
  flex-wrap: wrap;
}
.message .identity-line > .sender-row {
  flex: 1 1 305px;
  min-width: 0;
}
.message .priority-select {
  position: relative;
  gap: 0;
  background: var(--list);
  border: 1px solid var(--edge);
  border-radius: 20px;
  padding: 0;
  min-height: 32px;
  opacity: 1;
  cursor: pointer;
}
.message .priority-select > svg {
  position: absolute;
  right: 7px;
  width: 12px;
  height: 12px;
  pointer-events: none;
}
.message .priority-select .priority {
  left: 9px;
  pointer-events: none;
  position: absolute;
}
.message .priority-select:has(.priority) select {
  padding-left: 20px;
}
.message .priority-select select {
  font-size: var(--caption);
  color: var(--sub);
  padding: 0 22px 0 10px;
  min-height: 30px;
  width: auto;
  field-sizing: content;
  appearance: none;
  background: none;
}
.message .priority-select:hover,
.message .priority-select:focus-within {
  background: var(--hover);
  border-color: var(--outline);
}
.message .action-strip {
  padding: 0 0 10px;
  gap: 4px;
  border-bottom: 1px solid var(--line);
}
.message .action-strip > .quick {
  padding: 0;
  border: 0;
  margin-right: auto;
  gap: 2px;
}
.message .quick button {
  min-height: 32px;
  gap: 5px;
  border-radius: var(--radius-control);
  font-size: var(--caption);
}
.message .quick button:is([aria-expanded="true"], [aria-pressed="true"]) {
  background: var(--selected);
  color: var(--accent);
}
.message .quick button svg {
  width: 15px;
  height: 15px;
}
.message .safety-notice {
  font-size: var(--body-size);
  line-height: 1.55;
  gap: 8px;
}
.message .safety-notice .grow {
  min-width: 120px;
}
.message .translation-actions {
  gap: 0;
}
.message .translation-actions button:first-child {
  padding-right: 3px;
}
.message .translation-actions .language-picker {
  padding: 0 4px;
  min-width: 24px;
}
.message .versions {
  gap: 4px;
}
.message .versions select {
  margin-left: auto;
  max-width: min(260px, 100%);
  font-size: var(--caption);
}
.message iframe {
  border: 1px solid var(--edge);
  border-radius: var(--radius-panel);
  min-height: 300px;
}
.message > .plain {
  border: 0;
  padding: 4px 0 16px;
  line-height: 1.75;
}
.message .parallel[tabindex]:is(:focus-visible, [aria-expanded="true"]) {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
  border-radius: var(--radius-control);
}
.message .layout-notice {
  font-size: var(--body-size);
  color: var(--sub);
  padding-block: 4px;
}
.layout-notice .grow {
  min-width: 12em;
}
.layout-notice button {
  color: var(--accent);
  min-height: 32px;
}
.message .report-output.formatted,
.formatted .analysis-body {
  display: flex;
  flex-direction: column;
  flex: 1 0 auto;
  min-width: 0;
}
.formatted .analysis-body {
  gap: 8px;
}
.result-source,
.pair-key {
  display: flex;
  align-items: center;
  gap: 6px;
}
.result-source {
  flex-wrap: wrap;
  flex-basis: min-content;
  gap: 4px 12px;
}
.pair-key {
  white-space: nowrap;
  color: var(--text);
}
.pair-key > svg {
  color: var(--sub);
}
.pair-key svg {
  width: 14px;
  height: 14px;
}
.pair-key span {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.pair-key .translated,
.parallel [data-owl-translation] {
  color: color-mix(in srgb, var(--accent) 35%, var(--text));
}
.parallel > * {
  min-width: 0;
}
.parallel > :nth-child(2) {
  font-size: min(1em, max(13px, 0.95em));
}
@media (forced-colors: active), (prefers-contrast: more) {
  .pair-key .translated {
    color: var(--text);
  }
  .parallel [data-owl-translation] {
    color: var(--text);
    border-inline-start: 2px solid currentColor;
    padding-inline-start: 0.45em;
  }
}
.parallel > .plain {
  padding: 0;
  border: 0;
  font-size: inherit;
}
.parallel article :deep(> :first-child) {
  margin-top: 0;
}
.message .report-output .parallel:hover {
  background: var(--hover);
}
.message .report-output .parallel {
  line-height: 1.68;
}
.message .attachments > small {
  display: flex;
  align-items: center;
  gap: 5px;
  color: var(--sub);
}
.reader .tools small {
  font-variant-numeric: tabular-nums;
}
@container (width < 560px) {
  .message h1 {
    font-size: 20px;
  }
}

.reader {
  container-type: inline-size;
}
@container (width < 560px) {
  .tools > small {
    display: none;
  }
}
@container (width < 460px) {
  .tools button span {
    display: none;
  }
  .tools {
    gap: 2px;
    padding-inline: 6px;
  }
  .reader .tools button {
    min-width: 30px;
    padding-inline: 5px;
  }
}
@container (width < 380px) {
  .reader .message {
    padding: 12px;
    gap: 10px;
  }
  .reader .tools {
    gap: 1px;
    padding-inline: 4px;
  }
  .reader .tools button {
    min-width: 26px;
    padding-inline: 4px;
  }
  .message .quick button {
    gap: 3px;
    padding-inline: 5px;
  }
}
</style>
