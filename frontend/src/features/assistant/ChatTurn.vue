<script setup lang="ts">
// AI 文本按独立许可列表净化。写入草稿、采纳待办只在用户点击后交给父组件。@author Andersen
import {
  Pencil,
  Copy,
  Reply,
  Sparkles,
  Check,
  ListPlus,
} from "lucide-vue-next";
import { currentLanguage,  msg } from "../../bridge";
import { vMarkdown } from "../../render/index";
import type { Proposal, Turn } from "./turn";
defineProps<{ v: Turn; canReply: boolean; canEdit?: boolean }>();
defineEmits<{
  reuse: [string];
  accept: [Proposal];
  copy: [string];
  reply: [string];
}>();
</script>
<template>
  <div class="chat-turn">
    <div class="question" dir="auto">{{ v.ask }}</div>
    <div class="bar response-meta">
      <Sparkles /><b
        class="grow ellipsis"
        :title="[v.keyName, v.model].filter(Boolean).join(' · ')"
        >{{
          [v.keyName, v.model].filter(Boolean).join(" · ") ||
          msg("ui.assistant.aiAssistant")
        }}</b
      ><small v-if="v.time">{{
        new Date(v.time * 1000).toLocaleString(currentLanguage.format)
      }}</small>
    </div>
    <small v-if="v.sourceCount"
      >{{ msg("ui.assistant.linkedInThisTurn") }} · {{ v.sourceCount }}
      {{ msg("ui.assistant.messages") }}</small
    >
    <article
      :class="{ 'answer-error': v.error }"
      v-markdown="v.error || v.answer"
    ></article>
    <div class="panel stack" v-for="item in v.proposals">
      <b>{{ item.title }}</b><small
        >{{ item.person }}
        {{ item.due ? new Date(item.due * 1000).toLocaleString(currentLanguage.format) : "" }}</small
      >
      <button
        :disabled="item.busy || item.added"
        @click="$emit('accept', item)"
      >
        <Check v-if="item.added" /><ListPlus v-else />{{
          item.added ? msg("ui.assistant.added") : msg("ui.assistant.addTask")
        }}
      </button>
    </div>
    <button v-if="v.error && v.ask && canEdit" @click="$emit('reuse', v.ask)">
      <Pencil />{{ msg("ui.assistant.editQuestion") }}
    </button>
    <button v-if="v.answer" @click="$emit('copy', v.answer)">
      <Copy />{{ msg("ui.assistant.copyAnswer") }}
    </button>
    <button
      v-if="
        canReply && v.replyable !== false && v.answer && !v.proposals?.length
      "
      @click="$emit('reply', v.answer)"
    >
      <Reply />{{ msg("ui.assistant.useInReply") }}
    </button>
  </div>
</template>

<style scoped>
.chat-turn {
  min-width: 0;
  overflow-wrap: anywhere;
}
.chat-turn .response-meta {
  gap: 6px;
  color: var(--sub);
  font-size: var(--caption);
  margin: 12px 0 6px;
}
.chat-turn .response-meta svg {
  width: 15px;
  height: 15px;
  color: var(--accent);
}
.chat-turn .response-meta b {
  font-weight: 600;
}
.chat-turn .response-meta small {
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.chat-turn .panel {
  background: var(--list);
  padding: 12px;
  gap: 7px;
  margin: 8px 0;
}
.chat-turn .panel button {
  background: var(--selected);
  color: var(--accent);
}
.chat-turn article {
  font-size: var(--body-size);
  color: var(--text);
}
.chat-turn article.answer-error {
  color: var(--error);
}
.chat-turn article :deep(:is(h1, h2, h3)) {
  font-size: 15px;
  line-height: 1.4;
  margin: 12px 0 6px;
}
.chat-turn article :deep(:is(ul, ol)) {
  padding-left: 1.5em;
}
.chat-turn article :deep(pre) {
  padding: 10px;
  background: var(--list);
  border: 1px solid var(--edge);
  border-radius: var(--radius-control);
  white-space: pre-wrap;
}
.chat-turn article :deep(blockquote) {
  margin: 8px 0;
  padding-left: 10px;
  border-left: 3px solid var(--accent);
  color: var(--sub);
}
.chat-turn article > :deep(:first-child) {
  margin-top: 0;
}
.chat-turn > button {
  color: var(--sub);
  padding: 4px 6px;
  min-height: 30px;
}
.chat-turn > button:hover {
  color: var(--accent);
}
</style>
