<script setup lang="ts">
import { plainKey } from "../../shared/composables/keyboard";
import {
  enabledAccounts as mailboxes,
  allAccountsLabel,
  mailboxLabel,
  viewLabel,
} from "../../shared/composables/mailboxScope";
import SegmentGroup from "../../shared/ui/SegmentGroup.vue";
// 流程节点按 Rust 规则顺序显示，编辑作用域不改变授权。@author Andersen
import StatusLabel from "../../shared/ui/StatusLabel.vue";
import MailBadge from "../../shared/icons/MailBadge.vue";
import { ref, onMounted, computed, watch, nextTick } from "vue";
import {
  ShieldAlert,
  ArrowRight,
  Users,
  Workflow,
  Play,
  Square,
  ChevronUp,
  ShieldCheck,
  Paperclip,
  FilePenLine,
  Check,
  ChevronDown,
  Info,
  MailWarning,
  Grid2x2,
  ListChecks,
  Files,
  CalendarClock,
  Star,
  Languages,
  CalendarDays,
  Clock,
  RotateCcw,
  Save,
  RefreshCw,
} from "lucide-vue-next";
import { initial, t, call } from "../../bridge";
type Schedule = { minutes: number; days: boolean[] };
// 仅展示宿主按规则计算的全局和分邮箱结果，所有权限变更保留在本页草稿。
type Mode = "allow" | "ask" | "deny";
type Feedback = Record<
  string,
  {
    caps: [string, string][];
    missing: string[];
    ask: number;
    denied: number;
    model: boolean;
    meeting: string;
    confirm: boolean;
  }
