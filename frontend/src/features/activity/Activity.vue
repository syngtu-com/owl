<script setup lang="ts">
import { plainKey } from "../../shared/composables/keyboard";
import SegmentGroup from "../../shared/ui/SegmentGroup.vue";
// 只在打开记录页时读取快照，导出限于宿主重新核对过的诊断条目。@author Andersen
import { selectedRun } from "./navigation";
import { computed, ref, watch, inject, nextTick } from "vue";
import StatusLabel from "../../shared/ui/StatusLabel.vue";
import { statusColor } from "../../shared/ui/status";
import {
  entries,
  tint,
  type Entry,
  type RecordItem,
  type Snapshot,
} from "./records";
import { statuses, runTime, display } from "./execution";
import ExecutionTrace from "./ExecutionTrace.vue";
import ProviderMark from "../../shared/icons/ProviderMark.vue";
import {
  RotateCcw,
  HardDrive,
  ScrollText,
  Search,
  Copy,
  Download,
  ChevronDown,
  Info,
  RefreshCw,
  ShieldCheck,
  Workflow,
  Sparkles,
  X,
} from "lucide-vue-next";
import { call, date, t, initial, warn } from "../../bridge";
const props = defineProps<{ group: string; ai?: boolean; refresh?: number }>();
const emit = defineEmits<{ storage: []; navigate: [string, string] }>();
// 来源与业务分类分开，日志模块、任务名称和模型密钥可同名。
const origins = {
  runs: { title: t("任务", "Task"), icon: Workflow },
  audit: { title: t("权限", "Access"), icon: ShieldCheck },
  calls: { title: t("模型", "Model"), icon: Sparkles },
  logs: { title: t("系统", "System"), icon: ScrollText },
};
function action(r: Entry) {
  if (r.origin === "runs")
    return [r.category, statuses[r.state] ?? r.state]
      .filter(Boolean)
      .join(" · ");
  return r.origin === "logs" ? r.category : r.title;
}
function summary(r: Entry) {
  // 全部页只展示任务标识，邮件主题和处理明细保留在展开区域。
  if (r.origin === "runs")
    return [account(r.owner), r.run].filter(Boolean).join(" · ");
  if (r.origin === "calls")
    return [r.category, r.model, r.detail].filter(Boolean).join(" · ");
  return r.detail;
}
const results = ref<HTMLElement>();
const owner = ref(""),
  scope = ref("all");
const stages = {
  all: t("全部", "All"),
  local: t("收件与报告", "Mail and reports"),
  remote: t("服务商联动", "Provider actions"),
  waiting: t("待审批", "Pending approval"),
  attention: t("需处理", "Needs attention"),
};
const account = (key?: string) =>
  initial.value?.accounts.find((a) => a.key === key)?.email ??
  t("已移除邮箱", "Removed account");
function matchesRun(r: RecordItem) {
  if (props.group !== "execution") return true;
  if (owner.value && owner.value !== r.owner) return false;
  switch (scope.value) {
    case "local":
      return !r.remote;
    case "remote":
      return !!r.remote;
    case "waiting":
      return r.state === "waiting";
    case "attention":
      return ["failed", "uncertain", "partial", "interrupted"].includes(
        r.state,
      );
    default:
      return true;
  }
}
// 真正的重试仅重新入队。宿主二次确认、复核状态并在同步时校验授权。
async function resolve(r: RecordItem, retry: boolean) {
  if (
    !r.run ||
    !r.remote ||
    busy.value ||
    (r.state !== "failed" && (r.state !== "uncertain" || retry))
  )
    return;
  busy.value = true;
  try {
    await call("settings", {
      action: "resolveSubmission",
      run: r.run,
      state: r.state,
      retry,
    });
    await load();
    notice.value = retry
      ? t("已排队，下一次同步时核验并写回", "Queued for the next sync")
      : t("已结束写回", "Write-back stopped");
  } finally {
    busy.value = false;
  }
}
// 运行日志等级使用宿主的固定原始值，避免筛选随界面语言变化。
const levels = [
  ["", t("全部", "All")],
  ["错误", t("错误", "Errors")],
  ["警告", t("警告", "Warnings")],
  ["信息", t("信息", "Info")],
];
const journalWarning = ref("");
const modules = ref<string[]>([]);
const pageSize = props.group === "execution" ? 40 : 30;
const defaultDays = props.ai || props.group === "execution" ? 0 : 30;
const loading = ref(false);
const rows = ref<Entry[]>([]),
  ready = ref(false),
  query = ref(""),
  category = ref(""),
  state = ref(""),
  days = ref(defaultDays),
  limit = ref(pageSize),
  notice = ref(""),
  busy = ref(false);
