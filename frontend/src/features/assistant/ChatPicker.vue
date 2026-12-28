<script setup lang="ts">
import { viewKeys, viewLabel } from "../../shared/composables/mailboxScope";
// 搜索只返回可见范围的邮件标识和标题。勾选不读取正文或调用模型。@author Andersen
import { ref, onMounted, onBeforeUnmount, watch, computed } from "vue";
import { focusRow } from "../workspace/rowFocus";
import Toggle from "../../shared/ui/Toggle.vue";
import { Search, Check, Square, CheckSquare, RefreshCw } from "lucide-vue-next";
import { call, initial, t, date } from "../../bridge";
import type { ChatMail } from "../../platform/dock";
const props = defineProps<{
  bound: ChatMail[];
  busy: boolean;
  inSettings?: boolean;
}>();
const emit = defineEmits<{ toggle: [ChatMail]; done: []; demand: [boolean] }>();
const results = ref<HTMLElement>();
// 与会话历史保持一致。上移回到搜索，Esc 优先清除筛选，保留已关联邮件。
function pickerKeys(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229 || event.defaultPrevented)
    return;
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    if (event.repeat) return;
    if (!query.value) return emit("done");
    query.value = "";
    input.value?.focus({ preventScroll: true });
    return;
  }
  focusRow(event, results.value, ".pick-mail:enabled", input.value);
}
const query = ref(""),
  input = ref<HTMLInputElement>(),
  rows = ref<ChatMail[]>([]),
  loading = ref(false),
  loadError = ref(""),
  total = ref(0),
  limit = ref(20);
const accounts = computed(
  () => new Map(initial.value?.accounts.map((a) => [a.key, a.email])),
);
const checked = (r: ChatMail) =>
  props.bound.some((v) => r.id === v.id && r.owner === v.owner);
let timer = 0,
  seq = 0;
async function search(id: number) {
  try {
    const result = await call<{
      rows: ChatMail[];
      total: number;
      limit: number;
    }>("config", { page: "chatPicker", query: query.value });
    if (seq !== id) return;
    rows.value = result.rows;
    total.value = result.total;
    limit.value = result.limit;
  } catch (e) {
    if (seq === id) {
      loadError.value =
        typeof e === "string" && e
          ? e
          : t("暂时无法读取邮件", "Couldn’t load mail");
    }
  } finally {
    if (seq === id) loading.value = false;
  }
}
function refresh() {
  clearTimeout(timer);
  const id = ++seq;
  loading.value = true;
  loadError.value = "";
  rows.value = [];
  total.value = 0;
  timer = window.setTimeout(() => search(id), query.value ? 140 : 0);
}
// 邮箱范围变更时立即撤下旧搜索结果，并使在途查询失效。
watch([query, viewKeys], refresh);
onMounted(() => {
  input.value?.focus();
  refresh();
});
onBeforeUnmount(() => {
  seq++;
  clearTimeout(timer);
});
</script>
<template>
  <section
    class="stack grow chat-picker"
    :aria-label="t('关联邮件', 'Link mail')"
    @keydown.esc.stop="pickerKeys"
  >
    <div class="bar">
      <Search /><input
        ref="input"
        @keydown.down="pickerKeys"
        type="search"
        :aria-label="t('搜索邮件', 'Search mail')"
        class="grow"
        :placeholder="t('搜索邮件', 'Search mail')"
        maxlength="256"
        v-model="query"
      /><small>{{ bound.length }}/{{ limit }}</small
      ><button class="primary" @click="emit('done')">
        <Check />{{ t("完成", "Done") }}
      </button>
    </div>
    <small class="ellipsis" :title="viewLabel"
      >{{ t("查找范围 · ", "Search in · ") }}{{ viewLabel }}</small
    >
    <label class="demand"
      ><span class="grow"
        >{{ t("按需读取 · 所有会话", "On-demand reading · All chats")
        }}<small>{{
          initial?.onDemand
            ? t(
                "普通提问由模型按需请求邮件，仍需读取授权。",
                "The model requests mail as needed. Permission is required.",
              )
            : t(
                "普通提问直接附带已获授权的邮件内容。",
                "Questions include permitted email content.",
              )
        }}</small></span
      >
      <Toggle
        :label="t('对话按需读取', 'Read on demand')"
        :model-value="!!initial?.onDemand"
        :disabled="busy || inSettings"
        @update:model-value="emit('demand', $event)"
    /></label>
    <div ref="results" class="grow results" :aria-busy="loading">
      <small v-if="loading">{{ t("正在查找…", "Searching…") }}</small>
      <div v-else-if="loadError" role="status" class="bar search-failure">
        <small class="grow">{{ loadError }}</small>
        <button class="outline" @click="refresh">
          <RefreshCw />{{ t("重试", "Retry") }}
        </button>
      </div>
      <small v-else-if="!rows.length">{{
        t("没有匹配的邮件", "No matching messages in the selected accounts")
      }}</small>
      <button
        v-for="m in rows"
        :key="JSON.stringify([m.owner, m.id])"
        class="pick-mail"
        @keydown="pickerKeys"
        :class="{ active: checked(m) }"
        :aria-pressed="checked(m)"
        :disabled="busy || (!checked(m) && bound.length >= limit)"
        :title="
          [m.sender, accounts.get(m.owner), m.title].filter(Boolean).join(' · ')
        "
        @click="emit('toggle', m)"
      >
        <CheckSquare v-if="checked(m)" /><Square v-else />
        <span class="grow"
          ><span class="ellipsis">{{ m.title }}</span
          ><small class="ellipsis"
            >{{ m.sender }} · {{ accounts.get(m.owner) }} ·
            {{ date(m.time!) }}</small
          ></span
        >
      </button>
      <small v-if="total > rows.length">{{
        t(
          "仅显示最近 100 封匹配邮件，请细化搜索。",
          "Showing the latest 100 matches. Refine your search.",
        )
      }}</small>
    </div>
  </section>
