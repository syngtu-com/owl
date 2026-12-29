<script setup lang="ts">
// 设置导航仅发出选择，切换前的草稿保护由窗口统一处理。@author Andersen
import { msg } from "../../bridge";
import { moveFocus } from "../../shared/composables/focus";
import { type SettingsPage } from "./registry";
defineProps<{ pages: SettingsPage[] }>();
const page = defineModel<string>({ required: true });
</script>
<template>
  <aside class="sidebar settingsNav">
    <nav
      :aria-label="msg('ui.common.settings')"
      @keydown="moveFocus($event, 'vertical')"
    >
      <template v-for="item in pages" :key="item.id">
        <small v-if="item.category">{{ item.category }}</small>
        <button
          :class="{ active: page === item.id }"
          :data-section="item.id"
          :aria-current="page === item.id ? 'page' : undefined"
          :title="item.title"
          :aria-label="item.title"
          @click="page = item.id"
        >
          <i class="pref-symbol" aria-hidden="true"
            ><component :is="item.icon" /></i
          ><span>{{ item.title }}</span>
        </button>
      </template>
    </nav>
  </aside>
</template>
