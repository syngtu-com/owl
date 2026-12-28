<script setup lang="ts">
// 仅传递页面主题、预设服务商和用户主动提交的问题。@author Andersen
import { computed, ref, watch, onBeforeUnmount, nextTick } from "vue";
import type { GuideState } from "../../platform/dock";
import {
  Search,
  Send,
  X,
  BookOpen,
  ArrowDownLeft,
  ChevronDown,
  ShieldCheck,
  Sparkles,
} from "lucide-vue-next";
import { initial, call, t, warn } from "../../bridge";
const props = defineProps<{ topic: string; provider?: string }>();
const emit = defineEmits<{ busy: [boolean] }>();
const preset = computed(() =>
  initial.value?.providers?.find((p) => p.id === props.provider),
);
// 展开状态只属于当前查询。折叠说明不会填入输入框或调用 AI。
const collapsed = ref(new Set<string>());
function toggleArticle(title: string) {
  if (!collapsed.value.delete(title)) collapsed.value.add(title);
}
const articles = ref<{ title: string; body: string }[]>([]);
const prompt = ref(""),
  query = ref(""),
  response = ref(""),
  ticket = ref(""),
  field = ref<HTMLInputElement>(),
  pane = ref<HTMLElement>();
let serial = 0;
function cancel() {
  serial++;
  if (ticket.value) {
    void call("stopGuide", { ticket: ticket.value }).catch(warn);
    ticket.value = "";
    emit("busy", false);
  }
}
async function lookup(text: string, ai = false) {
  const question = text.trim();
  if (ticket.value || (ai && (!initial.value?.canAskGuide || !question)))
    return;
  const n = ++serial;
  query.value = question;
  response.value = "";
  articles.value = [];
  collapsed.value.clear();
  if (pane.value) pane.value.scrollTop = 0;
  const ctx = { topic: props.topic, provider: preset.value?.id };
  if (ai) {
    ticket.value = crypto.randomUUID();
    emit("busy", true);
  }
  try {
    const list = await call<typeof articles.value>("guide", {
      ...ctx,
      query: question,
    });
    if (n !== serial) return;
    articles.value = list;
    if (ai) {
      const result = await call<{ answer: string }>("ask", {
        ...ctx,
        kind: "chat",
        guideTicket: ticket.value,
        prompt: question,
      });
      if (n === serial) response.value = result.answer;
    } else if (question && !list.length)
      response.value = t(
        "没有找到相关说明，请尝试更短的关键词。",
        "No results. Try shorter keywords.",
      );
  } catch (e) {
    if (n === serial) response.value = String(e);
  } finally {
    if (n === serial && ai) {
      ticket.value = "";
      emit("busy", false);
    }
  }
}
function reset(clear = true) {
  cancel();
  if (clear) prompt.value = "";
  void lookup("");
}
function pick(q: string) {
  prompt.value = q;
  void lookup(q);
  nextTick(() => field.value?.focus());
}
watch(
  () => [props.topic, props.provider],
  () => reset(false),
  { immediate: true },
);
onBeforeUnmount(cancel);
function stopPending() {
  if (!ticket.value) return false;
  reset(false);
  nextTick(() => field.value?.focus());
  return true;
}
// 跨窗口只恢复与当前页面和服务商一致的查询结果，绝不自动请求模型。
function snapshot(): GuideState {
  return {
    topic: props.topic,
    provider: props.provider,
    prompt: prompt.value,
    query: query.value,
    response: response.value,
    articles: articles.value,
  };
}
function restore(state: GuideState) {
  prompt.value = state.prompt;
  if (
    props.topic !== state.topic ||
    props.provider !== state.provider ||
    (!state.articles.length && !state.response)
  )
    return;
  cancel();
  query.value = state.query;
  response.value = state.response;
  collapsed.value.clear();
  articles.value = state.articles;
}
defineExpose({
  reset,
  stopPending,
  snapshot,
  restore,
  focus: () => field.value?.focus(),
});
</script>
<template>
  <section ref="pane" class="guide-body scroll stack">
    <div class="bar guide-context">
      <BookOpen />
      <small class="grow">{{
        query
          ? t("查找结果", "Results")
          : t("本地指南", "Local guide") + " · " + topic
      }}</small>
      <button v-if="query && !ticket" @click="reset()">
        <X />{{ t("返回推荐", "Suggestions") }}
      </button>
    </div>
    <div v-if="preset && !query" class="banner">
      {{ preset.name }} · {{ preset.hint }}
    </div>
    <small v-if="ticket" role="status"
      ><Sparkles /> {{ t("正在询问 AI…", "Asking AI…") }}</small
    >
    <div v-if="response" class="guide-response" role="status">
      {{ response }}
    </div>
    <section class="guide-entry" v-for="item in articles" :key="item.title">
      <div class="bar">
        <button
          class="disclosure"
          :aria-expanded="!collapsed.has(item.title)"
          :aria-label="
            (collapsed.has(item.title)
              ? t('展开说明', 'Show help')
              : t('收起说明', 'Hide help')) +
            ' · ' +
            item.title
          "
          @click="toggleArticle(item.title)"
        >
          <ChevronDown />
        </button>
        <button
          class="guide-title"
          :title="t('将这个问题填入下方输入框', 'Use this question')"
          :disabled="!!ticket"
          @click="pick(item.title)"
        >
          <span class="grow">{{ item.title }}</span><ArrowDownLeft
            aria-hidden="true"
          />
        </button>
      </div>
      <p v-show="!collapsed.has(item.title)">{{ item.body }}</p>
    </section>
  </section>
  <form class="stack guide-form" @submit.prevent="lookup(prompt)">
    <input
      ref="field"
      :aria-label="t('输入设置问题', 'Ask about settings')"
      autocomplete="off"
      v-model="prompt"
      maxlength="500"
      :disabled="!!ticket"
      :placeholder="t('输入设置问题…', 'Ask about settings…')"
    />
    <div class="bar">
      <button class="outline" :disabled="!!ticket">
        <Search />{{ t("本地查找", "Local search") }}
      </button>
      <button v-if="ticket" type="button" @click="reset(false)">
        <X />{{ t("停止", "Stop") }}
      </button>
      <button
        v-else
        type="button"
        class="primary"
        :disabled="!initial?.canAskGuide || !prompt.trim()"
        @click="lookup(prompt, true)"
      >
        <Send />{{ t("询问 AI", "Ask AI") }}
      </button>
    </div>
    <small class="guide-privacy"
      ><ShieldCheck /><span>{{
        initial?.canAskGuide
          ? t(
              "仅发送问题、页面类别和公开说明，可能计费。勿填凭据。",
              "Only the question, topic and public help are sent. Charges may apply. Avoid credentials.",
            )
          : t(
              "本地查找无需联网。启用模型与对话权限后可询问 AI。",
              "Search works offline. Enable a model and chat permissions to ask AI.",
            )
      }}</span></small
    >
  </form>
