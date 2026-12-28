<script setup lang="ts">
import {
  visibleAccounts as boxes,
  viewLabel,
  viewKeys as scope,
  globalAccountsLabel,
} from "../../shared/composables/mailboxScope";
import MailBadge from "../../shared/icons/MailBadge.vue";
import SegmentGroup from "../../shared/ui/SegmentGroup.vue";
// 与收件箱共用邮箱范围。复核不会自动解除风险拦截。@author Andersen
import StatusLabel from "../../shared/ui/StatusLabel.vue";
import { computed, ref, shallowRef, watch } from "vue";
import {
  Check,
  RotateCcw,
  ShieldAlert,
  ShieldCheck,
  ShieldOff,
  History,
  ChartNoAxesColumn,
  RefreshCw,
  Eye,
  ChevronLeft,
  ChevronRight,
  Settings,
} from "lucide-vue-next";
import { call, t, date, type Key, type Row } from "../../bridge";
import SandboxHelp from "./SandboxHelp.vue";
import Protection from "../settings/Protection.vue";
import ImageRules from "../mail/ImageRules.vue";
type Entry = Key & {
  title: string;
  status: string;
  from: string;
  reason: string;
  time: number;
  items: {
    host: string;
    kind: string;
    count: number;
    resource?: string;
    image: boolean;
  }[];
};
type Results = {
  counts: number[];
  rows: Entry[];
  total: number;
  history: { time: number; title: string; stage: string; blocked: boolean }[];
  senders: Record<string, string> | null;
};
const props = defineProps<{
  query: string;
  version: number;
  start: "review" | "trust";
}>();
const emit = defineEmits<{ open: [row: Row]; settings: [] }>();
const tab = ref<string>(props.start),
  owner = ref(""),
  offset = ref(0),
  selected = ref<number[]>([]),
  batchPreview = ref(false),
  sender = ref(""),
  loading = ref(false),
  loadError = ref(""),
  busy = ref(false);
