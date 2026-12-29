<script setup lang="ts">
// 只负责应用内表单与说明的标题和关闭入口，业务确认仍交给宿主。@author Andersen
import type { Component } from "vue";
import { X } from "lucide-vue-next";
import { msg } from "../../bridge";
import IconButton from "./IconButton.vue";
defineProps<{
  titleId: string;
  icon: Component;
  busy?: boolean;
  focusClose?: boolean;
}>();
defineEmits<{ close: [] }>();
</script>
<template>
  <div class="bar dialog-header">
    <span class="dialog-symbol" aria-hidden="true">
      <component :is="icon" />
    </span>
    <h2 class="grow" :id="titleId"><slot /></h2>
    <IconButton
      :label="msg('ui.shared.close')"
      :autofocus="focusClose"
      :disabled="busy"
      @click="$emit('close')"
    >
      <X aria-hidden="true" />
    </IconButton>
  </div>
</template>
<style scoped>
.dialog-header {
  flex: none;
  gap: 10px;
  padding: var(--space-md) var(--dialog-inset);
  border-bottom: 1px solid var(--line);
}
.dialog-header h2 {
  font-size: var(--section-title);
  font-weight: 600;
  line-height: 1.35;
  overflow-wrap: anywhere;
}
.dialog-symbol {
  display: grid;
  place-items: center;
  flex: none;
  width: 30px;
  height: 30px;
  border-radius: var(--radius-control);
  background: var(--selected);
  color: var(--accent);
}
.dialog-symbol svg {
  width: 18px;
  height: 18px;
}
</style>
