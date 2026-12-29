<script setup lang="ts">
// 系统通知与后台偏好分组展示。每次只提交用户修改的单个选项。@author Andersen
import { computed } from "vue";
import {
  Bell,
  ExternalLink,
  Mail,
  ListChecks,
  AppWindow,
  PanelBottom,
} from "lucide-vue-next";
import SettingsGroup from "../../shared/ui/SettingsGroup.vue";
import SettingsRow from "../../shared/ui/SettingsRow.vue";
import { initial, call, msg } from "../../bridge";
defineEmits<{ toggle: [key: string, event: Event] }>();
// 仅表示提醒类型，实际开关状态由宿主提供。
const noticeIcons: Record<string, typeof Mail> = {
  mail: Mail,
  tasks: ListChecks,
  badge: AppWindow,
  close_to_tray: PanelBottom,
};
const groups = computed(() => [
  {
    title: "",
    rows: [
      [
        "mail",
        msg("ui.settings.newUnreadMail"),
        msg("ui.settings.groupedByMailboxNoAlertsOnInitial"),
      ],
      [
        "tasks",
        msg("ui.settings.taskReminders"),
        msg("ui.settings.onlyScheduledRemindersAreShownTaskTitles"),
      ],
    ],
  },
  {
    title: msg("ui.settings.badgesAndBackgroundOperation"),
    rows: [
      [
        "badge",
        msg("ui.settings.showUnreadCount"),
        msg("ui.settings.countsEnabledMailboxesExcludingJunkAndDeleted"),
      ],
      [
        "close_to_tray",
        msg("ui.settings.keepRunningAfterClosingTheWindow"),
        initial.value?.platform.startsWith("macos")
          ? msg("ui.settings.useTheMenuBarToReopenOr")
          : msg("ui.settings.useTheSystemTrayToReopenOr"),
      ],
    ],
  },
]);
</script>
<template>
  <small>{{
    msg("ui.settings.turningOffSystemNotificationsKeepsInApp")
  }}</small>
  <template v-for="g in groups" :key="g.title"
    ><h3 v-if="g.title">{{ g.title }}</h3>
    <SettingsGroup
      class="notice-group"
      :label="g.title || msg('ui.settings.notifications')"
      ><SettingsRow
        v-for="[key, title, hint] in g.rows"
        :key="key"
        :title="title"
        :hint="hint"
      >
        <span
          class="notice-symbol"
          :class="{ on: initial?.notifications[key] }"
          aria-hidden="true"
          ><component :is="noticeIcons[key]"
        /></span>
        <input
          role="switch"
          type="checkbox"
          :aria-label="title"
          :data-notice="key"
          :checked="initial?.notifications[key]"
          @change="$emit('toggle', key, $event)"
        /> </SettingsRow
    ></SettingsGroup>
  </template>
  <section class="panel stack notice-permissions">
    <h3>{{ msg("ui.settings.systemPermissions") }}</h3>
    <small>{{
      msg("ui.settings.allowNotificationsWhenPromptedManageBannersLock")
    }}</small>
    <div class="bar wrap">
      <button class="outline" @click="call('testNotification')">
        <Bell aria-hidden="true" />{{ msg("ui.settings.testNotification") }}
      </button>
      <button @click="call('destination', { id: 'notifications' })">
        <ExternalLink aria-hidden="true" />{{
          msg("ui.settings.systemSettings")
        }}
      </button>
    </div>
  </section>
</template>
<style scoped>
h3 {
  margin: 0;
  font-size: 14px;
}
.notice-group :deep(label) {
  padding: 11px 0;
  font-size: 13px;
  cursor: pointer;
}

.notice-symbol {
  order: -1;
  display: grid;
  place-items: center;
  flex: 0 0 32px;
  height: 32px;
  background: var(--field);
  color: var(--dim);
  border-radius: 8px;
}
.notice-symbol.on {
  color: var(--accent);
  background: var(--selected);
}
.notice-group span.notice-symbol svg {
  width: 17px;
  height: 17px;
}
.notice-group :deep(label) {
  gap: 12px;
  min-height: 64px;
}
.notice-permissions {
  gap: 10px;
}
</style>