</template>
<style scoped>
.guide-body {
  padding: 12px;
  gap: 12px;
  overflow-wrap: anywhere;
  flex: 1;
  min-height: 0;
}
.guide-title {
  color: var(--accent);
  text-align: left;
  justify-content: flex-start;
  flex: 1;
  width: auto;
  height: auto;
  white-space: normal;
  padding: 4px;
}
.guide-body p,
.guide-response {
  white-space: pre-wrap;
  margin: 4px;
  line-height: 1.6;
  font-size: 13px;
}
.guide-form {
  border-top: 1px solid var(--line);
}
.guide-form .bar {
  justify-content: flex-end;
}

.guide-context {
  min-height: 29px;
  gap: 7px;
}
.guide-context > svg,
.guide-response svg {
  color: var(--accent);
}
.guide-context small {
  font-size: var(--body-size);
  font-weight: 600;
  color: var(--text);
}
.guide-context button {
  padding-inline: 5px;
}
.assistant .guide-body .guide-entry {
  padding: 6px 8px;
  border-radius: var(--radius-panel);
  background: var(--list);
}
.guide-entry > .bar {
  align-items: flex-start;
  gap: 0;
}
.guide-entry .disclosure {
  height: 30px;
  width: 25px;
  padding: 3px;
  color: var(--sub);
  flex: none;
}
.disclosure[aria-expanded="false"] svg {
  transform: rotate(-90deg);
}
.assistant .guide-entry .guide-title {
  color: var(--text);
  padding: 5px;
  min-height: 30px;
  min-width: 0;
  font-size: var(--body-size);
  white-space: normal;
  line-height: 1.5;
}
.guide-title svg {
  width: 14px;
  height: 14px;
  color: var(--dim);
}
.assistant .guide-entry .guide-title:hover,
.guide-title:hover svg {
  color: var(--accent);
}
.assistant .guide-entry p {
  margin: 4px 6px 6px;
  white-space: pre-wrap;
}
.assistant .guide-form {
  padding: 11px;
  gap: 8px;
  background: var(--list);
}
.guide-form input,
.guide-form button {
  min-height: var(--control-height);
}
.guide-form button {
  flex: 1 1 auto;
}
.guide-privacy {
  display: flex;
  gap: 6px;
  align-items: flex-start;
  font-size: var(--caption);
  line-height: 1.55;
  color: var(--sub);
}
.guide-privacy svg {
  width: 14px;
  height: 14px;
  margin-top: 2px;
}
.guide-response {
  background: var(--selected);
  color: var(--text);
  border-radius: var(--radius-control);
  padding: 10px 12px;
  margin: 0;
}
.guide-body > * {
  flex-shrink: 0;
}
@media (max-width: 1120px) {
  .work-area .guide-form {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 5px 8px;
    padding: 7px 10px;
  }
  .guide-form .guide-privacy {
    grid-column: 1 / -1;
  }
  .work-area .guide-body {
    gap: 6px;
    padding: 6px 10px;
  }
}
</style>
