<script setup lang="ts">
// 导航高亮与当前邮件列表统一，窄栏也保留按钮名称。@author Andersen
import { moveFocus } from "../shared/composables/focus";
import { folders } from "../features/mail/folders";
import { t } from "../bridge";
defineProps<{ folder: string; counts: Record<string, number> }>();
defineEmits<{ navigate: [string] }>();
</script>
<template>
  <nav
    @keydown="moveFocus($event, 'vertical')"
    :aria-label="t('邮箱导航', 'Mail navigation')"
  >
    <template v-for="([id, label, icon], i) in folders" :key="id">
      <small v-if="[0, 5, 9].includes(i)">{{
        i === 0
          ? t("文件夹", "Folders")
          : i === 5
            ? t("智能邮箱", "Smart folders")
            : t("工作区", "Workspace")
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
