<script setup lang="ts">
// 静态说明不查询邮箱、不启动沙箱，不把空闲状态误报成故障。@author Andersen
import { computed, ref } from "vue";
import { Box, FileLock2, Timer, ShieldAlert } from "lucide-vue-next";
import DialogHeader from "../../shared/ui/DialogHeader.vue";
import { msg } from "../../bridge";

const trigger = ref<HTMLButtonElement>();
const box = ref<HTMLDialogElement>();
const sections = computed(() => [
  {
    icon: FileLock2,
    title: msg("ui.security.isolatedMailAndImages"),
    text: msg(
      "ui.security.restrictedLocalProcessesParseMessagesExtractAttachments",
    ),
  },
  {
    icon: Timer,
    title: msg("ui.security.startsOnDemand"),
    text: msg("ui.security.owlBrieflyReusesWorkersWhileSyncingMail"),
  },
  {
    icon: ShieldAlert,
    title: msg("ui.security.ifStartupFails"),
    text: msg("ui.security.owlPausesNewLaunchesAndLeavesOriginals"),
  },
]);
</script>
<template>
  <button
    ref="trigger"
    type="button"
    aria-haspopup="dialog"
    @click="box?.showModal()"
  >
    <Box aria-hidden="true" />{{ msg("ui.security.sandbox") }}
  </button>
  <dialog
    ref="box"
    @close="trigger?.focus({ preventScroll: true })"
    aria-labelledby="sandbox-title"
    @keydown.esc.stop.prevent="box?.close()"
  >
    <DialogHeader
      title-id="sandbox-title"
      :icon="Box"
      focus-close
      @close="box?.close()"
    >
      {{ msg("ui.security.mailSandbox") }}
    </DialogHeader>
    <div
      class="scroll dialog-body"
      tabindex="0"
      aria-labelledby="sandbox-title"
      role="region"
    >
      <section v-for="item in sections" :key="item.title">
        <component :is="item.icon" aria-hidden="true" />
        <div>
          <strong>{{ item.title }}</strong>
          <p>{{ item.text }}</p>
        </div>
      </section>
      <p class="note">
        {{ msg("ui.security.theSandboxStaysEnabledEvenIfMail") }}
      </p>
    </div>
  </dialog>
</template>
<style scoped>
.dialog-body {
  user-select: text;
}
section:first-child {
  padding-top: var(--space-xs);
}
section {
  display: flex;
  align-items: flex-start;
  gap: var(--space-md);
  padding: var(--space-md) 2px;
}
section + section {
  border-top: 1px solid var(--line);
}
section svg {
  flex: none;
  margin-top: 2px;
  color: var(--accent);
}
p {
  margin: 4px 0 0;
  color: var(--sub);
  line-height: 1.55;
}
.note {
  background: var(--selected);
  border-radius: var(--radius-control);
  padding: var(--space-md);
  color: var(--text);
}
</style>
