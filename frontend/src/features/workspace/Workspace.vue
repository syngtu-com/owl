<script setup lang="ts">
import {
  visibleAccounts as accounts,
  viewLabel,
  viewKeys as scope,
  mailboxLabel,
} from "../../shared/composables/mailboxScope";
import SegmentGroup from "../../shared/ui/SegmentGroup.vue";
// 报告库、一次性生成和原信回跳。状态只在当前工作区保留。@author Andersen
import {
  ref,
  shallowRef,
  watch,
  computed,
  nextTick,
  onBeforeUnmount,
} from "vue";
import {
  Copy,
  Trash2,
  RefreshCw,
  ChevronLeft,
  ChevronRight,
  Settings,
  ShieldCheck,
  Sparkles,
  Clock,
  FileText,
  Info,
  Mail,
  Check,
} from "lucide-vue-next";
import { focusRow } from "./rowFocus";
import StatusLabel from "../../shared/ui/StatusLabel.vue";
import MailBadge from "../../shared/icons/MailBadge.vue";
import { call, t, pulse, initial, warn, type Row } from "../../bridge";
import { vMarkdown } from "../../render/index";

const props = defineProps<{ query: string; hidden: boolean }>();
const emit = defineEmits<{
  settings: [string, string?];
  source: [Row];
  "clear-search": [];
}>();
// 报告编号代表一个已保存版本，来源仍由宿主按邮箱校验。
type Report = {
  owner: string;
  id: string;
  time: number;
  sources: number;
  kind: string;
  model: string;
  title: string;
  body?: string;
  bodyMatch?: boolean;
  origin: string | null;
  preview: string;
};
type Plan = {
  model: string | null;
  modelId: string | null;
  accounts: { key: string; email: string; reason: string | null }[];
};
type Outcome = { generated: string[]; pending: number; failed: number };
const reports = shallowRef<Report[]>([]),
  approvals = ref(0),
  running = ref(false),
  loading = ref(true),
  failed = ref(false);
const kind = ref(""),
  range = ref(0),
  plan = ref<Plan>(),
  chosen = ref<string[]>([]),
  weekly = ref(true),
  notice = ref(""),
  reportIssue = ref(false),
  sourceFailed = ref(false),
  sources = shallowRef<(Row | null)[]>([]),
  selected = ref("");
const busy = computed(() => running.value || !!pulse.value.reporting);
// 生成范围只统计本次实际勾选的可用邮箱，不能把无权限或无邮件的项算进去。
const reportScope = computed(() => {
  const selected =
    plan.value?.accounts.filter(
      (a) => !a.reason && chosen.value.includes(a.key),
    ) ?? [];
  return mailboxLabel(
    selected,
    !!initial.value?.all && selected.length === accounts.value.length,
  );
});
const address = (r: Report) =>
  accounts.value.find((a) => a.key === r.owner)?.email ?? r.owner.split("|")[0];
// 当前报告正文不进入列表缓存。退出详情或切换范围即释放。
const detail = shallowRef<string>();
const detailFailed = ref(false);
const pageSize = 50;
const limit = ref(pageSize);
const matchedQuery = ref("");
const current = computed(() =>
  reports.value.find((r) => r.id === selected.value),
);
const scroller = ref<HTMLElement>();
let request = 0,
  revision = 0,
  listOffset = 0,
  detailOffset = 0,
  sourceRevision = 0;