>;
type Rules = {
  customers: string;
  vision: boolean;
  running: boolean;
  levels?: Record<string, Mode>;
  feedback?: Feedback;
  enabled: string[];
  scopes: Record<string, string[]>;
  daily: Schedule;
  weekly: Schedule;
};
const data = ref<Rules>();
const expanded = ref("");
const decisions = {
  deny: t("禁止", "Deny"),
  ask: t("每次询问", "Ask every time"),
  allow: t("允许", "Allow"),
};
let revision = 0;
// 仅发送本地标识和候选级别，预演不得写入或调用模型。
async function preview() {
  const current = data.value;
  if (!current?.levels || incomplete.value) return;
  const token = ++revision;
  const feedback = await call<Feedback>("config", {
    page: "rulePreview",
    levels: current.levels,
    scopes: current.scopes,
  });
  if (data.value === current && revision === token) current.feedback = feedback;
}
function choose(cap: string, mode: Mode) {
  if (!data.value?.levels || pending.value || data.value.levels[cap] === mode)
    return;
  data.value.levels[cap] = mode;
  return preview();
}
function scopeLabel(id: string) {
  const keys = data.value?.scopes[id];
  if (!keys) return allAccountsLabel(mailboxes.value.length);
  if (!keys.length) return t("请选择邮箱", "Select accounts");
  const active = mailboxes.value.filter((a) => keys.includes(a.key));
  if (active.length === keys.length) return mailboxLabel(active);
  return (
    active.length +
    t(" 生效 · ", " active · ") +
    (keys.length - active.length) +
    t(" 暂停", " paused")
  );
}
function warning(id: string) {
  const f = data.value?.feedback?.[id];
  if (!f || !data.value?.enabled.includes(id)) return "";
  if (f.missing.length)
    return t("已暂停 · 需", "Paused · Requires ") + f.missing.join("、");
  if (f.model)
    return t("已暂停 · 请启用 API Key", "Paused · Enable an API key");
  if (f.denied || f.ask)
    return [
      f.denied ? f.denied + t(" 个邮箱受权限限制", " accounts restricted") : "",
      f.ask ? f.ask + t(" 个邮箱执行前需审批", " accounts need approval") : "",
    ]
      .filter(Boolean)
      .join(" · ");
  if (f.meeting === "local")
    return t(
      "仅本机解析 ICS，正文分析未启用",
      "Local ICS only. Text analysis is unavailable.",
    );
  if (f.meeting === "body")
    return t(
      "仅分析无 ICS 的正文，附件读取未授权",
      "Text only. Attachment access is blocked.",
    );
  if (f.meeting === "paused")
    return t(
      "已暂停 · 请授权读取附件或启用模型",
      "Paused · Allow attachments or enable a model",
    );
  return f.confirm
    ? t(
        "执行前需确认 · 在「权限管理」中审批",
        "Review under Permissions before execution",
      )
    : "";
}
const props = defineProps<{
  security?: boolean;
  scheduled?: boolean;
  jump?: { tab: string };
}>();
// 设置搜索只切换本页标签，不重读策略或丢弃已编辑的规则与权限。
function isTab(value?: string): value is "incoming" | "scheduled" | "policy" {
  return value === "incoming" || value === "scheduled" || value === "policy";
}
const tab = ref(
  !props.security && isTab(props.jump?.tab)
    ? props.jump.tab
    : props.scheduled
      ? "scheduled"
      : "incoming",
);
const icons = {
  security: ShieldCheck,
  image_safety: Paperclip,
  confirm: FilePenLine,
  threat: ShieldAlert,
  spam: MailWarning,
  quadrant: Grid2x2,
  extract: ListChecks,
  invoice: Files,
  meeting: CalendarClock,
  client: Star,
  translate: Languages,
  daily: Clock,
  weekly: CalendarDays,
  retry: RefreshCw,
};
const descriptions = computed(() => ({
  security: t(
    "检查发件人名单、钓鱼链接、危险下载和远程图片。",
    "Check sender rules, phishing links, unsafe downloads and remote images locally.",
  ),
  image_safety: t(
    "本机识别图片附件中的文字和二维码。最多 4 张，每张 5 MB，不上传图片或识别内容。",
    "Read text and QR codes locally in up to four attachments, 5 MB each. Images and results stay on this device.",
  ),
  confirm: t(
    "在草稿箱标记重要客户的新回复，发送前仍需手动核对。",
    "Flag new customer replies for review. Sending always requires confirmation.",
  ),
  threat: t(
    "分析钓鱼、身份冒充和异常付款。模型置信度达到 85% 时暂停后续规则，保留原信。",
    "Check phishing, impersonation and unusual payments. At 85% confidence, pause later rules and retain the original.",
  ),
  spam: t(
    "AI 判定为垃圾邮件且置信度达到 90% 时移入本机垃圾箱，跳过后续整理。同步到服务商需另行授权。",
    "At 90% confidence or above, move junk to the local Junk folder and skip organizing. Server changes require separate permission.",
  ),
  quadrant: t(
    "按重要性和紧急性分类，保留手动设置的象限。",
    "Preserve manual priorities when classifying.",
  ),
  extract: t(
    "提取行动、负责人和截止时间，放入待办的「待确认」。",
    "Review actions, owners and due dates before accepting.",
  ),
  invoice: t(
    "识别 PDF、OFD、XML 发票附件，在归档中保存副本并保留原信。",
    "Archive a local copy of PDF, OFD and XML invoices and keep the original message.",
  ),
  meeting: t(
    "本机解析 ICS 邀请。没有日历附件时由 AI 提取时间，创建到期提醒。",
    "Read ICS invitations locally. Without a calendar attachment, use AI to find the meeting time and set a reminder.",
  ),
  client: t(
    "匹配客户邮箱后添加星标，回复保存在草稿箱，由你核对发送。",
    "Star mail from matching customers and save replies in Drafts for your review.",
  ),
  translate: t(
    "为英文邮件生成中文译文和摘要。",
    "Generate Chinese translations and summaries.",
  ),
  daily: t(
    "汇总昨天仍在收件箱、未关联本机回复的星标、重要象限或重要客户来信。",
    "Schedule daily reports.",
  ),
  weekly: t(
    "整理本周一至生成时的收件和已发送邮件，汇总进展、风险和后续计划。",
    "Summarize this week.",
  ),
  retry: t("在临时故障后自动重试。", "Retry transient failures."),
}));
const names = computed(() => ({
  security: t("邮件安全检测", "Mail safety"),
  image_safety: t("图片与二维码检测", "Images and QR codes"),
  confirm: t("集中核对待发送草稿", "Review pending drafts"),
  threat: t("AI 增强防护", "AI protection"),
  spam: t("垃圾邮件过滤", "Junk filter"),
  quadrant: t("四象限分类", "Priority"),
  extract: t("自动提取待办", "Extract tasks"),
  invoice: t("发票附件归档", "File invoices"),
  meeting: t("会议提醒", "Meetings"),
  client: t("重要客户回复草稿", "Customer drafts"),
  translate: t("翻译与总结", "Translate and summarize"),
  daily: t("昨日重要邮件汇总", "Daily report"),
  weekly: t("本周工作报告", "Weekly report"),
  retry: t("失败重试", "Retry failures"),
}));
const message = ref(""),
  customers = ref(""),
  pending = ref(false),
  running = ref(false),
  stopping = ref(false);
// 防护页依次展示拦截与垃圾分类。两组复用原有标识、开关和邮箱范围。
type RuleKey = keyof typeof icons;
const checks = ["security", "image_safety", "threat"] as const;
const protection: readonly string[] = [...checks, "spam"],
  policy = ["confirm", "retry"];