const data = shallowRef<Results>();
const tabs = computed(
  () =>
    [
      ["review", t("风险邮件", "Risky mail"), ShieldAlert],
      ["content", t("受限内容", "Restricted content"), ShieldOff],
      ["history", t("拦截记录", "History"), History],
      ["trust", t("信任管理", "Trust"), ShieldCheck],
      ["stats", t("安全统计", "Statistics"), ChartNoAxesColumn],
    ] as const,
);
const risk = computed(() => ["review", "ack", "released"].includes(tab.value));
const labels = computed(() => [
  t("已检查", "Checked"),
  t("待复核", "Pending"),
  t("受限内容", "Restricted"),
  t("已恢复", "Released"),
  t("已知晓", "Acknowledged"),
  t("含图片", "With images"),
  t("含二维码", "With QR codes"),
  t("AI 检查", "AI checks"),
]);
let generation = 0;
async function load(batch = false) {
  const seq = ++generation;
  loading.value = true;
  loadError.value = "";
  try {
    const result = await call<Results>("security", {
      action: "list",
      owner: owner.value,
      tab: tab.value,
      query: props.query.trim(),
      offset: batch ? 0 : offset.value,
      batch,
    });
    if (seq !== generation) return;
    if (!batch && offset.value && offset.value >= result.total) {
      offset.value = 0;
      return;
    }
    batchPreview.value = batch && result.rows.length > 0;
    selected.value = batchPreview.value ? result.rows.map((_, i) => i) : [];
    data.value = result;
  } catch (e) {
    if (seq !== generation) return;
    loadError.value =
      typeof e === "string" && e
        ? e
        : t("暂时无法读取安全记录。", "Security records unavailable.");
    data.value = undefined;
  } finally {
    if (seq === generation) loading.value = false;
  }
}
// 跨页操作只拉取一批供逐封核对，不执行复核；完成后始终回到普通分页。
async function previewBatch(batch: boolean) {
  if (busy.value) return;
  busy.value = true;
  try {
    await load(batch);
  } finally {
    busy.value = false;
  }
}
function clearSelection() {
  if (batchPreview.value) return previewBatch(false);
  selected.value = [];
}
watch(boxes, () => {
  // 单邮箱不保留隐藏的局部筛选，恢复多选后继续跟随主视图。
  if (
    boxes.value.length <= 1 ||
    !boxes.value.some((a) => a.key === owner.value)
  )
    owner.value = "";
});
watch(
  [tab, owner, () => props.query, scope],
  () => {
    offset.value = 0;
  },
  { flush: "sync" },
);
watch(
  [tab, owner, offset, () => props.query, () => props.version, scope],
  (_, prev, clean) => {
    generation++;
    data.value = undefined;
    loading.value = true;
    loadError.value = "";
    const timer = setTimeout(
      () => load(),
      prev[3] !== props.query && props.query ? 150 : 0,
    );
    clean(() => {
      clearTimeout(timer);
      generation++;
    });
  },
  { immediate: true },
);
async function modify(p: object) {
  if (busy.value) return;
  busy.value = true;
  try {
    await call("security", p);
    await load();
  } finally {
    busy.value = false;
  }
}
async function changeSender(rule: string, key = sender.value.trim()) {
  if (!key || busy.value) return;
  await modify({ action: "senders", rule, key });
  if (rule !== "remove" && sender.value.trim() === key) sender.value = "";
}
function review(mode: string, indices?: number[]) {
  const keys = (indices ?? selected.value).map((i) => {
    const { owner, id } = data.value!.rows[i];
    return { owner, id };
  });
  return modify({
    action: "review",
    mode,
    keys,
    owner: owner.value,
    query: props.query.trim(),
    group: !indices,
    batch: batchPreview.value && !indices,
    total: data.value?.total,
  });
}
async function open({ id, owner }: Key) {
  emit("open", await call<Row>("security", { action: "open", id, owner }));
}
</script>
<template>
  <div class="stack grow security-center" :aria-busy="busy || loading">
    <section class="stack settings security-filters">
      <div class="bar wrap">
        <h2 class="bar grow">
          <ShieldCheck aria-hidden="true" />{{ t("安全中心", "Security") }}
        </h2>
        <select
          v-if="tab !== 'trust' && boxes.length > 1"
          v-model="owner"
          :aria-label="t('邮箱范围', 'Scope')"
        >
          <option value="">{{ viewLabel }}</option>
          <option
            v-for="a in boxes"
            :data-mailbox="a.key"
            :key="a.key"
            :value="a.key"
          >
            {{ a.email }}
          </option>
        </select>
        <small
          v-else-if="tab === 'trust'"
          class="ellipsis"
          :title="globalAccountsLabel()"
          >{{ globalAccountsLabel() }}</small
        >
        <small v-else class="bar scope-address" :title="viewLabel">
          <MailBadge v-if="boxes.length" :account="boxes[0]" :size="16" />
          <span class="ellipsis">{{ viewLabel }}</span>
        </small>
        <button
          :title="t('刷新', 'Refresh')"
          :disabled="busy || loading"
          @click="load()"
        >
          <RefreshCw />
        </button>
        <SandboxHelp />
        <button @click="emit('settings')">
          <Settings />{{ t("安全防护", "Content security") }}
        </button>
      </div>
      <SegmentGroup
        class="bar subnav wrap"
        :aria-label="t('安全中心', 'Security')"
      >
        <button
          v-for="[key, label, icon] in tabs"
          :key="key"
          :data-security="key"
          :aria-pressed="tab === key || (key === 'review' && risk)"
          :class="{ active: tab === key || (key === 'review' && risk) }"
          @click="tab = key"
        >
          <component :is="icon" />{{ label }}
        </button>
      </SegmentGroup>
      <SegmentGroup
        class="bar wrap review-tabs"
        :aria-label="t('复核状态', 'Review status')"
        v-if="data && risk"
      >
        <button
          v-for="[key, index] in [
            ['review', 1],
            ['ack', 4],
            ['released', 3],
          ] as const"
          :class="{ active: tab === key }"
          :aria-pressed="tab === key"
          :key="key"
          @click="tab = key"
        >
          {{ labels[index] }} · {{ data.counts[index] }}
        </button>
      </SegmentGroup>
      <div
        v-if="data && risk && tab !== 'released' && data.rows.length"
        class="bar wrap review-actions"
      >
        <label class="bar"
          ><input
            type="checkbox"
            :checked="selected.length === data.rows.length"
            :indeterminate="
              !!selected.length && selected.length < data.rows.length
            "
            :disabled="busy"
            @change="
              selected =
                selected.length === data.rows.length
                  ? []
                  : data.rows.map((_, i) => i)
            "
          />{{
            batchPreview
              ? t("本批全选", "Select batch")
              : t("本页全选", "Select page")
          }}</label
        >
        <button
          v-if="!batchPreview && data.total > 50"
          data-review-preview
          class="outline"
          :disabled="busy"
          @click="previewBatch(true)"
        >
          {{
            data.total > 100
              ? t("选择前 100 封", "Select first 100")
              : t("全选筛选结果", "Select all results")
          }}
          · {{ data.total }}
        </button>
        <button
          class="outline"
          :disabled="!selected.length || busy"
          @click="review(tab === 'review' ? 'ack' : 'reopen')"
        >
          {{
            tab === "review"
              ? t("标记已知晓", "Acknowledge")
              : t("重新复核", "Reopen")
          }}
          · {{ selected.length }}
        </button>
        <button
          v-if="selected.length || batchPreview"
          :disabled="busy"
          @click="clearSelection"
        >
          {{ t("取消选择", "Clear selection") }}
        </button>
        <small>{{
          t("知晓后仍保留拦截。", "Acknowledging keeps protection active.")
        }}</small>
      </div>
    </section>
    <div
      class="scroll security-results"
      :key="JSON.stringify([tab, owner, query, scope, offset, batchPreview])"
    >
      <section class="stack settings">
        <div v-if="loadError" role="alert" class="bar banner wrap">
          <ShieldAlert /><span class="grow">{{ loadError }}</span>
          <button @click="load()"><RefreshCw />{{ t("重试", "Retry") }}</button>
        </div>
        <small v-else-if="loading && !data" role="status">{{
          t("正在读取安全记录…", "Loading security records…")
        }}</small>
        <template v-if="data"
          ><div v-if="tab === 'content'" class="bar content-ready">
            <b>{{ t("受限来源", "Restricted sources") }} · {{ data.total }}</b
            ><small>{{
              t(
                "普通图片可按邮件或发件人授权。",
                "Manage regular images by message or sender.",
              )
            }}</small>
          </div>
          <div class="metrics" v-if="tab === 'stats'">
            <div v-for="(n, i) in data.counts" class="panel stack">
              <small>{{ labels[i] }}</small><StatusLabel
                as="strong"
                :tone="
                  i === 1 && n
                    ? 'warning'
                    : i === 3
                      ? 'success'
                      : [2, 5, 6, 7].includes(i)
                        ? 'info'
                        : undefined
                "
                >{{ n }}</StatusLabel
              >
            </div>
          </div>
          <template v-else-if="tab === 'trust'">
            <h3>{{ t("发件人规则", "Sender rules") }}</h3>
            <small>{{
              t(
                "名单适用于本机所有邮箱，由「邮件安全检测」检查。白名单仅跳过垃圾邮件分类，风险检测仍会执行。黑名单优先。",
                "Mail safety checks these rules for all accounts. Trusted senders skip only junk classification. Blocked senders take priority.",
              )
            }}</small>
            <div class="bar wrap">
              <input
                v-model="sender"
                :aria-label="
                  t('完整邮箱地址或精确域名', 'Email address or exact domain')
                "
                class="grow"
                :placeholder="
                  t('完整邮箱地址或精确域名', 'Email address or exact domain')
                "
              /><button
                :disabled="busy || !sender.trim()"
                @click="changeSender('Trust')"
              >
                {{ t("加入白名单", "Trust") }}</button
              ><button
                :disabled="busy || !sender.trim()"
                @click="changeSender('Block')"
              >
                {{ t("加入黑名单", "Block") }}
              </button>
            </div>
            <div class="bar panel" v-for="(rule, key) in data.senders ?? {}">
              <b class="grow ellipsis" :title="String(key)">{{
                key
              }}</b><StatusLabel
                :tone="rule === 'Trust' ? 'success' : 'warning'"
                >{{
                  rule === "Trust"
                    ? t("白名单", "Trusted")
                    : t("黑名单", "Blocked")
                }}</StatusLabel
              ><button
                :disabled="busy"
                @click="changeSender('remove', String(key))"
              >
                {{ t("移除", "Remove") }}
              </button>
            </div>
            <Protection page="safety" section="rules" />
          </template>
          <template v-else-if="tab === 'history'">
            <h3>{{ t("近期拦截与恢复", "Recent checks and releases") }}</h3>
            <div class="panel bar" v-for="event in data.history">
              <ShieldAlert
                v-if="event.blocked"
                data-status="warning"
              /><ShieldCheck v-else data-status="info" /><b
                class="ellipsis grow"
                :title="event.title"
                >{{ event.title }}</b
              ><StatusLabel :tone="event.blocked ? 'warning' : 'info'">{{
                event.stage
              }}</StatusLabel
              ><small>{{ date(event.time) }}</small>
            </div>
            <small v-if="!data.history.length">{{
              t("暂无拦截记录", "No blocked items")
            }}</small>
            <Protection page="safety" section="events" />
          </template>
          <template v-else>
            <div
              v-if="batchPreview"
              role="status"
              class="panel stack batch-summary"
            >
              <b
                >{{ t("本批已选", "Selected") }} {{ selected.length }} /
                {{ data.total }} ·
                {{ t("操作后剩余", "Remaining after review") }}
                {{ data.total - selected.length }}</b
              >
              <small>{{
                t(
                  "按时间从新到旧列出本批邮件，可逐封取消。每次最多处理 100 封，其余邮件需另行选择并确认。",
                  "Newest messages first. Deselect individual messages as needed. Each batch of up to 100 requires separate selection and confirmation.",
                )
              }}</small>
            </div>
            <article
              class="panel stack"
              v-for="(m, i) in data.rows"
              :key="JSON.stringify([m.owner, m.id])"
            >
              <div class="bar">
                <input
                  v-if="risk && tab !== 'released'"
                  type="checkbox"
                  :aria-label="m.title"
                  :disabled="busy"
                  v-model="selected"
                  :value="i"
                /><b class="grow ellipsis" :title="m.title">{{ m.title }}</b
                ><StatusLabel
                  as="small"
                  v-if="m.status !== 'normal'"
                  :tone="
                    m.status === 'review'
                      ? 'warning'
                      : m.status === 'released'
                        ? 'success'
                        : 'sub'
                  "
                  >{{
                    m.status === "review"
                      ? t("待复核", "Review")
                      : m.status === "released"
                        ? t("已恢复", "Released")
                        : t("已知晓 · 仍拦截", "Acknowledged · Blocked")
                  }}</StatusLabel
                ><small>{{ date(m.time) }}</small>
              </div>
              <small
                >{{ m.from }} ·
                {{ boxes.find((a) => a.key === m.owner)?.email }}</small
              >
              <span v-if="m.reason">{{ m.reason }}</span>
              <div v-if="tab === 'content'" class="stack">
                <div class="bar wrap" v-for="item in m.items">
                  <span class="grow"
                    >{{ item.kind }} · {{ item.host }} × {{ item.count }}</span
                  >
                  <ImageRules
                    v-if="
                      item.image ||
                      ['link', 'attachment', 'tracker'].includes(
                        item.resource || '',
                      )
                    "
                    :resource="item.resource"
                    :host="item.host"
                    :mail="m"
                    :blocked="['review', 'ack'].includes(m.status)"
                  />
                </div>
              </div>
              <div class="bar wrap">
                <button class="outline" @click="open(m)">
                  <Eye />{{ t("查看邮件", "View message") }}
                </button>
                <button
                  v-if="risk && (m.status === 'review' || m.status === 'ack')"
                  class="outline"
                  :disabled="busy"
                  :title="
                    m.status === 'review'
                      ? t(
                          '仅收起本封提醒，继续拦截风险，不更改已读状态或名单',
                          'Dismiss only this alert. Keep blocking and preserve read status and sender rules.',
                        )
                      : t(
                          '将本封邮件移回待复核列表',
                          'Move this message back to review',
                        )
                  "
                  @click="review(m.status === 'review' ? 'ack' : 'reopen', [i])"
                >
                  <Check v-if="m.status === 'review'" /><RotateCcw v-else />
                  {{
                    m.status === "review"
                      ? t("我知道了", "Acknowledge")
                      : t("重新提醒", "Reopen")
                  }}
                </button>
                <button
                  v-if="risk"
                  :disabled="busy"
                  @click="
                    review(tab === 'released' ? 'restore' : 'release', [i])
                  "
                >
                  <ShieldAlert v-if="tab === 'released'" /><ShieldCheck
                    v-else
                  />
                  {{
                    tab === "released"
                      ? t("重新拦截", "Reinstate")
                      : t("解除限制", "Release")
                  }}
                </button>
              </div>
            </article>
            <small v-if="!data.total">{{
              t("没有符合条件的邮件", "No matching messages")
            }}</small>
            <div class="bar" v-if="!batchPreview && data.total > 50">
              <button
                :title="t('上一页', 'Previous page')"
                :disabled="!offset"
                @click="offset -= 50"
              >
                <ChevronLeft /></button
              >{{ offset + 1 }}–{{ offset + data.rows.length }} / {{ data.total
              }}<button
                :title="t('下一页', 'Next page')"
                :disabled="offset + 50 >= data.total"
                @click="offset += 50"
              >
                <ChevronRight />
              </button>
            </div>
          </template>
        </template>
      </section>
    </div>
  </div>
