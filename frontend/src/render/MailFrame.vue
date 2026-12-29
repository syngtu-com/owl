<script setup lang="ts">
// 邮件正文和原信引用仅允许通过此入口展示，调用方不能透传权限或导航属性。@author Andersen
import { computed } from "vue";
import type { MailTranslation } from "./mailTranslation";
import { documentFor } from "./mail";
defineOptions({ inheritAttrs: false });
const props = defineProps<{
  html?: string | null;
  title: string;
  pictures?: Record<string, string>;
  scale?: number;
  quote?: boolean;
  /** 仅阅读视图提供已核验的译文。 */
  translation?: MailTranslation;
}>();
const content = computed(() =>
  documentFor(
    props.html ?? "",
    props.pictures ?? {},
    props.scale,
    props.translation,
  ),
);
// 以过滤后的文档区分沙箱。图片回填改变文档时重新建框，避免连续导航后正文空白。
// 只暴露本次排版是否成功，不向调用方提供沙箱内容或文档引用。
defineExpose({ hasLayout: computed(() => !!content.value) });
</script>

<template>
  <iframe
    v-if="content"
    :key="content"
    sandbox=""
    referrerpolicy="no-referrer"
    :class="{ 'quote-layout': quote }"
    :title="title"
    :srcdoc="content"
  ></iframe>
  <slot v-else />
</template>