const visible = computed(() => {
  const q = props.query.trim().toLowerCase(),
    since = Math.floor(Date.now() / 1000) - range.value * 86400;
  return reports.value.filter(
    (v) =>
      (!kind.value || kind.value === v.kind) &&
      (!range.value || v.time >= since) &&
      (!q ||
        (matchedQuery.value === q && v.bodyMatch) ||
        [v.title, v.body ?? "", address(v)].some((s) =>
          s.toLowerCase().includes(q),
        )),
  );
});
function metadata(r: Report) {
  const source =
    r.origin === "手动报告"
      ? t("手动报告", "Manual")
      : r.origin === "定时报告"
        ? t("定时报告", "Scheduled")
        : r.origin || t("历史归档", "Archive");
  return (
    new Date(r.time * 1000).toLocaleString(
      initial.value?.lang === "en" ? "en" : "zh-CN",
      {
        year: "numeric",
        month: "2-digit",
        day: "2-digit",
        hour: "2-digit",
        minute: "2-digit",
      },
    ) +
    " · " +
    source
  );
}
function scroll(y = 0) {
  nextTick(() => {
    if (scroller.value) scroller.value.scrollTop = y;
  });
}
function remember() {
  if (!selected.value && !plan.value)
    listOffset = scroller.value?.scrollTop || 0;
}
function back() {
  const previous = selected.value;
  const returnFocus = scroller.value
    ?.closest(".reports")
    ?.contains(document.activeElement);
  request++;
  plan.value = undefined;
  selected.value = "";
  detail.value = undefined;
  detailFailed.value = false;
  sources.value = [];
  scroll(listOffset);
  if (previous && returnFocus)
    void nextTick(() => {
      const button = Array.from(
        scroller.value?.querySelectorAll<HTMLButtonElement>(
          "[data-report-id]",
        ) ?? [],
      ).find((b) => b.dataset.reportId === previous);
      button?.focus({ preventScroll: true });
    });
}
// 从已有报告发起生成后取消，仍返回该报告及其阅读位置。
function cancelPlan() {
  if (running.value) return;
  if (!current.value) return back();
  request++;
  plan.value = undefined;
  if (detail.value === undefined) void readDetail(current.value.id, request);
  if (current.value.sources && !sources.value.length)
    readSources(current.value.id, request).catch(warn);
  scroll(detailOffset);
}
function escape() {
  if (!plan.value && !selected.value) return false;
  if (plan.value) cancelPlan();
  else if (!running.value) back();
  return true;
}
defineExpose({ escape, openPlan, back });
/// 从设置回到生成页时再次核实权限，保留用户取消选择的邮箱。
async function openPlan(week: boolean, keep = false) {
  if (busy.value) return;
  const n = ++request;
  remember();
  if (current.value && !plan.value)
    detailOffset = scroller.value?.scrollTop || 0;
  // 刷新或切换周期时保留用户取消的邮箱，等待期间的勾选以返回时的状态为准。
  const preserve = keep || !!plan.value;
  notice.value = "";
  const v = await call<Plan>("config", { page: "reportPlan", week });
  if (n !== request) return;
  const previous = preserve ? new Set(chosen.value) : undefined;
  weekly.value = week;
  plan.value = v;
  chosen.value = v.accounts
    .filter((a) => !a.reason && (!previous || previous.has(a.key)))
    .map((a) => a.key);
  if (!keep) scroll();
}
async function readSources(id: string, n: number) {
  const generation = ++sourceRevision;
  const active = () =>
    generation === sourceRevision && n === request && selected.value === id;
  sourceFailed.value = false;
  try {
    const v = await call<(Row | null)[]>("config", {
      page: "reportSources",
      id,
    });
    if (active()) sources.value = v;
  } catch {
    // 来源单独重试，保留已读取的报告、筛选和滚动位置。
    if (!active()) return;
    sources.value = [];
    sourceFailed.value = true;
  }
}
// 已保存的正文只按 ID 读取，不会触发报告生成或消耗模型用量。
async function readDetail(id: string, n: number) {
  detailFailed.value = false;
  try {
    const body =
      current.value?.body ??
      (await call<string>("config", { page: "reportDetail", id }));
    if (n === request && id === selected.value) detail.value = body;
  } catch {
    if (n === request && id === selected.value) detailFailed.value = true;
  }
}
async function openRecord(id: string, focus = false) {
  remember();
  const n = ++request;
  selected.value = id;
  detail.value = undefined;
  sources.value = [];
  plan.value = undefined;
  scroll();
  if (focus)
    void nextTick(() =>
      scroller.value
        ?.querySelector<HTMLElement>(".report-detail h2")
        ?.focus({ preventScroll: true }),
    );
  await Promise.all([
    readDetail(id, n),
    current.value?.sources ? readSources(id, n) : undefined,
  ]);
}
async function remove(result: string) {
  await call("settings", { action: "deleteResult", result, report: true });
  if (result === selected.value) back();
  reportIssue.value = false;
  notice.value = t(
    "报告已删除，来源邮件已保留。",
    "Report deleted. Source messages kept.",
  );
  await load();
}
async function copy(body: string) {
  await navigator.clipboard.writeText(body);
  reportIssue.value = false;
  notice.value = t("已复制", "Copied");
}
/// 只接收当前邮箱范围内最新一次读取，读取失败时提示重试。
async function load() {
  const n = ++revision;
  const query = props.query.trim().toLowerCase();
  sourceRevision++;
  loading.value = true;
  try {
    const [list, tickets] = await Promise.all([
      call<Report[]>("config", { page: "reports", query }),
      call<unknown[]>("config", { page: "approvals" }),
    ]);
    if (n !== revision) return;
    matchedQuery.value = query;
    reports.value = list;
    approvals.value = tickets.length;
    failed.value = false;
    if (selected.value && !current.value) {
      back();
      reportIssue.value = true;
      notice.value = t("报告已不可用。", "Report unavailable.");
    } else if (current.value?.sources)
      await readSources(current.value.id, request);
  } catch (e) {
    if (n === revision) {
      failed.value = true;
      reports.value = [];
      sources.value = [];
      approvals.value = 0;
    }
  } finally {
    if (n === revision) loading.value = false;
  }
}
async function refresh() {
  await load();
  if (plan.value && !busy.value) await openPlan(weekly.value, true);
}
/// 新生成时只定位本批次已保存的版本，不以列表顺序猜测来源。
async function report() {
  if (!chosen.value.length || busy.value || !plan.value?.modelId) return;
  running.value = true;
  const n = ++request,
    owners = [...chosen.value];
  try {
    const result = await call<Outcome>("report", {
      week: weekly.value,
      owners,
      modelId: plan.value.modelId,
      model: plan.value.model,
      confirmed: true,
    });
    if (n !== request) return;
    const { generated, failed: errors, pending } = result;
    const skipped = Math.max(
      0,
      owners.length - generated.length - errors - pending,
    );
    back();
    const ticket = request;
    reportIssue.value = !!(errors || skipped || pending);
    notice.value =
      !generated.length && !pending && !errors
        ? t(
            "当前时段没有匹配的邮件，未生成报告。",
            "No matching mail in this period.",
          )
        : [
            t(
              "本次已保存 " + generated.length + " 份报告",
              generated.length + " saved",
            ),
            errors ? t(errors + " 个邮箱失败", errors + " failed") : "",
            pending
              ? t(pending + " 份等待审批", pending + " pending approval")
              : "",
            skipped
              ? t("跳过 " + skipped + " 个邮箱", skipped + " skipped")
              : "",
          ]
            .filter(Boolean)
            .join(" · ");
    await load();
    if (ticket !== request) return;
    const id = generated.find((id) =>
      reports.value.some((r) => r.id === id && owners.includes(r.owner)),
    );
    if (id) {
      kind.value = "";
      range.value = 0;
      emit("clear-search");
      ((listOffset = 0), (detailOffset = 0), (sourceRevision = 0));
      await openRecord(id);
    }
  } catch (e) {
    warn(e);
  } finally {
    running.value = false;
  }
}
watch(
  scope,
  () => {
    back();
    reports.value = [];
    notice.value = "";
    ((listOffset = 0), (detailOffset = 0), (sourceRevision = 0));
    load();
  },
  { immediate: true },
);
watch(
  () => pulse.value.revision,
  () => {
    if (!props.hidden && !running.value) load();
  },
);
watch(
  () => props.hidden,
  (hidden) => {
    if (!hidden) refresh().catch(warn);
  },
);
// 在报告详情修改全局检索即返回匹配列表。生成成功时清空旧检索不应关闭新报告。
watch(
  () => props.query,
  () => {
    if (!props.hidden && !running.value && current.value && !plan.value) {
      listOffset = 0;
      back();
    }
  },
);
// 输入停止后才按正文检索，标题与地址可立即过滤。空检索复用现有元数据。
watch(
  () => props.query,
  (q, _, cleanup) => {
    if (!q.trim() || props.hidden || running.value) return;
    const timer = window.setTimeout(() => load().catch(warn), 160);
    cleanup(() => clearTimeout(timer));
  },
);
watch([kind, range, () => props.query], () => {
  limit.value = pageSize;
  if (!current.value && !plan.value) scroll();
});
onBeforeUnmount(() => {
  request++;
  revision++;
});
</script>
<template>
  <section class="stack page reports">
    <div class="bar tools wrap">
      <button
        v-if="current && !plan"
        :title="t('返回报告列表', 'Back to reports')"
        @click="back"
      >
        <ChevronLeft />
      </button>
      <h2 class="grow bar">
        <FileText aria-hidden="true" />{{ t("智能报告", "Reports") }}
        <small v-if="!current && !plan" class="ellipsis" :title="viewLabel">{{
          viewLabel
        }}</small>
      </h2>
      <button
        v-if="!plan"
        :disabled="busy"
        @click="openPlan(true)"
        class="primary"
        data-generate
      >
        <Sparkles />{{ t("生成报告", "Generate report") }}
      </button>
      <button @click="emit('settings', 'rules', 'scheduled')" data-schedule>
        <Clock />{{ t("定时设置", "Schedule") }}
      </button>
      <button
        :title="t('刷新报告', 'Refresh reports')"
        :disabled="loading"
        @click="refresh"
      >
        <RefreshCw />
      </button>
    </div>
    <div v-if="!plan && !current" class="bar wrap chips report-filters">
      <SegmentGroup
        class="bar filter-set"
        :aria-label="t('报告类型', 'Report type')"
      >
        <button
          v-for="(name, k) in {
            '': t('全部', 'All'),
            daily: t('日报', 'Daily'),
            weekly: t('周报', 'Weekly'),
          }"
          :data-kind="k"
          :class="{ primary: kind === k }"
          :aria-pressed="kind === k"
          @click="kind = k"
        >
          {{ name }}
        </button>
      </SegmentGroup>
      <small class="grow"
        >{{ visible.length }} {{ t("份报告", "reports") }}</small
      >
      <SegmentGroup
        class="bar filter-set"
        :aria-label="t('时间范围', 'Date range')"
      >
        <button
          v-for="n in [0, 7, 30]"
          :data-range="n"
          :class="{ primary: range === n }"
          :aria-pressed="range === n"
          @click="range = n"
        >
          {{
            n
              ? t("近 " + n + " 天", "Last " + n + " days")
              : t("全部时间", "Any time")
          }}
        </button>
      </SegmentGroup>
    </div>
    <div class="scroll" ref="scroller">
      <div class="stack report-content">
        <StatusLabel
          as="small"
          v-if="notice || busy"
          role="status"
          :tone="busy ? 'info' : reportIssue ? 'star' : 'sub'"
          >{{
            busy ? t("正在生成报告…", "Generating reports…") : notice
          }}</StatusLabel
        >
        <button
          v-if="approvals"
          class="banner bar"
          @click="emit('settings', 'permissions', 'approvals')"
        >
          <ShieldCheck />{{ t("待审批", "Pending approvals") }} · {{ approvals
          }}<ChevronRight />
        </button>
        <section v-if="plan" class="panel stack report-plan">
          <SegmentGroup
            class="bar wrap chips filter-set"
            :aria-label="t('生成周期', 'Report period')"
          >
            <button
              v-for="w in [true, false]"
              :key="String(w)"
              :class="{ primary: weekly === w }"
              :aria-pressed="weekly === w"
              :disabled="busy"
              @click="weekly !== w && openPlan(w)"
            >
              {{
                w
                  ? t("本周工作报告", "Weekly report")
                  : t("昨日重要邮件汇总", "Yesterday’s important mail")
              }}
            </button>
          </SegmentGroup>
          <p>
            {{
              weekly
                ? t(
                    "本周一至今的收发邮件，汇总进展、风险和后续计划。",
                    "Review progress, risks and next steps since Monday.",
                  )
                : t(
                    "昨日未关联本机回复的星标、重要象限及重要客户来信。",
                    "Yesterday’s starred, priority and customer mail with no local reply.",
                  )
            }}
          </p>
          <b class="ellipsis" :title="reportScope"
            >{{ t("本次生成 · ", "Generate for · ") }}{{ reportScope }}</b
          >
          <div class="bar account-line" v-for="a in plan.accounts" :key="a.key">
            <MailBadge :account="accounts.find((v) => v.key === a.key)" /><span
              class="grow ellipsis"
              :title="a.email"
              >{{ a.email }}</span
            >
            <button
              role="checkbox"
              :aria-checked="chosen.includes(a.key)"
              :aria-label="a.reason ? a.email + ' · ' + a.reason : a.email"
              :disabled="!!a.reason || busy"
              :class="{ active: chosen.includes(a.key) }"
              @click="
                chosen = chosen.includes(a.key)
                  ? chosen.filter((k) => k !== a.key)
                  : [...chosen, a.key]
              "
            >
              <Check v-if="chosen.includes(a.key)" /><Mail v-else />{{
                a.reason ||
                (chosen.includes(a.key)
                  ? t("已选择", "Selected")
                  : t("选择", "Select"))
              }}
            </button>
          </div>
          <div class="bar wrap" v-if="!chosen.length">
            <small>{{
              t("请选择可用邮箱", "Choose an available account")
            }}</small>
            <button @click="emit('settings', 'ai')">
              <Settings />{{ t("AI 模型", "AI models") }}
            </button>
            <button @click="emit('settings', 'permissions')">
              <ShieldCheck />{{ t("权限管理", "Permissions") }}
            </button>
          </div>
          <div class="banner bar">
            <Info />{{ plan.model || t("未启用模型", "No model") }} ·
            {{
              t(
                "将按邮箱生成 " +
                  chosen.length +
                  " 份报告。每份最多向模型提供 50 封邮件的时间、联系人、主题与正文片段，共 3,000 字以内，可能产生费用。仅本次生效。",
                "Generate " +
                  chosen.length +
                  " reports. Each shares dates, contacts, subjects and excerpts from up to 50 messages, limited to 3,000 characters. One-time access. Charges may apply.",
              )
            }}
          </div>
          <div class="bar">
            <span class="grow" /><button
              @click="cancelPlan"
              :disabled="running"
            >
              <ChevronLeft />{{
                current
                  ? t("返回报告", "Back to report")
                  : t("返回报告列表", "Back to reports")
              }}</button
            ><button
              class="primary"
              data-confirm
              :disabled="busy || !chosen.length || !plan.modelId"
              @click="report"
            >
              <Sparkles />{{ t("确认生成", "Generate") }}
            </button>
          </div>
        </section>
        <section class="stack report-detail" v-else-if="current">
          <h2 tabindex="-1">{{ current.title }}</h2>
          <p>{{ address(current) }}</p>
          <div class="bar account-line">
            <small class="grow"
              >{{ metadata(current)
              }}{{ current.model ? " · " + current.model : "" }}</small
            >
            <button
              :title="t('复制报告', 'Copy report')"
              :disabled="!detail"
              @click="detail && copy(detail)"
            >
              <Copy />
            </button>
            <button
              :title="t('删除报告', 'Delete report')"
              @click="remove(current.id)"
            >
              <Trash2 />
            </button>
          </div>
          <article
            v-if="detail !== undefined"
            class="report-output"
            v-markdown="detail"
          ></article>
          <button
            v-else-if="detailFailed"
            @click="readDetail(current.id, request)"
          >
            <RefreshCw />{{ t("重新加载报告", "Reload report") }}
          </button>
          <small v-else role="status">{{
            t("正在加载报告…", "Loading report…")
          }}</small>
          <h2 class="account-line">{{ t("来源邮件", "Source messages") }}</h2>
          <small v-if="!current.sources">{{
            t("历史报告未记录来源邮件明细。", "No source details recorded.")
          }}</small>
          <div v-else-if="sourceFailed" class="bar wrap" role="status">
            <small class="grow">{{
              t(
                "暂时无法读取来源邮件。",
                "Source messages could not be loaded.",
              )
            }}</small>
            <button class="outline" @click="readSources(current.id, request)">
              <RefreshCw />{{ t("重试", "Retry") }}
            </button>
          </div>
          <div class="bar" v-for="(r, i) in sources" :key="i">
            <Mail /><span class="grow ellipsis" :title="r?.title">{{
              r?.title || t("本机暂无此邮件", "Not on this device")
            }}</span
            ><button data-source :disabled="!r" @click="r && emit('source', r)">
              <ChevronRight />{{ t("查看原邮件", "View source message") }}
            </button>
          </div>
        </section>
        <template v-else>
          <div
            v-if="!visible.length"
            class="bar banner report-empty"
            :class="{ failed: failed && !loading }"
            role="status"
          >
            <Info v-if="loading || failed" /><FileText
              v-else
              aria-hidden="true"
            />{{
              loading
                ? t("正在加载报告…", "Loading reports…")
                : failed
                  ? t(
                      "报告读取失败，请刷新重试。",
                      "Could not load reports. Refresh to retry.",
                    )
                  : t(
                      "当前筛选范围内暂无报告。可在「生成报告」中选择日报或周报，或在「定时设置」中启用自动生成。",
                      "No matching reports. Generate a daily or weekly report, or set a schedule.",
                    )
            }}
          </div>
          <section
            class="panel stack report-card"
            v-for="r in visible.slice(0, limit)"
            :key="r.id"
          >
            <div class="bar">
              <FileText />
              <h3 class="grow ellipsis" :title="r.title">{{ r.title }}</h3>
              <button
                class="outline"
                :data-report-id="r.id"
                @keydown="focusRow($event, scroller, '[data-report-id]')"
                @click="openRecord(r.id, true)"
              >
                <ChevronRight />{{ t("查看报告", "View report") }}
              </button>
            </div>
            <small>{{ address(r) }} · {{ metadata(r) }}</small>
            <p class="ellipsis" :title="r.preview">{{ r.preview }}</p>
          </section>
          <button v-if="visible.length > limit" @click="limit += pageSize">
            {{ t("加载更多报告", "Load more reports") }}
          </button>
        </template>
      </div>
    </div>
  </section>