// 由阅读页跳转时按完整运行编号定位。返回普通浏览后继续沿用原筛选行为。
const requested = inject(selectedRun, undefined);
const focusRun = props.group === "runs" ? requested?.value : undefined;
if (focusRun && requested) {
  requested.value = "";
  days.value = 0;
  query.value = focusRun;
}
let request = 0;
// 保留跨标签的检索及时间范围。异步切换时旧页结果不能覆盖新页。
watch(
  () => [props.group, props.refresh] as const,
  ([group], prev) => {
    if (group !== prev?.[0]) {
      rows.value = [];
      modules.value = [];
      category.value = "";
      state.value = "";
      limit.value = pageSize;
    }
    notice.value = "";
    load().catch(warn);
  },
  { immediate: true },
);
async function load() {
  const id = ++request;
  loading.value = true;
  try {
    const s = await call<Snapshot>("config", {
      page: "activity",
      group: props.group,
    });
    if (id !== request) return;
    modules.value = s.modules ?? [];
    journalWarning.value = [
      s.failed &&
        t(
          "部分运行日志写入失败，请检查本地存储。",
          "Some runtime logs could not be written. Check local storage.",
        ),
      s.temporary &&
        t(
          "日志库不可用，新记录仅保留到本次退出。",
          "Log storage unavailable. New events are kept for this session only.",
        ),
    ]
      .filter(Boolean)
      .join(" ");
    rows.value = entries(s);
    if (
      focusRun &&
      !ready.value &&
      props.group === "runs" &&
      query.value === focusRun
    ) {
      ready.value = true;
      loading.value = false;
      await nextTick();
      const node = Array.from(
        document.querySelectorAll<HTMLDetailsElement>(
          ".activity details[data-run-id]",
        ),
      ).find((item) => item.dataset.runId === focusRun);
      if (node && id === request) {
        node.open = true;
        node.querySelector("summary")?.focus({ preventScroll: true });
        node.scrollIntoView({ block: "nearest" });
      }
    }
  } catch (e) {
    if (id !== request) return;
    journalWarning.value = t(
      "读取记录失败，请刷新重试。",
      "Could not load activity. Refresh to retry.",
    );
    throw e;
  } finally {
    if (id === request) {
      ready.value = true;
      loading.value = false;
    }
  }
}
// 搜索有内容时按 Esc 先清空本页过滤，保留页面和其他筛选。输入法候选取消不触发导航。
function clearQuery(event: KeyboardEvent) {
  if (!plainKey(event) || event.repeat || !query.value) return;
  event.preventDefault();
  event.stopPropagation();
  query.value = "";
}
const categories = computed(() =>
  [
    ...new Set([
      ...(props.group === "logs" ? modules.value : []),
      ...rows.value.map((v) => v.category),
    ]),
  ].filter(Boolean),
);
const states = computed(() =>
  [...new Set(rows.value.map((v) => v.state))].filter(Boolean),
);
const stepMatches = ref(new Set<string>());
const filtered = computed(() => {
  const start = days.value
    ? Math.floor(Date.now() / 1000) - days.value * 86400
    : 0;
  const q = query.value.trim().toLowerCase();
  return rows.value.filter(
    (r) =>
      matchesRun(r) &&
      (!category.value || r.category === category.value) &&
      (!state.value || r.state === state.value) &&
      r.time >= start &&
      (!q ||
        (r.origin === "runs" && !!r.run && stepMatches.value.has(r.run)) ||
        [
          r.title,
          r.code,
          r.localTime,
          r.context,
          r.help,
          origins[r.origin].title,
          action(r),
          r.run,
          r.parent,
          r.owner,
          r.run ? account(r.owner) : "",
          r.run ? statuses[r.state] : "",
          r.category,
          r.state,
          r.detail,
          r.provider,
          r.model,
          ...(r.events ?? []).map((v) => v.slice(1).join(" ")),
        ]
          .join(" ")
          .toLowerCase()
          .includes(q)),
  );
});
// 筛选和切换子页回到首条。展开详情、加载更多和原位刷新保留当前阅读位置。
watch([query, category, state, days, owner, scope, () => props.group], () => {
  if (results.value) results.value.scrollTop = 0;
  limit.value = pageSize;
  notice.value = "";
});
// 搜索只补充命中的任务编号。切页、刷新或输入变化时丢弃旧请求。
watch([query, rows], ([value, list], _, cleanup) => {
  stepMatches.value = new Set();
  const q = value.trim();
  if (
    !q ||
    q === focusRun ||
    !list.some((r) => r.origin === "runs" && !r.events)
  )
    return;
  let active = true;
  const timer = window.setTimeout(async () => {
    try {
      const ids = await call<string[]>("config", {
        page: "activityMatches",
        query: q,
      });
      if (active) stepMatches.value = new Set(ids);
    } catch (error) {
      if (active) warn(error);
    }
  }, 150);
  cleanup(() => {
    active = false;
    clearTimeout(timer);
  });
});
// 同一项展开和复制合并请求，旧快照的响应只可能写回原对象。
const pendingSteps = new WeakMap<RecordItem, Promise<void>>();
async function steps(r: Entry) {
  if (r.origin !== "runs" || !r.run || r.events) return;
  const pending = pendingSteps.get(r);
  if (pending) return pending;
  const loading = call<NonNullable<Entry["events"]>>("config", {
    page: "activitySteps",
    owner: r.owner,
    run: r.run,
    time: r.time,
  })
    .then((events) => {
      r.events = events;
    })
    .finally(() => pendingSteps.delete(r));
  pendingSteps.set(r, loading);
  return loading;
}
async function copy(r: Entry) {
  if (r.origin === "runs" && !r.events) await steps(r);
  await navigator.clipboard.writeText(
    r.id !== undefined
      ? r.detail
      : [
          display(r.time),
          ...[r.run, r.parent].filter(Boolean),
          r.category,
          r.title,
          r.state,
          ...[r.provider, r.model].filter(Boolean),
          r.detail,
          ...(r.events ?? []).map(([at, a, b]) =>
            [display(at), a, b].join(" "),
          ),
        ].join("\n"),
  );
  notice.value = t("已复制", "Copied");
}
async function save() {
  busy.value = true;
  try {
    await call("settings", {
      action: "exportLogs",
      ids: filtered.value.map((r) => r.id),
    });
    notice.value = t("已导出运行日志", "Logs exported");
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <section class="stack activity" v-if="ready" :aria-busy="loading">
    <div class="panel stack filter-set">
      <SegmentGroup class="bar wrap log-levels" v-if="group === 'logs'">
        <button
          v-for="[id, name] in levels"
          :key="id"
          :data-log-level="id"
          :class="{ active: state === id }"
          :aria-pressed="state === id"
          @click="state = id"
        >
          <i v-if="id" class="level-dot" :data-level="id" />{{ name }}
        </button>
        <small class="grow"
          >{{ t("共 ", "") }}{{ filtered.length
          }}{{ t(" 条运行日志", " runtime logs") }}</small
        >
      </SegmentGroup>
      <div
        class="bar wrap activity-filters"
        :class="{ 'execution-filters': group === 'execution' }"
      >
        <template v-if="group === 'execution'">
          <select v-model="owner" :aria-label="t('邮箱', 'Account')">
            <option value="">
              {{
                t("全部邮箱（含历史）", "All accounts, including past records")
              }}
            </option>
            <option
              v-for="a in initial?.accounts"
              :key="a.key"
              :value="a.key"
              :data-mailbox="a.key"
            >
              {{ a.email }}
            </option>
          </select>
          <select
            v-model.number="days"
            :aria-label="t('时间范围', 'Date range')"
          >
            <option :value="0">{{ t("全部时间", "Any time") }}</option>
            <option v-for="n in [1, 7, 30, 90]" :value="n">
              {{
                n === 1
                  ? t("近 24 小时", "Last 24 hours")
                  : t("近 " + n + " 天", "Last " + n + " days")
              }}
            </option>
          </select>
          <input
            class="grow"
            type="search"
            v-model="query"
            @keydown.esc="clearQuery"
            :placeholder="
              t('搜索任务、邮箱或运行编号', 'Search tasks, accounts or run IDs')
            "
            :aria-label="t('搜索记录', 'Search activity')"
          />
        </template>
        <template v-else>
          <Search /><input
            type="search"
            class="grow"
            v-model="query"
            @keydown.esc="clearQuery"
            :placeholder="
              t(
                '搜索操作、模型、运行编号或错误码',
                'Search actions, models, run IDs or error codes',
              )
            "
            :aria-label="t('搜索记录', 'Search activity')"
          />
          <select
            v-model.number="days"
            :aria-label="t('时间范围', 'Date range')"
          >
            <option :value="0">{{ t("全部时间", "Any time") }}</option>
            <option v-for="n in [1, 7, 30]" :value="n">
              {{
                n === 1
                  ? t("近 24 小时", "Last 24 hours")
                  : t("近 " + n + " 天", "Last " + n + " days")
              }}
            </option>
          </select>
        </template>
        <select v-model="category" :aria-label="t('类别', 'Category')">
          <option value="">
            {{
              group === "calls"
                ? t("全部密钥", "All keys")
                : group === "logs"
                  ? t("全部模块", "All modules")
                  : t("全部类别", "All categories")
            }}
          </option>
          <option v-for="v in categories">{{ v }}</option>
        </select>
        <select
          v-if="group !== 'logs'"
          v-model="state"
          :aria-label="t('状态', 'Status')"
        >
          <option value="">{{ t("全部状态", "All states") }}</option>
          <option v-for="v in states" :value="v">
            {{
              group === "runs" || group === "execution" ? (statuses[v] ?? v) : v
            }}
          </option>
        </select>
      </div>
      <SegmentGroup
        v-if="group === 'execution'"
        class="bar wrap execution-tabs"
      >
        <button
          v-for="(name, id) in stages"
          :key="id"
          :class="{ primary: scope === id }"
          :aria-pressed="scope === id"
          @click="scope = id"
        >
          {{ name }}
        </button>
        <span class="grow"></span>
        <button :disabled="loading || busy" @click="load">
          <RefreshCw />{{ t("刷新", "Refresh") }}
        </button>
      </SegmentGroup>
      <div class="bar wrap">
        <small class="grow" role="status">{{
          group === "execution"
            ? [
                t(
                  "共 " +
                    filtered.length +
                    " 项 · 展开查看执行过程。本机与服务商分别记录，重试只提交未完成的写回。",
                  filtered.length +
                    " runs · Expand for steps. Retry only resubmits unfinished provider changes.",
                ),
                notice,
              ]
                .filter(Boolean)
                .join(" · ")
            : group === "logs"
              ? notice
              : [
                  t("本机最近记录 · ", "Recent local activity · ") +
                    filtered.length +
                    t(" 条", ""),
                  notice,
                ]
                  .filter(Boolean)
                  .join(" · ")
        }}</small>
        <button
          v-if="group === 'runs'"
          @click="emit('navigate', 'permissions', 'execution')"
        >
          <Workflow />{{ t("执行详情", "Execution details") }}
        </button>
        <button
          v-if="group === 'audit'"
          @click="emit('navigate', 'permissions', 'approvals')"
        >
          <ShieldCheck />{{ t("审批记录", "Approvals") }}
        </button>
        <button
          v-if="group === 'calls' && !ai"
          @click="emit('navigate', 'ai', 'calls')"
        >
          <Sparkles />{{ t("调用明细", "Call details") }}
        </button>
        <button
          data-reset-filters
          :disabled="
            !query &&
            !category &&
            !state &&
            days === defaultDays &&
            !owner &&
            scope === 'all'
          "
          @click="
            query = '';
            category = '';
            state = '';
            days = defaultDays;
            owner = '';
            scope = 'all';
          "
        >
          <RotateCcw />{{ t("重置筛选", "Reset filters") }}
        </button>
        <button
          class="outline"
          v-if="group === 'logs'"
          :disabled="busy || loading || !filtered.length"
          @click="save"
        >
          <Download />{{ t("导出筛选结果", "Export filtered logs") }}
        </button>
      </div>
    </div>
    <StatusLabel as="small" tone="star" v-if="journalWarning" role="status">{{
      journalWarning
    }}</StatusLabel>
    <div
      ref="results"
      class="pinned-results activity-results"
      role="region"
      tabindex="0"
      :aria-label="
        ai ? t('调用明细', 'Call details') : t('记录列表', 'Activity results')
      "
    >
      <section v-if="ai" class="panel stack call-history">
        <div class="bar">
          <h3 class="grow">{{ t("最近 100 次调用", "Last 100 calls") }}</h3>
          <button @click="emit('storage')">
            <HardDrive />{{ t("存储管理", "Storage") }}
          </button>
        </div>
        <small>{{
          t(
            "仅保留本地调用信息，不记录邮件、对话、模型输出或密钥。",
            "Only call metadata is kept locally. Email, chats, model responses and API keys are excluded.",
          )
        }}</small>
        <small v-if="!filtered.length">{{
          rows.length
            ? t("没有符合条件的记录", "No matches")
            : t("暂无调用记录", "No calls yet")
        }}</small>
        <div v-for="r in filtered" class="stack ruled-title call-row">
          <div class="bar wrap">
            <ProviderMark :provider="r.provider || ''" /><b>{{ r.title }}</b
            ><small class="grow call-model">{{
              [r.category, r.provider, r.model].filter(Boolean).join(" · ")
            }}</small
            ><StatusLabel
              as="small"
              class="call-state"
              :tone="r.state === t('失败', 'Failed') ? 'error' : 'success'"
              >{{ r.state }}</StatusLabel
            ><small>{{ display(r.time) }}</small>
          </div>
          <div class="bar wrap call-detail">
            <small class="trace grow">{{ r.detail }}</small>
            <button @click="copy(r)">
              <Copy />{{ t("复制详情", "Copy details") }}
            </button>
          </div>
        </div>
      </section>
      <div
        class="panel rows activity-list"
        :class="{ 'execution-list': group === 'execution' }"
        v-else-if="filtered.length"
        :key="
          JSON.stringify([group, category, state, query, days, scope, owner])
        "
      >
        <details
          v-for="(r, i) in filtered.slice(0, limit)"
          :key="
            [
              r.origin,
              r.id ?? r.run ?? [r.time, r.category, r.title, i].join('/'),
            ].join(':')
          "
          :data-activity="r.origin"
          :data-run-id="r.run"
          @toggle="
            ($event.target as HTMLDetailsElement).open && steps(r).catch(warn)
          "
          :data-tone="tint(r)"
          :name="
            group === 'logs'
              ? 'runtime-entry'
              : group === 'execution'
                ? 'execution-entry'
                : undefined
          "
        >
          <summary v-if="group === 'logs'" class="log-row">
            <StatusLabel as="small" :tone="tint(r)" class="activity-kind"
              ><i class="level-dot" :data-level="r.state" />{{
                levels.find(([id]) => id === r.state)?.[1] ?? r.state
              }}</StatusLabel
            >
            <span class="stack grow">
              <b>{{ r.title }}</b>
              <small>{{
                [
                  r.localTime || display(r.time),
                  r.category,
                  r.code || "#" + r.id,
                  r.context,
                ]
                  .filter(Boolean)
                  .join(" · ")
              }}</small>
            </span>
            <ChevronDown class="log-arrow" />
          </summary>
          <summary v-else-if="group === 'execution'" class="execution-row">
            <component :is="r.remote ? RefreshCw : Workflow" />
            <span class="grow run-label">
              <span class="ellipsis">{{
                [r.category, r.title !== r.category ? r.title : ""]
                  .filter(Boolean)
                  .join(" · ")
              }}</span>
              <small class="ellipsis">{{
                [account(r.owner), r.detail].filter(Boolean).join(" · ")
              }}</small>
            </span>
            <StatusLabel class="run-state" :tone="tint(r)">{{
              statuses[r.state] ?? r.state
            }}</StatusLabel>
            <time :title="display(r.time)">{{ runTime(r.time) }}</time>
            <ChevronDown class="log-arrow" />
          </summary>
          <summary v-else class="activity-row">
            <component
              :is="origins[r.origin].icon"
              class="activity-icon"
              :style="{ color: statusColor(tint(r)) }"
            />
            <span class="activity-body">
              <span class="activity-heading">
                <StatusLabel as="small" class="activity-kind" :tone="tint(r)">{{
                  origins[r.origin].title
                }}</StatusLabel>
                <span class="grow">{{ action(r) }}</span>
                <time :title="display(r.time)">{{ date(r.time, true) }}</time>
              </span>
              <span class="activity-detail">{{ summary(r) }}</span> </span
            ><ChevronDown class="log-arrow" />
          </summary>
          <div class="activity-expanded stack">
            <template v-if="r.origin === 'runs' && group !== 'execution'">
              <b v-if="r.title !== r.category">{{ r.title }}</b>
              <p>{{ r.detail }}</p>
            </template>
            <template v-if="group === 'logs'">
              <small v-if="r.context" class="log-context">{{
                r.context
              }}</small>
              <p>{{ r.help || r.detail }}</p>
              <small v-if="r.version || r.system">{{
                [r.version && "Owl " + r.version, r.system, "#" + r.id]
                  .filter(Boolean)
                  .join(" · ")
              }}</small>
            </template>
            <small v-if="r.model">{{ r.provider }} · {{ r.model }}</small>
            <ExecutionTrace
              v-if="r.events?.length"
              :events="r.events"
              :run="!!r.run"
            />
            <template v-if="r.run">
              <small
                >{{ account(r.owner) }} · {{ t("运行编号", "Run") }} {{ r.run }}
                <template v-if="r.parent">
                  · {{ t("本机任务", "Local task") }}
                  {{ r.parent.slice(0, 8) }}</template
                ></small
              >
              <button
                v-if="r.state === 'waiting'"
                @click="emit('navigate', 'permissions', 'approvals')"
              >
                <ShieldCheck />{{ t("查看审批", "Review approval") }}
              </button>
              <template
                v-if="
                  r.remote &&
                  ['failed', 'uncertain'].includes(r.state) &&
                  group === 'execution'
                "
              >
                <div v-if="r.state === 'uncertain'" class="banner run-notice">
                  <Info /><span>{{
                    t(
                      "提交结果不确定，已暂停这封邮件后续写回。请先在服务商核对，再结束任务。不会自动重复移动。",
                      "Check the outcome with your provider before closing this task. This message will not be moved again automatically.",
                    )
                  }}</span>
                </div>
                <div class="bar run-actions">
                  <button
                    data-resolve="finish"
                    :disabled="busy"
                    @click="resolve(r, false)"
                  >
                    <X />{{
                      r.state === "failed"
                        ? t("停止重试", "Stop retrying")
                        : t("已核对，结束写回", "Reviewed, stop write-back")
                    }}
                  </button>
                  <button
                    v-if="r.state === 'failed'"
                    class="primary"
                    data-resolve="retry"
                    :disabled="busy"
                    @click="resolve(r, true)"
                  >
                    <RefreshCw />{{ t("重试写回", "Retry write-back") }}
                  </button>
                </div>
              </template>
            </template>
            <button class="copy-entry" @click="copy(r)">
              <Copy />{{ t("复制详情", "Copy details") }}
            </button>
          </div>
        </details>
      </div>
      <div v-else-if="group === 'logs'" class="panel stack empty-logs">
        <ScrollText />{{
          rows.length
            ? t("没有符合条件的日志", "No matching logs")
            : t("暂无运行日志", "No runtime logs yet")
        }}
      </div>
      <div v-else class="panel stack empty-logs">
        <Search v-if="rows.length" /><ScrollText v-else />
        <small>{{
          rows.length
            ? t("没有符合条件的记录", "No matches")
            : t("暂无记录", "No activity")
        }}</small>
      </div>
      <small v-if="group === 'logs'">{{
        t(
          "本机最多保留 30 天、1,000 条，可在本地存储设置更短期限。邮箱编号按当时的管理列表顺序显示。日志不保存邮箱地址、邮件内容或密钥。",
          "Up to 1,000 entries are kept locally for up to 30 days. Shorter retention is available in Storage. Account numbers reflect the order at the time. Addresses, email content and credentials are excluded.",
        )
      }}</small>
      <button
        v-if="!ai && filtered.length > limit"
        class="outline"
        @click="limit += pageSize"
      >
        <ChevronDown />{{ t("加载更多", "Load more") }}
      </button>
    </div>
  </section>
</template>
<style scoped>
.log-levels button {
  height: 30px;
}
.log-levels small {
  text-align: right;
}
.level-dot {
  display: inline-block;
  flex: none;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--info, var(--accent));
}
.level-dot[data-level="错误"] {
  background: var(--error);
}
.level-dot[data-level="警告"] {
  background: var(--star);
}
.activity summary.log-row {
  min-height: 62px;
  gap: 10px;
}
.log-row:before {
  order: 1;
}
.log-row > small {
  display: flex;
  align-items: center;
  gap: 5px;
  min-width: 46px;
}
.log-row > span {
  min-width: 0;
  gap: 4px;
}
.empty-logs {
  align-items: center;
  padding-block: 28px;
  color: var(--dim);
}
.empty-logs svg {
  width: 24px;
  height: 24px;
}

.call-history {
  gap: 10px;
  padding: 14px;
}
.call-history .ruled-title {
  gap: 6px;
}
.call-history .ruled-title button {
  align-self: flex-start;
}
.call-history .provider-mark {
  width: 16px;
  height: 16px;
}
.trace {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
  line-height: 1.6;
}
.activity select {
  max-width: 180px;
}

.activity {
  gap: 10px;
  min-width: 0;
}
.activity-filters input {
  min-width: min(150px, 100%);
}
.activity-list {
  padding-inline: 14px;
  min-width: 0;
}
.activity-list summary {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 11px 0;
  cursor: pointer;
  font-weight: 400;
  line-height: 1.55;
  min-height: 0;
  white-space: normal;
  user-select: text;
}
.activity-list summary:before {
  content: none;
}
.activity-list .activity-icon,
.activity-list .activity-kind {
  flex: none;
}
.activity-list .activity-icon {
  width: 16px;
  height: 16px;
}
.activity-list .activity-body {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
  flex: 1;
}
.activity-list .activity-heading {
  display: flex;
  align-items: baseline;
  gap: 0 8px;
  flex-wrap: wrap;
}
.activity-heading .grow {
  font-size: 13px;
  min-width: min(100%, 118px);
}
.activity-heading time {
  font-size: 11.5px;
  white-space: nowrap;
  color: var(--dim);
  font-variant-numeric: tabular-nums;
}
.activity-detail,
.activity-expanded small,
.activity-expanded p,
.log-row span,
.activity-heading .grow {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
}
.activity-list .activity-detail {
  font-size: 12px;
  color: var(--sub);
  line-height: 1.55;
}
.activity-list .activity-expanded {
  gap: 7px;
  padding: 0 0 12px 24px;
}
.activity-expanded .copy-entry {
  align-self: flex-end;
}
.activity-expanded p {
  color: var(--sub);
  font-size: 13px;
}
.activity-expanded .log-context {
  color: var(--pageInk);
  font-size: 13px;
}
.activity-list .log-arrow {
  width: 15px;
  height: 15px;
  color: var(--sub);
}
.activity-list details[open] .log-arrow {
  transform: rotate(180deg);
}
.activity-list .log-row b {
  font-size: 13.5px;
  font-weight: 500;
}
.activity-list .log-row small {
  white-space: normal;
}

.activity-list .run-state {
  font-size: 12px;
  white-space: nowrap;
}
.activity-list.execution-list .activity-expanded {
  padding: 8px 0 14px;
  gap: 8px;
}
.activity-list .execution-row {
  min-height: 66px;
  gap: 10px;
}
.run-label {
  min-width: 0;
  display: grid;
  gap: 3px;
  font-size: 13.5px;
  font-weight: 500;
}
.run-label small,
.execution-row time {
  color: var(--dim);
  font-size: 12px;
  font-weight: 400;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}
.run-notice {
  display: flex;
  align-items: flex-start;
  gap: 7px;
  color: var(--sub);
}
.run-notice svg {
  flex: none;
  color: var(--info, var(--accent));
}
.run-actions {
  justify-content: flex-end;
}
.execution-tabs {
  gap: 4px;
}
.execution-tabs button {
  padding: 3px 7px;
  min-height: 22px;
  font-size: 12px;
}
.execution-filters select {
  max-width: min(100%, 205px);
}
.execution-filters input.grow {
  min-width: min(100%, 170px);
}
@container (max-width:490px) {
  .activity-list .execution-row {
    flex-wrap: wrap;
    gap: 5px;
  }
  .run-label {
    flex-basis: calc(100% - 32px);
  }
  .execution-row .run-state {
    margin-left: 22px;
  }
}

.activity {
  flex: 1 1 0;
  min-height: 0;
  gap: 14px;
}
.activity > .filter-set {
  flex: none;
}
.activity-results {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  grid-auto-rows: max-content;
  gap: 12px;
  align-content: start;
}
@media (max-height: 680px) {
  .activity {
    gap: 8px;
  }
  .activity > .filter-set {
    padding: 8px 10px;
    gap: 6px;
  }
  .filter-set.filter-set > .bar:last-child {
    padding-top: 4px;
  }
}
.filter-set {
  gap: 10px;
  min-width: 0;
}
.filter-set .activity-filters {
  gap: 8px;
}
.activity .activity-filters select {
  min-width: 0;
  max-width: min(180px, 100%);
}
.filter-set .activity-filters > svg {
  color: var(--dim);
}
.filter-set > .bar:last-child {
  border-top: 1px solid var(--edge);
  padding-top: 8px;
}
.filter-set > .bar:last-child small {
  min-width: min(100%, 160px);
  line-height: 1.55;
}
.execution-tabs button {
  min-height: 30px;
  padding-inline: 9px;
}
.log-levels button {
  height: 34px;
}
.activity-list summary {
  padding-block: 14px;
  gap: 10px;
}
.activity-list summary:hover .log-arrow,
.activity-list details[open] .log-arrow {
  color: var(--accent);
}
.activity-list summary:focus-visible {
  outline: 2px solid var(--accent);
  border-radius: 6px;
  outline-offset: 1px;
}
.activity-list .activity-icon {
  width: 18px;
  height: 18px;
  align-self: flex-start;
  margin-top: 2px;
}
.activity-list .activity-kind {
  font-weight: 550;
}
.activity-list .activity-heading .grow {
  font-weight: 500;
}
.activity-list details[open] .activity-expanded {
  padding: 12px;
  margin-bottom: 12px;
  border-radius: 8px;
  background: var(--page);
}
.activity-expanded .copy-entry {
  align-self: flex-end;
}
.call-history .call-row {
  gap: 10px;
  padding-block: 14px 4px;
}
.call-history .provider-mark {
  width: 20px;
  height: 20px;
}
.call-row .call-model {
  min-width: min(100%, 130px);
  overflow-wrap: anywhere;
}
.call-row .call-state {
  display: inline-flex;
  gap: 5px;
  align-items: center;
  font-weight: 500;
}
.call-state:before {
  content: "";
  width: 6px;
  height: 6px;
  background: currentColor;
  border-radius: 50%;
}
.call-detail {
  background: var(--page);
  border-radius: 8px;
  padding: 9px 12px;
  align-items: flex-start;
}
.call-detail .trace {
  min-width: min(100%, 200px);
  font-variant-numeric: tabular-nums;
}
.call-detail button {
  margin-left: auto;
}
@container (max-width:600px) {
  .activity-filters input[type="search"] {
    flex-basis: calc(100% - 28px);
    min-width: 0;
  }
  .activity .activity-filters select {
    flex: 1 1 110px;
    max-width: 100%;
  }
  .activity-list .activity-heading time {
    flex-basis: 100%;
  }
}
</style>
