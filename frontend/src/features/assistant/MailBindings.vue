<script setup lang="ts">
// 邮件关联使用双键，移除入口可通过键盘直接到达。@author Andersen
import { X } from "lucide-vue-next";
import { t, date, initial } from "../../bridge";
import type { ChatMail } from "../../platform/dock";
defineProps<{ bound: ChatMail[]; busy: boolean }>();
defineEmits<{ remove: [ChatMail] }>();
const labelFor = (r: ChatMail) =>
  [
    r.sender,
    initial.value?.accounts.find((a) => a.key === r.owner)?.email,
    r.time ? date(r.time) : "",
    r.title,
  ]
    .filter(Boolean)
    .join(" · ");
</script>
<template>
  <div
    class="bar attached-mail"
    v-for="(r, i) in bound"
    :key="JSON.stringify([r.owner, r.id])"
    :title="labelFor(r)"
  >
    <small class="mail-index">{{ String(i + 1).padStart(2, "0") }}</small><span
      class="ellipsis grow"
      >{{ r.title }}</span
    ><button
      :title="
        t('解除邮件关联，保留原邮件', 'Detach from chat and keep the message')
      "
      :aria-label="
        t('解除邮件关联 · ', 'Detach message from chat · ') + r.title
      "
      :disabled="busy"
      @click="$emit('remove', r)"
    >
      <X />
    </button>
  </div>
</template>

<style scoped>
.assistant .bindings .attached-mail {
  border-radius: var(--radius-control);
  background: var(--list);
  border: 1px solid var(--edge);
  gap: 6px;
  padding: 2px 3px 2px 7px;
}
.assistant .bindings .attached-mail:hover {
  border-color: var(--outline);
}
.mail-index {
  font-size: 11px;
  font-variant-numeric: tabular-nums;
  color: var(--accent);
  font-weight: 600;
}
.attached-mail span {
  font-size: var(--caption);
  color: var(--text);
  line-height: 1.5;
}
.assistant .bindings .attached-mail button {
  height: 26px;
  width: 26px;
  color: var(--sub);
}
.attached-mail button svg {
  width: 14px;
  height: 14px;
}
</style>
