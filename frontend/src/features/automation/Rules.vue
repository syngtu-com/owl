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
import { initial, call, msg } from "../../bridge";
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
  deny: msg("ui.common.deny"),
  ask: msg("ui.common.askEveryTime"),
  allow: msg("ui.common.allow"),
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
  if (!keys.length) return msg("ui.automation.selectAccounts");
  const active = mailboxes.value.filter((a) => keys.includes(a.key));
  if (active.length === keys.length) return mailboxLabel(active);
  return (
    active.length +
    msg("ui.automation.active") +
    (keys.length - active.length) +
    msg("ui.automation.paused")
  );
}
function warning(id: string) {
  const f = data.value?.feedback?.[id];
  if (!f || !data.value?.enabled.includes(id)) return "";
  if (f.missing.length)
    return msg("ui.automation.pausedRequires") + f.missing.join("、");
  if (f.model) return msg("ui.automation.pausedEnableAnApiKey");
  if (f.denied || f.ask)
    return [
      f.denied ? f.denied + msg("ui.automation.accountsRestricted") : "",
      f.ask ? f.ask + msg("ui.automation.accountsNeedApproval") : "",
    ]
      .filter(Boolean)
      .join(" · ");
  if (f.meeting === "local")
    return msg("ui.automation.localIcsOnlyTextAnalysisIsUnavailable");
  if (f.meeting === "body")
    return msg("ui.automation.textOnlyAttachmentAccessIsBlocked");
  if (f.meeting === "paused")
    return msg("ui.automation.pausedAllowAttachmentsOrEnableAModel");
  return f.confirm
    ? msg("ui.automation.reviewUnderPermissionsBeforeExecution")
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
  security: msg("ui.automation.checkSenderRulesPhishingLinksUnsafeDownloads"),
  image_safety: msg("ui.automation.readTextAndQrCodesLocallyIn"),
  confirm: msg("ui.automation.flagNewCustomerRepliesForReviewSending"),
  threat: msg("ui.automation.checkPhishingImpersonationAndUnusualPaymentsAt"),
  spam: msg("ui.automation.at90ConfidenceOrAboveMoveJunk"),
  quadrant: msg("ui.automation.preserveManualPrioritiesWhenClassifying"),
  extract: msg("ui.automation.reviewActionsOwnersAndDueDatesBefore"),
  invoice: msg("ui.automation.archiveALocalCopyOfPdfOfd"),
  meeting: msg("ui.automation.readIcsInvitationsLocallyWithoutACalendar"),
  client: msg("ui.automation.starMailFromMatchingCustomersAndSave"),
  translate: msg("ui.automation.generateChineseTranslationsAndSummaries"),
  daily: msg("ui.automation.scheduleDailyReports"),
  weekly: msg("ui.automation.summarizeThisWeek"),
  retry: msg("ui.automation.retryTransientFailures"),
}));
const names = computed(() => ({
  security: msg("ui.automation.mailSafety"),
  image_safety: msg("ui.automation.imagesAndQrCodes"),
  confirm: msg("ui.automation.reviewPendingDrafts"),
  threat: msg("ui.automation.aiProtection"),
  spam: msg("ui.automation.junkFilter"),
  quadrant: msg("ui.automation.priority"),
  extract: msg("ui.automation.extractTasks"),
  invoice: msg("ui.automation.fileInvoices"),
  meeting: msg("ui.automation.meetings"),
  client: msg("ui.automation.customerDrafts"),
  translate: msg("ui.automation.translateAndSummarize"),
  daily: msg("ui.automation.dailyReport"),
  weekly: msg("ui.common.weeklyReport"),
  retry: msg("ui.automation.retryFailures"),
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
  msg("ui.automation.everyDay"),
  msg("ui.automation.weekdays"),
  msg("ui.automation.weekends"),
]);
const patterns = ["1111111", "1111100", "0000011"];
const pattern = (days: boolean[]) =>
  patterns.indexOf(days.map(Number).join(""));
// 同一份分组同时驱动列表、计数和键盘顺序。执行顺序由宿主维护。
const groups = computed(() => {
  if (props.security)
    return [
      {
        id: "risk",
        title: msg("ui.automation.threatDetection"),
        items: checks,
      },
      {
        id: "junk",
        title: msg("ui.automation.junkMail"),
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
          v === "scheduled" ? "scheduled" : v === "policy" ? "policy" : "rules",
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
      ? msg("ui.automation.stoppedProcessingFurtherMailSeeActivityFor")
      : msg("ui.automation.seeActivityAndApprovalsForDetails");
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
          incoming: msg('ui.common.incoming'),
          scheduled: msg('ui.common.scheduledReports'),
          policy: msg('ui.common.policy'),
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
          ? msg("ui.automation.checkForThreatsBeforeFilteringJunk")
          : msg(
              "ui.automation.organizeMailAfterProtectionChecksChooseMailboxes",
            )
      }}</span>
      <span class="rule-progress" aria-hidden="true"
        ><i
          v-for="key in displayedRules"
          :key="key"
          :class="{ on: data.enabled.includes(key) }"
      /></span>
      <small
        >{{ msg("ui.automation.selected") }}{{ enabledCount }} /
        {{ displayedRules.length }}</small
      >
    </div>
    <div class="bar wrap" v-if="!props.security && tab === 'scheduled'">
      <CalendarClock /><b class="grow">{{
        msg("ui.automation.saveSeparateReportsForEachMailbox")
      }}</b
      ><small>{{ msg("ui.automation.localTime24HourClock") }}</small>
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
            ? msg("ui.automation.keepFlaggedMessagesRestrictExternalContentAnd")
            : msg("ui.automation.onlyForMailThatWasNotBlocked")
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
                  ? msg("ui.automation.local")
                  : id === "meeting"
                    ? msg("ui.automation.localAi")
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
                  }}{{ a.enabled ? "" : msg("ui.automation.paused2") }}</span
                >
              </button>
            </div>
            <small>{{
              data.scopes[id]?.length === 0
                ? msg("ui.automation.selectAMailboxOrRestoreAllEnabled")
                : msg("ui.automation.onlyEnabledAccountsAreProcessedChooseAll")
            }}</small>
          </section>
          <small v-if="id === 'image_safety' && !data.vision">{{
            msg("ui.automation.localImageScanningIsUnavailableOnThis")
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
              <ShieldCheck />{{ msg("ui.automation.adjustPermissions") }}
            </button>
          </div>
          <section
            v-if="expanded === id && data.levels && data.feedback?.[id]"
            class="stack grant"
          >
            <div class="bar">
              <b class="grow">{{
                msg("ui.automation.globalPermissions")
              }}</b><button @click="expanded = ''">
                <ChevronUp />{{ msg("ui.common.collapse") }}
              </button>
            </div>
            <small>{{
              msg("ui.automation.sharedWithOtherRulesAndTheAssistant")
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
              {{ msg("ui.automation.importantCustomers") }} ·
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
                :aria-label="msg('ui.automation.importantCustomers')"
                :placeholder="
                  msg(
                    'ui.automation.separateEmailAddressesWithCommasOrNewlines',
                  )
                "
              />
            </div>
          </details>
          <div class="bar wrap timing" v-if="id === 'daily' || id === 'weekly'">
            <label
              >{{ msg("ui.automation.repeat") }}
              <select
                :aria-label="names[id] + msg('ui.automation.repeat2')"
                :value="pattern(data[id].days)"
                @change="setDays(id, $event)"
              >
                <option v-for="(v, i) in presets" :value="i">{{ v }}</option>
                <option v-if="pattern(data[id].days) < 0" disabled value="-1">
                  {{
                    pattern(data[id].days) < 0
                      ? data[id].days
                          .map((on, i) =>
                            on ? msg("ui.automation.mtwtfss")[i] : "",
                          )
                          .filter(Boolean)
                          .join(" ")
                      : msg("ui.automation.customDays")
                  }}
                </option>
                <option value="-2">
                  {{ msg("ui.automation.customDays") }}
                </option>
              </select></label
            >
            <label
              >{{ msg("ui.automation.time")
              }}<input
                required
                :aria-label="names[id] + msg('ui.automation.time2')"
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
                {{ msg("ui.automation.mtwtfss")[n] }}
              </button>
              <button @click="custom = undefined">
                {{ msg("ui.common.cancel") }}</button><button
                class="primary"
                @click="finishDays"
              >
                {{ msg("ui.common.done") }}
              </button>
            </div>
          </div>
        </section></template
      >
    </div>
    <div v-if="!security && tab === 'scheduled'" class="banner">
      {{ msg("ui.automation.runsOnTheSelectedDaysWhileOwl") }}
    </div>
    <div v-else-if="tab === 'incoming'" class="banner protection-info">
      <Info /><span
        >{{ msg("ui.automation.aiRulesMaySendTheSenderSubject")
        }}<template
          v-if="
            security &&
            data.enabled.includes('spam') &&
            data.enabled.includes('threat')
          "
          >{{ msg("ui.automation.theTwoAiChecksMayMakeSeparate") }}</template
        ></span
      >
    </div>
    <div v-else class="banner">
      {{ msg("ui.automation.localSafetyChecksRunFirstModelRules") }}
    </div>
    <div v-if="security" class="bar wrap stage-actions">
      <button
        data-review-security
        :disabled="pending || dirty"
        @click="emit('review', 'review')"
      >
        <ShieldCheck />{{
          msg("ui.automation.reviewRisksAndRestrictedContent")
        }}
      </button>
      <button
        data-sender-rules
        :disabled="pending || dirty"
        @click="emit('review', 'trust')"
      >
        <Users />{{ msg("ui.automation.senderRules") }}
      </button>
    </div>
    <div class="bar wrap stage-link" v-if="tab === 'incoming'">
      <small class="grow">{{
        security
          ? msg("ui.automation.processingExistingMailAlsoRunsEnabledProtection")
          : viewLabel + msg("ui.automation.upTo50MessagesPerRunSecurity")
      }}</small>
      <button
        :data-rule-link="security ? 'rules' : 'safety'"
        :disabled="pending || dirty || running"
        @click="emit('navigate', security ? 'rules' : 'safety')"
      >
        {{
          security
            ? msg("ui.automation.openAutomation")
            : msg("ui.automation.configureProtection")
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
          ? msg("ui.automation.stopping")
          : running
            ? msg("ui.automation.stopProcessing")
            : msg("ui.automation.processExistingMail")
      }}</button
    ><small v-if="message" role="status">{{ message }}</small>
    <div v-if="dirty || !security" class="bar wrap rule-save">
      <StatusLabel as="small" class="grow" :tone="dirty ? 'star' : 'sub'">{{
        dirty
          ? msg("ui.common.unsavedChanges")
          : msg("ui.automation.settingsSaved")
      }}</StatusLabel>
      <button v-if="dirty" :disabled="pending" @click="load">
        <RotateCcw />{{ msg("ui.common.discardChanges") }}
      </button>
      <button
        data-save-rules
        class="primary"
        :disabled="pending || !dirty || !!custom || incomplete"
        @click="saveRules"
      >
        <Save />{{
          permissionsChanged
            ? msg("ui.automation.saveRulesAndGlobalPermissions")
            : msg("ui.common.saveSettings")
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