const presets = computed(() => [
  t("每天", "Every day"),
  t("工作日", "Weekdays"),
  t("周末", "Weekends"),
]);
const patterns = ["1111111", "1111100", "0000011"];
const pattern = (days: boolean[]) =>
  patterns.indexOf(days.map(Number).join(""));
// 同一份分组同时驱动列表、计数和键盘顺序。执行顺序由宿主维护。
const groups = computed(() => {
  if (props.security)
    return [
      { id: "risk", title: t("风险检测", "Threat detection"), items: checks },
      {
        id: "junk",
        title: t("垃圾邮件", "Junk mail"),
        items: ["spam"] as const,
      },
    ];
  const items = (Object.keys(names.value) as RuleKey[]).filter((id) => {
    if (protection.includes(id)) return false;
    if (policy.includes(id)) return tab.value === "policy";
    return (
      tab.value ===
      (id === "daily" || id === "weekly" ? "scheduled" : "incoming")
    );
  });
  return [{ id: tab.value, title: "", items }];
});
const displayedRules = computed(() =>
  groups.value.flatMap((group) => [...group.items]),
);
const enabledCount = computed(
  () =>
    displayedRules.value.filter((id) => data.value?.enabled.includes(id))
      .length,
);
const emit = defineEmits<{
  review: [target: "review" | "trust"];
  navigate: [page: "rules" | "safety"];
  dirty: [boolean];
  help: [{ topic: string }];
}>();
watch(
  tab,
  (v) => {
    if (!props.security)
      emit("help", {
        topic:
          v === "scheduled"
            ? "定时报告"
            : v === "policy"
              ? "执行策略"
              : "邮件自动化",
      });
  },
  { immediate: true },
);
const original = ref<Rules>(),
  custom = ref<{ id: "weekly" | "daily"; days: boolean[] }>();
