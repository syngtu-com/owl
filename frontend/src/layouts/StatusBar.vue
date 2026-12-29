<script setup lang="ts">
// 保留可复制的底栏反馈，不弹出遮挡操作的常驻通知。@author Andersen
import { viewLabel, visibleAccounts } from "../shared/composables/mailboxScope";
import StatusFeedback from "./StatusFeedback.vue";
import { computed } from "vue";
import {
  HardDrive,
  CircleAlert,
  RefreshCw,
  ArrowUpCircle,
} from "lucide-vue-next";
import { pulse, error, msg, initial as prefs } from "../bridge";
defineProps<{
  settings: string;
  settingsStatus: string;
  folder: string;
  draft: boolean;
  unread: number;
}>();
defineEmits<{ update: [] }>();
// 视图筛选不应隐藏其他已启用邮箱的联动异常。
const affected = computed(
  () =>
    prefs.value?.accounts.filter(
      (a) => a.enabled && pulse.value.deliveries?.[a.key]?.linkError,
    ).length ?? 0,
);
// 短时加速仅补充空闲或同步完成反馈，保留草稿保护、任务失败等重要信息。
const deliveryStatus = computed(() => {
  const state = pulse.value;
  if (state.deviceCode) return msg("login.device", { code: state.deviceCode });
  if (
    !state.status &&
    (!state.syncStatus || state.syncStatus === "complete") &&
    visibleAccounts.value.some(
      (a) => state.deliveries?.[a.key]?.reception === "waiting",
    )
  ) {
    return msg("sync.waiting");
  }
  if (state.syncStatus) return msg(`sync.${state.syncStatus}`);
  return state.status || prefs.value?.name || "Owl";
});
</script>
<template>
  <footer class="bar">
    <CircleAlert v-if="error" class="danger" /><RefreshCw
      v-else-if="pulse.syncing"
      class="spin"
    /><HardDrive v-else />
    <StatusFeedback v-if="error" />
    <span v-else-if="settings === 'safety'">{{
      msg("ui.common.contentSecurity")
    }}</span>
    <span
      v-else-if="settings && settingsStatus"
      class="ellipsis"
      :title="settingsStatus"
      role="status"
      >{{ settingsStatus }}</span
    >
    <span
      v-else-if="folder === 'Reports' && !settings && !draft"
      class="ellipsis"
      :title="viewLabel"
      >{{ msg("ui.layouts.reports") + viewLabel }}</span><template v-else
      ><span
        v-if="visibleAccounts.length && !draft && !settings"
        class="ellipsis"
        :title="viewLabel"
      >
        {{ folder === "Security" ? msg("ui.layouts.mainView") : ""
        }}{{ viewLabel }} ·
      </span>
      <span role="status" class="ellipsis" :title="deliveryStatus">{{
        deliveryStatus
      }}</span></template
    ><button
      v-if="pulse.update"
      :title="msg('ui.settings.aboutOwl') + ' · ' + msg('ui.settings.softwareUpdate')"
      :aria-label="msg('ui.settings.softwareUpdate') + ' ' + pulse.update"
      @click="$emit('update')"
    >
      <ArrowUpCircle />{{ pulse.update }}
    </button>
    <div class="grow" />
    <span v-if="affected" class="ellipsis danger" role="status"
      >{{ affected }}
      {{ msg("ui.layouts.mailboxLinkErrorsCheckAccounts") }}</span
    >
    <span class="status-count" :class="{ 'has-unread': unread > 0 }"
      >{{ unread }} {{ msg("ui.layouts.unread") }}</span
    >
  </footer>
</template>

<style scoped>
footer > .ellipsis {
  min-width: 0;
}
footer .status-count {
  flex: none;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}
</style>