</template>
<style scoped>
.reports {
  gap: 0;
}
.reports h2 {
  font-size: 16px;
  overflow-wrap: anywhere;
}
.report-content {
  width: min(920px, 100%);
  margin: 0 auto;
  gap: 10px;
  padding: 14px;
}
.chips {
  gap: 4px;
}
.chips button {
  padding: 2px 6px;
  min-height: 21px;
  line-height: 15px;
  font-size: 12px;
  font-weight: 500;
}
.reports .banner {
  border: 0;
  border-radius: 6px;
  min-height: 33px;
  color: var(--sub);
  background: var(--field);
}
.reports .banner svg,
.report-card .bar > svg,
.account-line button.active {
  color: var(--accent);
}
.report-empty.failed svg {
  color: var(--error);
}
.report-card :is(h3, p),
.report-detail .bar > span,
.report-plan .account-line > span {
  min-width: 0;
}
.report-card small,
.report-detail small,
.report-plan .account-line button {
  overflow-wrap: anywhere;
}
.report-plan .account-line button {
  white-space: normal;
  max-width: 55%;
  height: auto;
}
.report-content {
  min-width: 0;
}
.report-card,
.report-plan {
  background: var(--list);
  gap: 10px;
  border-radius: var(--radius-panel);
}
.report-plan .filter-set {
  align-self: flex-start;
  max-width: 100%;
}
.report-plan .filter-set button {
  white-space: normal;
  height: auto;
}
.report-plan p,
.report-detail p,
.report-card p {
  color: var(--sub);
  margin: 0;
}
.account-line {
  border-top: 1px solid var(--line);
  padding-top: 10px;
}
.report-detail {
  overflow-wrap: anywhere;
}
.report-detail .bar,
.report-plan .bar,
.reports .tools {
  flex-shrink: 0;
}
.reports > .tools {
  min-height: 62px;
  padding-inline: 20px;
}
.reports .tools h2 {
  font-size: 20px;
  gap: 10px;
}
.reports .tools h2 svg,
.report-card .bar > svg {
  width: 22px;
  height: 22px;
  color: var(--accent);
}
.report-content {
  padding-top: 24px;
  gap: 16px;
}
.report-filters {
  gap: 12px;
}
.filter-set {
  gap: 2px;
  border-radius: 11px;
  background: var(--side);
  border: 1px solid var(--edge);
  padding: 3px;
}
.filter-set button {
  min-height: 30px;
  border-radius: 8px;
  padding-inline: 11px;
}
.filter-set button.primary {
  background: var(--selected);
  color: var(--accent);
}
.reports .report-empty {
  padding: clamp(28px, 8vh, 84px) 24px;
  flex-direction: column;
  text-align: center;
  gap: 18px;
  line-height: 1.8;
  background: var(--list);
  border: 1px solid var(--edge);
  border-radius: 16px;
}
.reports .report-empty svg {
  width: 42px;
  height: 42px;
}
.report-card {
  padding: var(--space-lg);
  gap: var(--space-sm);
}
.report-card:focus-within,
.report-card:hover {
  border-color: var(--accent);
}
.report-card h3 {
  font-size: 16px;
}
.report-card small,
.report-card p {
  margin-left: 30px;
}

.reports {
  container-type: inline-size;
}
.report-filters {
  width: min(920px, 100%);
  margin-inline: auto;
  padding: 12px 14px;
  flex: none;
  border-bottom: 1px solid var(--edge);
}
.report-filters + .scroll .report-content {
  padding-top: 14px;
}
@container (max-width:610px) {
  .reports > .tools {
    min-height: 45px;
    padding-inline: 9px;
  }
  .reports > .tools h2 {
    font-size: 16px;
    white-space: nowrap;
  }
  .report-filters {
    gap: 5px;
    padding: 6px 9px;
    justify-content: space-between;
  }
  .report-filters .filter-set button {
    padding-inline: 6px;
    min-height: 28px;
  }
  .report-filters > small {
    flex: none;
  }
}
@container (max-width:440px) {
  .report-filters > small {
    order: 2;
    margin-left: auto;
  }
  .report-filters .filter-set button {
    padding-inline: 4px;
  }
}
</style>
