<script setup lang="ts">
// 导航高亮与当前邮件列表统一，窄栏也保留按钮名称。@author Andersen
import { moveFocus } from "../shared/composables/focus";
import { folders } from "../features/mail/folders";
import { msg } from "../bridge";
defineProps<{ folder: string; counts: Record<string, number> }>();
defineEmits<{ navigate: [string] }>();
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
        :title="label"
        :data-folder="id"
        :class="{ active: id === folder }"
        @click="$emit('navigate', id)"
        :aria-label="label"
        :aria-current="id === folder ? 'page' : undefined"
      >
        <component :is="icon" /><span>{{ label }}</span
        ><small
          v-if="
            counts[id] && !['Sent', 'Archive', 'Trash', 'Spam'].includes(id)
          "
          >{{ counts[id] }}</small
        >
      </button>
    </template>
  </nav>
</template>
