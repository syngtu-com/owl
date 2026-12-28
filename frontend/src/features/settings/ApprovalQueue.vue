<script setup lang="ts">
// 待审批记录只在用户打开或刷新本页时读取。@author Andersen
import { computed, ref, onMounted } from "vue";
import {
  X,
  Check,
  ShieldCheck,
  Clock3,
  Mail,
  CheckCircle2,
} from "lucide-vue-next";
import { t, call } from "../../bridge";
import ReadFailure from "./ReadFailure.vue";
import Controls from "./Controls.vue";
// 分组由 Rust 宿主生成，仅用于禁用跨组勾选，不作为授权依据。
type Ticket = {
  label: string;
  target: string;
  requested: string;
  id: string;
  account: string;
  run: string;
  origin: string;
  group: string;
};
const selectedTickets = ref<string[]>([]),
  resolving = ref(false);
const selectedGroup = computed(
  () =>
    tickets.value.find((item) => selectedTickets.value.includes(item.id))
      ?.group,
);

const tickets = ref<Ticket[]>([]);
const failed = ref(false);
const ready = ref(false);
const revision = ref(0);
// 重新读取已提交的队列，避免立即重复响应同一批审批。
async function load() {
  ready.value = false;
  selectedTickets.value = [];
  failed.value = false;
  try {
    tickets.value = await call<Ticket[]>("config", { page: "approvals" });
  } catch (e) {
    tickets.value = [];
    failed.value = true;
    throw e;
  }
  ready.value = true;
  revision.value++;
}
onMounted(load);
// 只处理用户显式选择的请求。已提交的操作不能重试，失败后也重新读取待办。
async function approve(ids: string[], value: boolean) {
  if (resolving.value || !ids.length) return;
  resolving.value = true;
  try {
    await call("approve", { ids: [...ids], value });
  } finally {
    try {
      await load();
    } finally {
      resolving.value = false;
    }
  }
}
</script>
<template>
  <ReadFailure v-if="failed" @retry="load" />
  <template v-if="ready">
    <div class="bar wrap approval-heading">
      <ShieldCheck />
      <h3 class="grow">{{ t("待审批请求", "Pending approvals") }}</h3>
      <span v-if="tickets.length">{{ tickets.length }}</span>
    </div>
    <div
      v-if="tickets.length"
      class="bar wrap approval-batch"
      :class="{ selecting: selectedTickets.length }"
    >
      <small class="grow" v-if="!selectedTickets.length">{{
        t(
          "可勾选同一邮箱的同类请求，批量处理。待审批任务保留 7 天。",
          "Select matching requests for one mailbox. Requests expire after 7 days.",
        )
      }}</small>
      <template v-else>
        <small role="status" class="grow">{{
          t(
            "已选 " + selectedTickets.length + " 项",
            selectedTickets.length + " selected",
          )
        }}</small>
        <button :disabled="resolving" @click="selectedTickets = []">
          {{ t("取消选择", "Clear selection") }}
        </button>
        <button :disabled="resolving" @click="approve(selectedTickets, false)">
          <X />{{ t("拒绝所选", "Deny selected") }}
        </button>
        <button
          class="primary"
          :disabled="resolving"
          @click="approve(selectedTickets, true)"
        >
          <Check />{{ t("仅本次允许所选", "Allow selected once") }}
        </button>
      </template>
    </div>
  </template>
  <div
    v-if="ready"
    class="stack approval-results pinned-results"
    role="region"
    tabindex="0"
    :aria-label="t('审批与记录', 'Approvals and history')"
  >
    <div v-if="!tickets.length" class="panel bar approval-empty">
      <CheckCircle2 /><small>{{
        t("暂无待审批请求", "No pending requests")
      }}</small>
    </div>
    <div
      class="panel stack ticket"
      :class="{ checked: selectedTickets.includes(item.id) }"
      v-for="item in tickets"
      :key="item.id"
    >
      <label class="bar wrap ticket-head">
        <input
          type="checkbox"
          :aria-label="item.label + ' · ' + item.target"
          v-model="selectedTickets"
          :value="item.id"
          :disabled="
            resolving ||
            (selectedGroup !== undefined && item.group !== selectedGroup)
          "
        /><b class="grow">{{ item.label }} · {{ item.target }}</b
        ><small class="bar ticket-origin"><Clock3 />{{ item.origin }}</small>
      </label>
      <div class="bar wrap ticket-meta">
        <Mail /><small class="grow">{{ item.account }}</small
        ><small>{{ t("运行编号", "Run") }} {{ item.run }}</small>
      </div>
      <span class="request-body">{{ item.requested }}</span>
      <div class="bar wrap ticket-actions">
        <div class="grow" />
        <button :disabled="resolving" @click="approve([item.id], false)">
          <X />{{ t("拒绝", "Deny") }}</button
        ><button
          class="primary"
          :disabled="resolving"
          @click="approve([item.id], true)"
        >
          <Check />{{ t("仅本次允许", "Allow once") }}
        </button>
      </div>
    </div>
    <Controls :key="revision" view="audit" />
  </div>
</template>
<style scoped>
.ticket {
  overflow-wrap: anywhere;
}
.ticket .grow {
  min-width: 0;
}

.approval-heading {
  gap: 8px;
}
.approval-heading svg {
  color: var(--accent);
}
.approval-heading span {
  color: var(--sub);
  font-variant-numeric: tabular-nums;
}
.approval-empty {
  justify-content: center;
  min-height: 72px;
}
.approval-empty svg {
  color: var(--success);
}
/* 预留批量按钮高度，让首次勾选不把鼠标下的请求推走。 */
.approval-batch {
  min-height: 34px;
}
.approval-results > * {
  flex: none;
}
.approval-batch.selecting small {
  color: var(--accent);
  font-weight: 500;
}
.ticket {
  gap: 10px;
}
.ticket.checked {
  border-color: var(--accent);
}
.ticket .ticket-head {
  display: flex;
  cursor: pointer;
  gap: 8px;
  min-height: 24px;
}
.ticket-head b {
  font-size: 14px;
  font-weight: 550;
}
.ticket .ticket-origin {
  gap: 4px;
  color: var(--star);
}
.ticket-meta {
  color: var(--sub);
  gap: 6px;
  user-select: text;
}
.ticket .ticket-meta svg,
.ticket .ticket-origin svg {
  width: 14px;
  height: 14px;
}
.request-body {
  padding: 10px 12px;
  line-height: 1.55;
  background: var(--field);
  border-radius: 8px;
  white-space: pre-wrap;
  user-select: text;
}
.ticket-actions {
  justify-content: flex-end;
}
@container (max-width:520px) {
  .ticket .ticket-head .grow,
  .ticket-meta .grow {
    flex-basis: calc(100% - 28px);
  }
  .ticket-meta > small:last-child,
  .ticket-origin {
    margin-left: 22px;
  }
}
</style>
