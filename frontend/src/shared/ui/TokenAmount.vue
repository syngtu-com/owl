<script setup lang="ts">
// 累计、分项和限额共用同一显示方式，精确数值可通过悬停和读屏查看。@author Andersen
import { computed } from "vue";
import { tokenAmount } from "../utils/tokens";

// 服务商返回的原始 Token 数。
const props = defineProps<{ count: number }>();
// 每次数值变化时同时更新缩写和精确值。
const amount = computed(() => tokenAmount(props.count));
</script>

<template>
  <abbr v-if="amount.exact" :title="amount.exact" :aria-label="amount.exact">{{
    amount.text
  }}</abbr>
  <template v-else>{{ amount.text }}</template>
</template>

<style scoped>
abbr {
  text-decoration: none;
  cursor: help;
  white-space: nowrap;
}
</style>
