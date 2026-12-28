<script setup lang="ts">
// 设置行共享分隔线和边距，允许父组件决定标题级别与本地化。@author Andersen
defineProps<{ label?: string }>();
</script>
<template>
  <section class="panel pref-rows" role="group" :aria-label="label">
    <slot />
  </section>
</template>
