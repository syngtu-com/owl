<script setup lang="ts">
// 主窗口和独立助手都允许选择、复制长错误。阅读或操作期间保留反馈。@author Andersen
import { X } from "lucide-vue-next";
import { dismissError, error, holdError, msg } from "../bridge";
function fold(event: KeyboardEvent) {
  if (event.target instanceof HTMLElement) event.target.blur();
}
function resume(event: Event) {
  const bar = event.currentTarget as HTMLElement;
  if (!bar.matches(":hover,:focus-within")) holdError(false);
}
</script>
<template>
  <div
    role="alert"
    class="bar status-error"
    @pointerenter="holdError(true)"
    @pointerleave="resume"
    @focusin="holdError(true)"
    @focusout="resume"
  >
    <span tabindex="0" :title="error" @keydown.esc.stop="fold">{{
      error
    }}</span>
    <button
      :title="msg('ui.layouts.dismiss')"
      :aria-label="msg('ui.layouts.dismiss')"
      @click="dismissError"
    >
      <X />
    </button>
  </div>
</template>
<style scoped>
span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  user-select: text;
  cursor: text;
}
/* 长错误向上展开，保持底栏、关闭按钮和阅读区的几何位置。 */
span:focus {
  position: relative;
  z-index: 3;
  align-self: flex-end;
  white-space: pre-wrap;
  max-height: min(36vh, 12em);
  overflow: auto;
  overscroll-behavior: contain;
  color: var(--error);
  background: var(--page);
  border-radius: var(--radius-control);
  padding: 6px 8px;
  box-shadow: var(--elevation-menu);
}
span:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}
button {
  margin-left: auto;
  flex: none;
}
</style>
