<script setup lang="ts">
// 复用公共菜单的焦点、键盘和边界定位，按钮尺寸不随排序名称变化。@author Andersen
import { computed } from "vue";
import {
  ArrowDownWideNarrow,
  ArrowUpNarrowWide,
  Check,
  ListOrdered,
  Mail,
} from "lucide-vue-next";
import { type MailSort, msg } from "../../bridge";
import ActionMenu from "../../shared/ui/ActionMenu.vue";

const props = defineProps<{ sort: MailSort }>();
const emit = defineEmits<{ choose: [value: MailSort] }>();
const orders = computed(() => ({
  newest: {
    icon: ArrowDownWideNarrow,
    label: msg("ui.mail.newestFirst"),
  },
  oldest: { icon: ArrowUpNarrowWide, label: msg("ui.mail.oldestFirst") },
  priority: {
    icon: ListOrdered,
    label: msg("ui.mail.quadrantPriority"),
  },
  unread: { icon: Mail, label: msg("ui.mail.unreadFirst") },
}));
const label = computed(() => msg("ui.mail.sortMessages"));
const current = computed(() => orders.value[props.sort]);
</script>

<template>
  <ActionMenu :label="label">
    <template #trigger="{ show, open }">
      <button
        :data-mail-sort="sort"
        :title="label + ' · ' + current.label"
        :aria-label="label + ' · ' + current.label"
        aria-haspopup="menu"
        :aria-expanded="open"
        :class="{ active: open || sort !== 'newest' }"
        @click="show"
        @keydown.up.down.prevent="show"
      >
        <component :is="current.icon" />
      </button>
    </template>
    <button
      v-for="(item, value) in orders"
      :key="value"
      role="menuitemradio"
      :aria-checked="value === sort"
      :data-sort-option="value"
      @click="emit('choose', value)"
    >
      <component :is="item.icon" />
      <span class="grow">{{ item.label }}</span>
      <Check v-if="value === sort" />
    </button>
  </ActionMenu>
</template>
