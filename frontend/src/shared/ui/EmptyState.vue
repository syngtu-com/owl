<script setup lang="ts">
// 空数据与无搜索结果共用布局，具体后续操作由上下文提供。@author Andersen
defineProps<{ title: string; hint?: string }>();
</script>
<template>
  <div class="empty-state">
    <slot name="icon" />
    <h2>{{ title }}</h2>
    <small v-if="hint">{{ hint }}</small><slot />
  </div>
</template>
<style scoped>
.empty-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  text-align: center;
  padding: 22px 12px;
}
.empty-state :slotted(svg) {
  width: 36px;
  height: 36px;
  stroke-width: 1.5;
  color: var(--dim);
  margin-bottom: 5px;
}
.empty-state h2 {
  font-size: 16px;
  font-weight: 600;
}
</style>
