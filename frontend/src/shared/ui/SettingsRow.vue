<script setup lang="ts">
// 单一输入使用原生标签。多个操作组成一组时不可嵌套在同一个 label 里。@author Andersen
defineProps<{ title: string; hint?: string; multiple?: boolean }>();
</script>
<template>
  <component
    :is="multiple ? 'div' : 'label'"
    class="settings-row bar"
    :role="multiple ? 'group' : undefined"
    :aria-label="multiple ? title : undefined"
  >
    <span class="grow"
      >{{ title }}<small v-if="hint">{{ hint }}</small></span
    >
    <slot />
  </component>
</template>
<style scoped>
.settings-row {
  gap: 10px;
  align-items: center;
  min-width: 0;
}
.settings-row > span {
  min-width: 0;
  overflow-wrap: anywhere;
}
.settings-row > span > small {
  display: block;
  margin-top: 4px;
  color: var(--dim);
  font-size: 12px;
  line-height: 1.5;
}
.settings-row :slotted(select) {
  max-width: min(60%, 256px);
  min-width: 0;
}
</style>