</template>
<style scoped>
.chat-picker {
  padding: var(--space-md);
  gap: var(--space-sm);
  min-height: 0;
}
.results {
  overflow: auto;
  min-height: 0;
  overscroll-behavior: contain;
}
.search-failure {
  padding: var(--space-sm);
}
small,
.pick-mail span {
  display: block;
}
.pick-mail {
  width: 100%;
  min-height: 55px;
  gap: 10px;
  text-align: left;
  padding: 6px 9px;
  line-height: 1.6;
  font-size: var(--body-size);
  justify-content: flex-start;
}
.pick-mail span.grow {
  min-width: 0;
}

.chat-picker > .bar {
  gap: 6px;
}
.chat-picker > .bar > svg {
  color: var(--dim);
}
.chat-picker > .bar small {
  font-variant-numeric: tabular-nums;
}
.chat-picker input[type="search"],
.chat-picker .primary {
  height: var(--control-height);
}
.chat-picker .demand {
  padding: 10px;
  border-radius: var(--radius-panel);
  border: 1px solid var(--edge);
  background: var(--list);
  font-size: var(--body-size);
  gap: 10px;
}
.demand small {
  font-size: var(--caption);
  margin-top: 4px;
  color: var(--sub);
}
.results .pick-mail > svg {
  color: var(--dim);
}
.results .pick-mail.active > svg {
  color: var(--accent);
}
.results .pick-mail small {
  font-size: var(--caption);
  color: var(--sub);
}
.results .pick-mail:not(.active) + .pick-mail:not(.active) {
  box-shadow: 0 -1px var(--edge);
}
.results > small {
  text-align: center;
  padding: 12px;
  line-height: 1.6;
}
@media (max-width: 1120px) {
  .work-area .chat-picker {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.4fr);
    grid-template-rows: auto minmax(0, 1fr);
  }
  .work-area .chat-picker .results {
    grid-column: 2;
    grid-row: 1 / -1;
  }
  .work-area .chat-picker .demand {
    align-self: start;
  }
}
.chat-picker .pick-mail .ellipsis {
  min-width: 0;
  white-space: nowrap;
}
.chat-picker .pick-mail:focus-visible {
  outline-offset: -2px;
}
.chat-picker .pick-mail span.grow {
  overflow: hidden;
}
</style>
