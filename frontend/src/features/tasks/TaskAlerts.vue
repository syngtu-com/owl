<script setup lang="ts">
// 应用内查看到期项不依赖系统通知权限。关闭只确认本批提醒，不完成或删除待办。@author Andersen
import { ref, shallowRef, watch } from "vue";
import { Bell, ListTodo, X } from "lucide-vue-next";
import DialogHeader from "../../shared/ui/DialogHeader.vue";
import { call, date, pulse, t, warn } from "../../bridge";
const props = defineProps<{ batch: number }>();
// 时间为 Unix 秒，只在前台且有未读提醒时取回本地标题。
type Alert = { id: string; title: string; due: number };
const visibleBatch = ref(0);
const alerts = shallowRef<Alert[]>([]),
  box = ref<HTMLDialogElement>(),
  acknowledging = ref(false),
  acknowledged = ref(0);
watch(
  [() => props.batch, () => pulse.value.revision],
  async ([batch], _, cleanup) => {
    if (acknowledged.value === batch) return;
    let expired = false;
    cleanup(() => {
      expired = true;
    });
    try {
      const next = await call<Alert[]>("tasks", { action: "alerts", batch });
      if (!expired) {
        alerts.value = next;
        visibleBatch.value = batch;
      }
    } catch (e) {
      if (!expired) warn(e);
    }
  },
  { immediate: true },
);
// 操作期间可能另有待办到期，按用户最后看到的批次确认。
async function dismiss() {
  if (acknowledging.value) return;
  acknowledging.value = true;
  const batch = visibleBatch.value;
  try {
    if (
      (await call<boolean>("tasks", { action: "dismissAlerts", batch })) &&
      props.batch === batch
    ) {
      acknowledged.value = batch;
      if (pulse.value.dueBatch === batch) pulse.value.dueBatch = 0;
      alerts.value = [];
    }
  } catch (e) {
    warn(e);
  } finally {
    acknowledging.value = false;
  }
}
</script>
<template>
  <div v-if="alerts.length" class="bar due-banner" role="status">
    <Bell />
    <span class="ellipsis grow" :title="alerts[0].title"
      >{{ t("待办到期", "Task due") }} · {{ alerts[0].title
      }}{{
        alerts.length > 1
          ? t(
              " 等 " + alerts.length + " 项",
              " and " + (alerts.length - 1) + " more",
            )
          : ""
      }}</span
    >
    <button
      aria-haspopup="dialog"
      class="primary"
      :disabled="acknowledging"
      @click="box?.showModal()"
    >
      <ListTodo />{{ t("查看提醒", "View reminders") }}
    </button>
    <button
      :disabled="acknowledging"
      :aria-label="t('关闭提醒', 'Dismiss reminder')"
      @click="dismiss"
    >
      <X />
    </button>
    <dialog
      ref="box"
      aria-labelledby="due-title"
      @close="dismiss"
      @keydown.esc.stop.prevent="box?.close()"
    >
      <DialogHeader
        title-id="due-title"
        :icon="Bell"
        focus-close
        @close="box?.close()"
      >
        {{ t("全部邮箱到期提醒", "Due across accounts") }}
      </DialogHeader>
      <div
        class="scroll dialog-body"
        role="list"
        tabindex="0"
        aria-labelledby="due-title"
      >
        <div
          class="due-item"
          role="listitem"
          v-for="item in alerts"
          :key="item.id"
        >
          <span>{{ item.title }}</span><small>{{ date(item.due, true) }}</small>
        </div>
      </div>
    </dialog>
  </div>
</template>
<style scoped>
.due-banner {
  background: var(--selected);
  padding: 3px 14px;
  flex: none;
  min-width: 0;
}
.due-banner > svg {
  color: var(--star);
}
.due-banner > button {
  min-height: 28px;
  flex: none;
}
.due-item {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: var(--space-xs) var(--space-md);
  overflow-wrap: anywhere;
  padding: 10px 0;
}
.due-item + .due-item {
  border-top: 1px solid var(--line);
}
.due-item:first-child {
  padding-top: var(--space-xs);
}
.due-item:last-child {
  padding-bottom: var(--space-xs);
}
.due-item small {
  color: var(--sub);
  font-variant-numeric: tabular-nums;
}
.due-item span {
  flex: 1 1 14em;
  min-width: 0;
  user-select: text;
}
.due-banner > span {
  min-width: 0;
}
</style>