function selectTab(id: string) {
  if (props.security || !isTab(id)) return;
  tab.value = id;
  custom.value = undefined;
}
watch(
  () => props.jump,
  (next) => {
    if (next) selectTab(next.tab);
  },
  { deep: true },
);
// 只比较允许编辑的设置，运行状态和缺失权限来自宿主。
function snapshot(v: Rules, list = v.customers ?? "") {
  return {
    customers: list.trim(),
    daily: v.daily,
    weekly: v.weekly,
    enabled: [...v.enabled].sort(),
    scopes: Object.fromEntries(
      Object.keys(v.scopes)
        .sort()
        .map((k) => [k, [...v.scopes[k]].sort()]),
    ),
    levels: v.levels,
  };
}
const dirty = computed(
  () =>
    !!data.value &&
    !!original.value &&
    JSON.stringify(snapshot(data.value, customers.value)) !==
      JSON.stringify(snapshot(original.value)),
);
const incomplete = computed(() =>
  Object.entries(data.value?.scopes ?? {}).some(
    ([id, keys]) =>
      !keys.length && protection.includes(id) === !!props.security,
  ),
);
const permissionsChanged = computed(
  () =>
    JSON.stringify(data.value?.levels) !==
    JSON.stringify(original.value?.levels),
);
const scopeOpen = ref("");
watch(tab, () => {
  scopeOpen.value = "";
  expanded.value = "";
});
watch(dirty, (v) => emit("dirty", v), { flush: "sync" });
function setDays(id: "weekly" | "daily", e: Event) {
  const el = e.target as HTMLSelectElement;
  if (!data.value) return;
  const days = patterns[Number(el.value)];
  if (!days) {
    el.value = String(pattern(data.value[id].days));
    custom.value = { id, days: [...data.value[id].days] };
  } else {
    custom.value = undefined;
    data.value[id].days = days.split("").map((v) => v === "1");
  }
}
function finishDays() {
  if (custom.value && data.value && custom.value.days.some(Boolean))
    data.value[custom.value.id].days = custom.value.days;
  custom.value = undefined;
}
async function load() {
  const result = await call<Rules>("config", { page: "rules" });
  expanded.value = "";
  scopeOpen.value = "";
  original.value = structuredClone(result);
  customers.value = result.customers ?? "";
  data.value = result;
  running.value = !!result.running;
  custom.value = undefined;
}
async function saveRules() {
  if (
    !data.value ||
    !original.value ||
    !dirty.value ||
    incomplete.value ||
    pending.value
  )
    return;
  pending.value = true;
  try {
    await call("settings", {
      action: "saveRules",
      security: !!props.security,
      before: snapshot(original.value),
      value: snapshot(data.value, customers.value),
    });
    await load();
  } finally {
    pending.value = false;
  }
}
// 防护规则与自动化共用编辑草稿。保存时由宿主复核范围和权限并确认风险。
function toggleRule(id: string) {
  const v = data.value;
  if (!v || pending.value) return;
  v.enabled = v.enabled.includes(id)
    ? v.enabled.filter((k) => k !== id)
    : [...v.enabled, id];
}
async function scope(id: string, key?: string) {
  const v = data.value;
  if (!v || pending.value) return;
  if (key === undefined) delete v.scopes[id];
  else {
    const keys = new Set(v.scopes[id] ?? []);
    if (keys.has(key)) keys.delete(key);
    else keys.add(key);
    v.scopes[id] = [...keys];
  }
  if (incomplete.value) {
    revision++;
    return;
  }
  await preview();
}
async function scopeKeys(e: KeyboardEvent, id: string) {
  if (!plainKey(e)) return;
  if (!["Escape", "ArrowDown", "ArrowUp", "Home", "End"].includes(e.key))
    return;
  const row = e.currentTarget as HTMLElement;
  if (e.key === "Escape" && scopeOpen.value !== id) return;
  if (
    e.key !== "Escape" &&
    !(e.target as Element).closest(".rule-scope, .scope-list")
  )
    return;
  e.stopPropagation();
  e.preventDefault();
  if (e.key === "Escape") {
    scopeOpen.value = "";
    row.querySelector<HTMLButtonElement>(".rule-scope")?.focus();
    return;
  }
  scopeOpen.value = id;
  await nextTick();
  const items = Array.from(
    row.querySelectorAll<HTMLButtonElement>(".scope-list button:enabled"),
  );
  const index = items.indexOf(e.target as HTMLButtonElement);
  const pos =
    e.key === "Home"
      ? 0
      : e.key === "End"
        ? items.length - 1
        : e.key === "ArrowDown"
          ? (index + 1) % items.length
          : (index <= 0 ? items.length : index) - 1;
  items[pos]?.focus();
}
function clock(n: number) {
  return [Math.floor(n / 60), n % 60]
    .map((v) => String(v).padStart(2, "0"))
    .join(":");
}
function time(id: "daily" | "weekly", v: string) {
  if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(v) || !data.value) return;
  const [h, m] = v.split(":").map(Number);
  data.value[id].minutes = h * 60 + m;
}
async function run() {
  if (running.value) {
    // 先禁用重复停止，避免任务恰好结束时晚到的回执将操作锁死。
    if (stopping.value) return;
    stopping.value = true;
    try {
      await call("cancelAutomation");
    } catch (e) {
      stopping.value = false;
      throw e;
    }
    return;
  }
  running.value = true;
  message.value = "";
  try {
    await call("automation");
    message.value = stopping.value
      ? t(
          "已停止后续处理，详情见活动记录。",
          "Stopped processing further mail. See Activity for details.",
        )
      : t(
          "已处理，详情见活动记录和待审批。",
          "See activity and approvals for details.",
        );
  } finally {
    running.value = false;
    stopping.value = false;
  }
}
onMounted(load);
</script>
<template>
  <template v-if="data">
    <SegmentGroup class="bar subnav" v-if="!props.security">
      <button
        v-for="(name, k) in {
          incoming: t('新邮件处理', 'Incoming'),
          scheduled: t('定时报告', 'Scheduled reports'),
          policy: t('执行策略', 'Policy'),
        }"
        :class="{ active: tab === k }"
        :aria-pressed="tab === k"
        @click="selectTab(k)"
      >
        {{ name }}
      </button>
    </SegmentGroup>
    <div class="bar wrap rule-count" v-if="tab === 'incoming'">
      <ShieldCheck v-if="security" /><Workflow v-else />
      <span class="grow">{{
        security
          ? t(
              "先检测风险，再过滤垃圾邮件",
              "Check for threats before filtering junk",
            )
          : t(
              "仅整理通过防护的收件，可逐条选择邮箱",
              "Organize mail after protection checks · Choose mailboxes per rule",
            )
      }}</span>
      <span class="rule-progress" aria-hidden="true"
        ><i
          v-for="key in displayedRules"
          :key="key"
          :class="{ on: data.enabled.includes(key) }"
      /></span>
      <small
        >{{ t("已选择 ", "Selected ") }}{{ enabledCount }} /
        {{ displayedRules.length }}</small
      >
    </div>
    <div class="bar wrap" v-if="!props.security && tab === 'scheduled'">
      <CalendarClock /><b class="grow">{{
        t(
          "按邮箱分别生成并保存到智能报告",
          "Save separate reports for each mailbox",
        )
      }}</b
      ><small>{{
        t("本地时间 · 24 小时制", "Local time · 24-hour clock")
      }}</small>
    </div>
    <div
      class="panel rows rules-group"
      v-for="group in groups"
      :key="group.id"
      :data-stage="group.id"
      role="group"
      :aria-label="group.title || undefined"
    >
      <header v-if="group.title" class="bar wrap stage-title">
        <strong>{{ group.title }}</strong>
        <small class="grow">{{
          group.id === "risk"
            ? t(
                "拦截时保留原信，限制外部内容并停止后续处理",
                "Keep flagged messages, restrict external content and stop processing",
              )
            : t("仅对未拦截的收件执行", "Only for mail that was not blocked")
        }}</small>
      </header>
      <template v-for="id in group.items" :key="id">
        <section
          class="rule-line"
          :data-rule="id"
          :class="{
            'is-enabled': data.enabled.includes(id),
            'is-expanded': scopeOpen === id || expanded === id,
          }"
          @keydown="scopeKeys($event, id)"
        >
          <div class="bar">
            <i :class="{ enabled: data.enabled.includes(id) }"
              ><component :is="icons[id]"
            /></i>
            <div class="grow">
              <b>{{ names[id] }}</b>
              <span class="mode-badge" v-if="!policy.includes(id)">{{
                ["security", "image_safety", "invoice"].includes(id)
                  ? t("本机", "Local")
                  : id === "meeting"
                    ? t("本机 + AI", "Local + AI")
                    : "AI"
              }}</span><small :id="'rule-description-' + id">{{
                descriptions[id]
              }}</small>
            </div>
            <button
              v-if="!policy.includes(id)"
              class="rule-scope"
              :aria-expanded="scopeOpen === id"
              :title="scopeLabel(id)"
              :aria-label="names[id] + ' · ' + scopeLabel(id)"
              :class="{ specified: !!data.scopes[id] }"
              :disabled="pending"
              @click="
                scopeOpen = scopeOpen === id ? '' : id;
                expanded = '';
              "
            >
              <span class="ellipsis">{{ scopeLabel(id) }}</span>
              <ChevronUp v-if="scopeOpen === id" /><ChevronDown v-else />
            </button>
            <input
              :aria-label="names[id]"
              :aria-describedby="'rule-description-' + id"
              type="checkbox"
              role="switch"
              :checked="data.enabled.includes(id)"
              :disabled="
                pending ||
                (id === 'image_safety' &&
                  !data.vision &&
                  !data.enabled.includes(id)) ||
                (id === 'client' &&
                  !customers.trim() &&
                  !data.enabled.includes(id))
              "
              @change="toggleRule(id)"
            />
          </div>
          <section class="scope-list" v-if="scopeOpen === id">
            <div class="bar wrap">
              <button
                :class="!data.scopes[id] ? 'primary' : 'outline'"
                :disabled="pending"
                :aria-pressed="!data.scopes[id]"
                @click="scope(id)"
              >
                {{ allAccountsLabel(mailboxes.length) }}
              </button>
              <button
                v-for="a in initial?.accounts.filter(
                  (a) => a.enabled || data?.scopes[id]?.includes(a.key),
                )"
                :key="a.key"
                :data-scope-account="a.key"
                :title="a.email"
                :aria-pressed="!!data.scopes[id]?.includes(a.key)"
                :disabled="pending"
                :class="
                  data.scopes[id]?.includes(a.key) ? 'primary' : 'outline'
                "
                @click="scope(id, a.key)"
              >
                <Check v-if="data.scopes[id]?.includes(a.key)" /><MailBadge
                  :account="a"
                />
                <span class="ellipsis"
                  >{{ a.email
                  }}{{ a.enabled ? "" : t(" · 暂停", " · Paused") }}</span
                >
              </button>
            </div>
            <small>{{
              data.scopes[id]?.length === 0
                ? t(
                    "请选择邮箱，或恢复为「全部邮箱」。",
                    "Select a mailbox or restore all enabled accounts.",
                  )
                : t(
                    "仅对启用的邮箱生效。可单选或多选，只有「全部邮箱」会自动包含新增邮箱。",
                    "Only enabled accounts are processed. Choose All accounts to include future additions.",
                  )
            }}</small>
          </section>
          <small v-if="id === 'image_safety' && !data.vision">{{
            t(
              "此设备暂不支持本机图片识别",
              "Local image scanning is unavailable on this device",
            )
          }}</small>
          <div v-if="warning(id)" class="bar wrap grant-warning">
            <StatusLabel as="small" tone="star" class="rule-alert"
              ><ShieldAlert aria-hidden="true" />{{ warning(id) }}</StatusLabel
            >
            <button
              v-if="data.feedback?.[id]?.missing.length && expanded !== id"
              :data-rule-permission="id"
              @click="
                expanded = id;
                scopeOpen = '';
              "
              :disabled="pending"
            >
              <ShieldCheck />{{ t("调整权限", "Adjust permissions") }}
            </button>
          </div>
          <section
            v-if="expanded === id && data.levels && data.feedback?.[id]"
            class="stack grant"
          >
            <div class="bar">
              <b class="grow">{{
                t("全局权限", "Global permissions")
              }}</b><button @click="expanded = ''">
                <ChevronUp />{{ t("收起", "Collapse") }}
              </button>
            </div>
            <small>{{
              t(
                "与其他规则和助手共用，保存后一起生效。邮箱和来源的限制仍然有效。",
                "Shared with other rules and the assistant. Changes apply on save. Account and source restrictions still apply.",
              )
            }}</small>
            <div
              v-for="[cap, label] in data.feedback[id].caps"
              :key="cap"
              class="bar wrap"
              :data-rule-cap="cap"
            >
              <span class="grow">{{ label }}</span>
              <button
                v-for="(caption, mode) in decisions"
                :key="mode"
                :disabled="pending"
                :aria-pressed="data.levels[cap] === mode"
                :data-mode="mode"
                :class="{ active: data.levels[cap] === mode }"
                @click="choose(cap, mode)"
              >
                {{ caption }}
              </button>
            </div>
          </section>
          <details
            v-if="
              id === 'client' ||
              (id === 'daily' && data.enabled.includes('daily'))
            "
            class="customers"
          >
            <summary>
              {{ t("重要客户名单", "Important customers") }} ·
              {{
                (customers || "").split(/[,，;；\s]+/).filter(Boolean).length
              }}
            </summary>
            <div class="bar wrap">
              <textarea
                rows="2"
                maxlength="4096"
                class="grow"
                v-model="customers"
                :aria-label="t('重要客户名单', 'Important customers')"
                :placeholder="
                  t(
                    '填写完整邮箱地址，用逗号或换行分隔',
                    'Separate email addresses with commas or newlines',
                  )
                "
              />
            </div>
          </details>
          <div class="bar wrap timing" v-if="id === 'daily' || id === 'weekly'">
            <label
              >{{ t("重复", "Repeat") }}
              <select
                :aria-label="names[id] + t('重复周期', ' repeat')"
                :value="pattern(data[id].days)"
                @change="setDays(id, $event)"
              >
                <option v-for="(v, i) in presets" :value="i">{{ v }}</option>
                <option v-if="pattern(data[id].days) < 0" disabled value="-1">
                  {{
                    pattern(data[id].days) < 0
                      ? data[id].days
                          .map((on, i) =>
                            on ? t("一二三四五六日", "MTWTFSS")[i] : "",
                          )
                          .filter(Boolean)
                          .join(" ")
                      : t("自定义星期", "Custom days")
                  }}
                </option>
                <option value="-2">{{ t("自定义星期", "Custom days") }}</option>
              </select></label
            >
            <label
              >{{ t("执行时间", "Time")
              }}<input
                required
                :aria-label="names[id] + t('执行时间', ' time')"
                :disabled="pending"
                data-time
                type="text"
                placeholder="HH:mm"
                maxlength="5"
                pattern="([01][0-9]|2[0-3]):[0-5][0-9]"
                :value="clock(data[id].minutes)"
                @change="time(id, ($event.target as HTMLInputElement).value)"
                @blur="
                  ($event.target as HTMLInputElement).value = clock(
                    data[id].minutes,
                  )
                "
            /></label>
            <div v-if="custom?.id === id" class="bar wrap weekdays">
              <button
                v-for="(day, n) in custom.days"
                :class="{ active: day }"
                :aria-pressed="day"
                :disabled="day && custom.days.filter(Boolean).length === 1"
                @click="custom.days[n] = !day"
              >
                {{ t("一二三四五六日", "MTWTFSS")[n] }}
              </button>
              <button @click="custom = undefined">
                {{ t("取消", "Cancel") }}</button><button
                class="primary"
                @click="finishDays"
              >
                {{ t("完成", "Done") }}
              </button>
            </div>
          </div>
        </section></template
      >
    </div>
    <div v-if="!security && tab === 'scheduled'" class="banner">
      {{
        t(
          "重复周期只影响执行日期。Owl 运行时可补做当天任务。每份向模型提供最近 50 封以内的时间、联系人、主题及正文片段，合计不超过 3,000 字。无匹配项时不生成。",
          "Runs on the selected days while Owl is open. Each report uses up to 50 matching messages and 3,000 characters. Empty periods are skipped.",
        )
      }}
    </div>
    <div v-else-if="tab === 'incoming'" class="banner protection-info">
      <Info /><span
        >{{
          t(
            "AI 规则会向当前模型发送发件地址、主题和前 3,000 字正文，部分规则附带时间，可能产生费用。附件仅在本机处理。",
            "AI rules may send the sender, subject, first 3,000 body characters and sometimes the date to the active model. Charges may apply. Attachments stay local.",
          )
        }}<template
          v-if="
            security &&
            data.enabled.includes('spam') &&
            data.enabled.includes('threat')
          "
          >{{
            t(
              " 同一封邮件可能分别调用两次模型。",
              " The two AI checks may make separate requests for the same message.",
            )
          }}</template
        ></span
      >
    </div>
    <div v-else class="banner">
      {{
        t(
          "本机安全检查优先执行。启用模型规则可能产生费用，仍需通过权限检查。",
          "Local safety checks run first. Model rules require permission and may incur charges.",
        )
      }}
    </div>
    <div v-if="security" class="bar wrap stage-actions">
      <button
        data-review-security
        :disabled="pending || dirty"
        @click="emit('review', 'review')"
      >
        <ShieldCheck />{{
          t("查看风险与受限内容", "Review risks and restricted content")
        }}
      </button>
      <button
        data-sender-rules
        :disabled="pending || dirty"
        @click="emit('review', 'trust')"
      >
        <Users />{{ t("发件人名单", "Sender rules") }}
      </button>
    </div>
    <div class="bar wrap stage-link" v-if="tab === 'incoming'">
      <small class="grow">{{
        security
          ? t(
              "处理已有收件时也会应用已启用的防护和整理规则。",
              "Processing existing mail also runs enabled protection and organization rules.",
            )
          : viewLabel +
            t(
              " · 每次最多处理 50 封收件。先执行安全防护，仍遵守各条规则的邮箱范围。",
              " · Up to 50 messages per run. Security checks run first and each rule’s scope still applies.",
            )
      }}</small>
      <button
        :data-rule-link="security ? 'rules' : 'safety'"
        :disabled="pending || dirty || running"
        @click="emit('navigate', security ? 'rules' : 'safety')"
      >
        {{
          security
            ? t("前往邮件自动化", "Open automation")
            : t("配置安全防护", "Configure protection")
        }}
        <ArrowRight />
      </button>
    </div>
    <button
      v-if="!security && tab === 'incoming'"
      :disabled="stopping || pending || (dirty && !running)"
      class="outline"
      @click="run"
    >
      <Square v-if="running" /><Play v-else />
      {{
        stopping
          ? t("正在停止", "Stopping")
          : running
            ? t("停止处理", "Stop processing")
            : t("处理已有邮件", "Process existing mail")
      }}</button
    ><small v-if="message" role="status">{{ message }}</small>
    <div v-if="dirty || !security" class="bar wrap rule-save">
      <StatusLabel as="small" class="grow" :tone="dirty ? 'star' : 'sub'">{{
        dirty
          ? t("有未保存的更改", "Unsaved changes")
          : t("设置已保存", "Settings saved")
      }}</StatusLabel>
      <button v-if="dirty" :disabled="pending" @click="load">
        <RotateCcw />{{ t("撤销更改", "Discard changes") }}
      </button>
      <button
        data-save-rules
        class="primary"
        :disabled="pending || !dirty || !!custom || incomplete"
        @click="saveRules"
      >
        <Save />{{
          permissionsChanged
            ? t("保存规则与全局权限", "Save rules and global permissions")
            : t("保存设置", "Save settings")
        }}
      </button>
    </div>
  </template>
