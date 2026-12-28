<script setup lang="ts">
// 状态保持可读文字，避免仅靠颜色传意。由使用方决定行布局和字号。@author Andersen
import { statusColor, type StatusTone } from "./status";
defineProps<{ tone?: StatusTone; as?: "span" | "small" | "strong" }>();
</script>
<template>
  <component
    :is="as ?? 'span'"
    class="status-label"
    :data-tone="tone"
    :data-status="tone"
    :style="{ color: statusColor(tone) }"
    ><slot
  /></component>
</template>
