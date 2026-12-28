<script setup lang="ts">
// 图标按钮共用可访问名称和提示，表单内点击不触发隐式提交。@author Andersen
defineProps<{ label: string; pressed?: boolean }>();
</script>
<template>
  <button
    type="button"
    class="icon-button"
    :title="label"
    :aria-label="label"
    :aria-pressed="pressed"
    :class="{ active: pressed }"
  >
    <slot />
  </button>
</template>