</template>
<style scoped>
.stage-title {
  padding: var(--space-md) 0;
  gap: var(--space-sm);
}
.stage-title small,
.stage-link small {
  color: var(--sub);
  line-height: 1.55;
  flex: 1 1 230px;
}
.stage-link button {
  color: var(--accent);
}
.stage-actions {
  gap: var(--space-md);
}

.rule-count {
  color: var(--sub);
  min-height: 18px;
}
.protection-info {
  display: flex;
  align-items: flex-start;
  gap: 7px;
  color: var(--sub);
  line-height: 18px;
}
.protection-info svg {
  color: var(--accent);
  width: 15px;
  height: 15px;
  margin-top: 1px;
  flex: none;
}
.rule-line .bar > i {
  flex: none;
  color: var(--sub);
}
.rule-line .bar > i.enabled {
  color: var(--text);
  background: var(--active, var(--wash));
}
.rule-line .grow b {
  font-size: 14px;
  font-weight: 500;
}
.rule-line .grow small {
  display: block;
  font-size: 12px;
  line-height: 17px;
}
.rule-line .grow .mode-badge {
  margin-left: 7px;
}
.rule-line > .bar:first-child {
  min-height: 42px;
}
.scope-list {
  padding: 10px 0 2px 42px;
}
.scope-list button {
  max-width: min(100%, 300px);
}
.scope-list small {
  display: block;
  margin-top: 7px;
}
.rule-scope.specified {
  color: var(--accent);
}
@container (max-width:580px) {
  .rule-line > .bar:first-child {
    display: grid;
    grid-template-columns: 32px minmax(0, 1fr) auto;
  }
  .rule-scope {
    grid-column: 2;
    grid-row: 2;
    justify-self: start;
  }
  .rule-line > .bar:first-child > input {
    grid-column: 3;
    grid-row: 1;
  }
}
.rule-scope {
  max-width: min(100%, 180px);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.grant-warning,
.grant {
  margin-left: 42px;
}
.rule-alert {
  display: inline-flex;
  gap: 5px;
  align-items: flex-start;
  line-height: 18px;
  overflow-wrap: anywhere;
}
.rule-alert svg {
  flex: none;
  margin-top: 2px;
  width: 14px;
  height: 14px;
}
.grant {
  padding: 10px 0;
  gap: 6px;
}
.rule-line .links small {
  max-width: 240px;
  white-space: normal;
  padding: 6px 10px;
}
.timing {
  margin: 10px 0 4px 42px;
  gap: 20px;
}
.timing select {
  width: 146px;
}
.timing input[data-time] {
  width: 88px;
  font-variant-numeric: tabular-nums;
}
.timing label {
  color: var(--sub);
}
.timing input,
.timing select {
  color: var(--pageInk);
}
.weekdays {
  width: 100%;
}
.rule-save {
  position: sticky;
  bottom: 0;
  border-top: 1px solid var(--line);
  padding: 10px 0;
  background: var(--page);
  z-index: 2;
}

.mode-badge {
  padding: 2px 5px;
  color: var(--sub);
  background: var(--wash);
  font-size: 11px;
  border-radius: 4px;
}
.customers {
  margin-left: 42px;
}
.customers textarea {
  resize: vertical;
  min-height: 54px;
}

.rule-count > svg {
  color: var(--accent);
}
.rule-count > small {
  font-variant-numeric: tabular-nums;
}
.rule-progress {
  display: flex;
  gap: 3px;
  align-items: center;
}
.rule-progress i {
  display: block;
  width: 12px;
  height: 6px;
  border-radius: 3px;
  background: var(--outline);
}
.rule-progress i.on {
  background: var(--accent);
}
.rules-group .rule-line {
  padding: 14px 0;
}
.rule-line > .bar:first-child > i {
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  border-radius: 9px;
  background: var(--field);
  font-style: normal;
}
.rule-line > .bar:first-child > i.enabled {
  background: var(--selected);
  color: var(--accent);
}
.rule-line .grow small {
  margin-top: 4px;
  line-height: 1.5;
}
.rule-line .grow b {
  line-height: 1.5;
}
.rule-line .mode-badge {
  display: inline-flex;
  align-items: center;
  vertical-align: 1px;
  font-weight: 500;
  line-height: 16px;
}
.rule-line.is-enabled .mode-badge {
  color: var(--accent);
  background: var(--selected);
}
.rule-line .rule-scope {
  gap: 6px;
  border-radius: 8px;
}
.rule-scope[aria-expanded="true"] {
  background: var(--selected);
  color: var(--accent);
}
.rule-line :is(.scope-list, .grant, .timing) {
  margin: 12px 0 0 44px;
  padding: 12px;
  border-radius: 8px;
  background: var(--page);
}
.rule-line .grant-warning {
  margin-top: 8px;
}
.rule-line .grant [data-rule-cap] {
  padding-top: 8px;
  border-top: 1px solid var(--edge);
}
.rule-line .timing {
  gap: 10px 18px;
}
.rule-line .timing label {
  max-width: 100%;
  flex-wrap: wrap;
}
.rule-line .timing select {
  max-width: 100%;
}
@container (max-width:580px) {
  .rule-line :is(.scope-list, .grant, .timing, .customers, .grant-warning) {
    margin-left: 0;
  }
  .rule-count .grow {
    flex-basis: calc(100% - 30px);
  }
  .rule-line > .bar:first-child > i {
    width: 32px;
    height: 32px;
  }
  .rule-scope {
    max-width: 100%;
  }
}
</style>
