<script setup lang="ts">
// 邮件正文和原信引用仅允许通过此入口展示，调用方不能透传权限或导航属性。@author Andersen
import { computed } from "vue";
import { documentFor } from "./mail";
defineOptions({ inheritAttrs: false });
const props = defineProps<{
  html?: string | null;
  title: string;
  pictures?: Record<string, string>;
  scale?: number;
  quote?: boolean;
}>();
const content = computed(() =>
  documentFor(props.html ?? "", props.pictures ?? {}, props.scale),
);
</script>

<template>
  <iframe
    v-if="content"
    sandbox=""
    referrerpolicy="no-referrer"
    :class="{ 'quote-layout': quote }"
    :title="title"
    :srcdoc="content"
  ></iframe>
  <slot v-else />
</template>
