<script setup lang="ts">
// 导航高亮与当前邮件列表统一，窄栏也保留按钮名称。@author Andersen
import { moveFocus } from "../shared/composables/focus";
import { computed } from "vue";
import { folders } from "../features/mail/folders";
import { msg } from "../bridge";
const props = defineProps<{ folder: string; counts: Record<string, number> }>();
defineEmits<{ navigate: [string] }>();
// 垃圾箱仅显示独立未读数，不能把总数或全局未读数用作回退值。
function badge(id: string) {
  if (id === "Spam") return props.counts.SpamUnread;
  return ["Sent", "Archive", "Trash"].includes(id) ? 0 : props.counts[id];
}
// 窄栏隐藏徽标时，通过提示和辅助描述保留未读数。
const junkDescription = computed(() =>
  props.counts.SpamUnread
    ? msg("ui.mail.junkUnread", { count: props.counts.SpamUnread })
    : undefined,
);
</script>
<template>
  <nav
    @keydown="moveFocus($event, 'vertical')"
    :aria-label="msg('ui.layouts.mailNavigation')"
  >
    <template v-for="([id, label, icon], i) in folders" :key="id">
      <small v-if="[0, 5, 9].includes(i)">{{
        i === 0
          ? msg("ui.layouts.folders")
          : i === 5
            ? msg("ui.layouts.smartFolders")
            : msg("ui.layouts.workspace")
      }}</small>
      <button
        :title="id === 'Spam' && junkDescription ? junkDescription : label"
        :aria-description="id === 'Spam' ? junkDescription : undefined"
        :data-folder="id"
        :class="{ active: id === folder }"
        @click="$emit('navigate', id)"
        :aria-label="label"
        :aria-current="id === folder ? 'page' : undefined"
      >
        <component :is="icon" /><span>{{ label }}</span
        ><small v-if="badge(id)">{{ badge(id) }}</small>
      </button>
    </template>
  </nav>
</template>
