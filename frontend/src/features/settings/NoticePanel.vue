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
import { initial, t, call } from "../../bridge";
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
        t("新到未读邮件", "New unread mail"),
        t(
          "按邮箱汇总新邮件数量，首次导入不提醒。",
          "Grouped by mailbox. No alerts on initial import.",
        ),
      ],
      [
        "tasks",
        t("待办到期", "Task reminders"),
        t(
          "仅提醒已设置到期提醒的待办，通知中隐藏任务标题。",
          "Only scheduled reminders are shown. Task titles stay private.",
        ),
      ],
    ],
  },
  {
    title: t("角标与后台运行", "Badges and background operation"),
    rows: [
      [
        "badge",
        t("显示未读邮件数", "Show unread count"),
        t(
          "统计所有启用的邮箱，不含垃圾邮件和已删除邮件。",
          "Counts enabled mailboxes excluding junk and deleted messages.",
        ),
      ],
      [
        "close_to_tray",
        t("关闭主窗口后继续运行", "Keep running after closing the window"),
        initial.value?.platform.startsWith("macos")
          ? t(
              "从菜单栏打开或退出，后台继续同步和提醒。",
              "Use the menu bar to reopen or quit. Sync and alerts continue.",
            )
          : t(
              "从系统托盘打开或退出，后台继续同步和提醒。",
              "Use the system tray to reopen or quit. Sync and alerts continue.",
            ),
      ],
    ],
  },
]);
</script>
<template>
  <small>{{
    t(
      "只发送你开启的系统通知。关闭后，Owl 内的提醒仍会保留。",
      "Turning off system notifications keeps in-app reminders available.",
    )
  }}</small>
  <template v-for="g in groups" :key="g.title"
    ><h3 v-if="g.title">{{ g.title }}</h3>
    <SettingsGroup
      class="notice-group"
      :label="g.title || t('通知管理', 'Notifications')"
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
    <h3>{{ t("系统权限", "System permissions") }}</h3>
    <small>{{
      t(
        "首次收到系统授权提示时，请选择是否允许通知。横幅、锁屏、通知中心和声音由系统管理。",
        "Allow notifications when prompted. Manage banners, lock screen, notification center and sounds in system settings.",
      )
    }}</small>
    <div class="bar wrap">
      <button class="outline" @click="call('testNotification')">
        <Bell aria-hidden="true" />{{ t("发送测试通知", "Test notification") }}
      </button>
      <button @click="call('destination', { id: 'notifications' })">
        <ExternalLink aria-hidden="true" />{{
          t("系统通知设置", "System settings")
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
