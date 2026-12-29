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
import { topics } from "../../shared/i18n/generated";
import {
  currentLanguage,
  errorText,
  initial,
  call,
  warn,
  msg,
} from "../../bridge";
const props = defineProps<{ topic: string; provider?: string }>();
const emit = defineEmits<{ busy: [boolean] }>();
import { mailProvider } from "../../app/providers";
const preset = computed(() => {
  const item = initial.value?.providers?.find((p) => p.id === props.provider);
  return item && mailProvider(item);
});
// 展开状态只属于当前查询。折叠说明不会填入输入框或调用 AI。
const collapsed = ref(new Set<string>());
function toggleArticle(id: string) {
  if (!collapsed.value.delete(id)) collapsed.value.add(id);
}
const articles = ref<GuideState["articles"]>([]);
// 区分文章标题、主题编号与用户正在编辑的问题。
const topicTitle = computed(() =>
  msg(
    Object.hasOwn(topics, props.topic)
      ? topics[props.topic as keyof typeof topics]
      : topics.extensions,
  ),
);
let localized = 0;
// 换语言只重新读取静态索引，保留输入、折叠项、已生成回答和在途请求。
async function localize() {
  const revision = ++localized;
  const n = serial;
  const list = await call<typeof articles.value>("guide", {
    topic: props.topic,
    provider: preset.value?.id,
    query: query.value,
  });
  if (n === serial && revision === localized) articles.value = list;
}
watch(currentLanguage, () => {
  void localize().catch(warn);
});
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
  const revision = ++localized;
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
    if (revision === localized) articles.value = list;
    if (ai) {
      const result = await call<{ answer: string }>("ask", {
        ...ctx,
        kind: "chat",
        guideTicket: ticket.value,
        prompt: question,
      });
      if (n === serial) response.value = result.answer;
    }
  } catch (e) {
    if (n === serial) response.value = errorText(e);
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
    language: currentLanguage.value.value,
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
  if (state.language === currentLanguage.value.value)
    articles.value = state.articles;
  else void localize().catch(warn);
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
          ? msg("ui.assistant.results")
          : msg("ui.assistant.localGuide") + " · " + topicTitle
      }}</small>
      <button v-if="query && !ticket" @click="reset()">
        <X />{{ msg("ui.assistant.suggestions") }}
      </button>
    </div>
    <div v-if="preset && !query" class="banner">
      {{ preset.name }} · {{ preset.hint }}
    </div>
    <small v-if="ticket" role="status"
      ><Sparkles /> {{ msg("ui.assistant.askingAi") }}</small
    >
    <div v-if="response" class="guide-response" role="status">
      {{ response }}
    </div>
    <div
      v-if="query && !articles.length && !ticket && !response"
      class="guide-response"
      role="status"
    >
      {{ msg("ui.assistant.noResultsTryShorterKeywords") }}
    </div>
    <section class="guide-entry" v-for="item in articles" :key="item.id">
      <div class="bar">
        <button
          class="disclosure"
          :aria-expanded="!collapsed.has(item.id)"
          :aria-label="
            (collapsed.has(item.id)
              ? msg('ui.assistant.showHelp')
              : msg('ui.assistant.hideHelp')) +
            ' · ' +
            item.title
          "
          @click="toggleArticle(item.id)"
        >
          <ChevronDown />
        </button>
        <button
          class="guide-title"
          :title="msg('ui.assistant.useThisQuestion')"
          :disabled="!!ticket"
          @click="pick(item.title)"
        >
          <span class="grow">{{ item.title }}</span><ArrowDownLeft
            aria-hidden="true"
          />
        </button>
      </div>
      <p v-show="!collapsed.has(item.id)">{{ item.body }}</p>
    </section>
  </section>
  <form class="stack guide-form" @submit.prevent="lookup(prompt)">
    <input
      ref="field"
      :aria-label="msg('ui.assistant.askAboutSettings')"
      autocomplete="off"
      v-model="prompt"
      maxlength="500"
      :disabled="!!ticket"
      :placeholder="msg('ui.assistant.askAboutSettings2')"
    />
    <div class="bar">
      <button class="outline" :disabled="!!ticket">
        <Search />{{ msg("ui.assistant.localSearch") }}
      </button>
      <button v-if="ticket" type="button" @click="reset(false)">
        <X />{{ msg("ui.assistant.stop") }}
      </button>
      <button
        v-else
        type="button"
        class="primary"
        :disabled="!initial?.canAskGuide || !prompt.trim()"
        @click="lookup(prompt, true)"
      >
        <Send />{{ msg("ui.assistant.askAi") }}
      </button>
    </div>
    <small class="guide-privacy"
      ><ShieldCheck /><span>{{
        initial?.canAskGuide
          ? msg("ui.assistant.onlyTheQuestionTopicAndPublicHelp")
          : msg("ui.assistant.searchWorksOfflineEnableAModelAnd")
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