</template>
<style scoped>
.metrics {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(145px, 1fr));
  gap: 12px;
}
.scope-address {
  min-width: 0;
  max-width: min(240px, 32%);
}
.security-center select {
  width: auto;
  max-width: 240px;
}
.security-center article.panel {
  overflow-wrap: anywhere;
  gap: var(--space-sm);
}
.security-center article > .bar:last-child {
  border-top: 1px solid var(--edge);
  padding-top: var(--space-sm);
}
.security-center h2 svg {
  width: 24px;
  height: 24px;
  color: var(--accent);
}
.metrics strong {
  font-variant-numeric: tabular-nums;
  font-size: 26px;
  letter-spacing: -0.03em;
}
.security-center .panel {
  border-radius: 14px;
  padding: var(--space-lg);
}
.security-center article:focus-within {
  border-color: var(--accent);
}

.security-center {
  container-type: inline-size;
  gap: 0;
}
.security-filters {
  flex: none;
  margin-block: 0;
  padding-bottom: 12px;
  gap: 9px;
  border-bottom: 1px solid var(--edge);
}
.security-filters h2 {
  margin: 0;
  white-space: nowrap;
}
.security-filters .subnav,
.security-filters .review-tabs,
.security-filters .review-actions {
  flex-wrap: nowrap;
  overflow-x: auto;
  scrollbar-width: thin;
  white-space: nowrap;
}
.security-filters :is(.subnav, .review-tabs, .review-actions) > * {
  flex: none;
}
.security-results > .settings {
  padding-top: 14px;
}
@container (max-width:630px) {
  .security-filters {
    padding: 8px 10px;
    gap: 5px;
  }
  .security-filters .subnav button,
  .security-filters .review-actions button {
    padding-inline: 6px;
    gap: 3px;
  }
  .security-filters .subnav,
  .security-filters .review-actions {
    gap: 4px;
  }
  .security-filters h2 {
    font-size: 16px;
  }
  .security-filters select {
    max-width: 32%;
    min-width: 90px;
  }
  .security-filters > .bar:first-child {
    gap: 4px;
  }
  .security-filters .subnav button svg {
    display: none;
  }
  .security-results > .settings {
    padding: 10px;
  }
}
@media (max-height: 710px) {
  .security-filters {
    padding-block: 6px;
    gap: 4px;
  }
  .security-filters .subnav {
    padding-bottom: 3px;
  }
  .security-filters .subnav button,
  .security-filters .review-tabs button,
  .security-filters .review-actions button {
    min-height: 28px;
    padding-block: 3px;
  }
}
</style>
