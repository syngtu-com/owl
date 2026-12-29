<script setup lang="ts">
// 邮箱管理中的收信偏好。显示已保存的值，网络工作完全由宿主负责。@author Andersen
import { minutes, modeTitle } from "./delivery";
import { computed, ref } from "vue";
import { ChevronDown, ChevronUp } from "lucide-vue-next";
import SettingsRow from "../../shared/ui/SettingsRow.vue";
import SettingsGroup from "../../shared/ui/SettingsGroup.vue";
import Toggle from "../../shared/ui/Toggle.vue";
import { initial, save, type DeliveryPreferences, msg } from "../../bridge";

// 旧宿主或模拟数据未提供配置时，与旧库首次打开的默认值一致。
const delivery = computed<DeliveryPreferences>(
  () =>
    initial.value?.delivery ?? {
      mode: "smart",
      background: true,
      reconnect: true,
      boost: true,
      conserve: true,
    },
);
const open = ref(false);
const saving = ref(false);
const failed = ref(false);
const overrides = computed(
  () =>
    initial.value?.accounts.filter((a) => a.enabled && a.deliveryMode) ?? [],
);
const automatic = computed(
  () =>
    delivery.value.mode !== "manual" ||
    overrides.value.some((a) => a.deliveryMode !== "manual"),
);
const smart = computed(
  () =>
    delivery.value.mode === "smart" ||
    overrides.value.some((a) => a.deliveryMode === "smart"),
);
const hint = computed(() =>
  delivery.value.mode === "smart"
    ? msg("ui.accounts.receiveMailInRealTimeWhenSupported")
    : delivery.value.mode !== "manual"
      ? msg("ui.accounts.checkSignedInEnabledAccountsAtThe")
      : msg("ui.accounts.getNewMailOnlyWhenYouSync"),
);
// 切换模式时保留子项偏好，避免来回选择时丢失个性化设置。
const options = computed(
  () =>
    [
      {
        id: "background",
        label: msg("ui.accounts.receiveInTheBackground"),
        hint: msg("ui.accounts.keepReceivingMailInOtherAppsTo"),
      },
      {
        id: "reconnect",
        label: msg("ui.accounts.checkOnReconnectOrWake"),
      },
      ...(smart.value
        ? ([
            {
              id: "boost",
              label: msg("ui.accounts.checkMoreOftenAfterRefresh"),
              hint: msg("ui.accounts.forTimeSensitiveMailCheckMoreOften"),
            },
            {
              id: "conserve",
              label: msg("ui.accounts.checkLessOftenOnBattery"),
              hint: msg(
                "ui.accounts.reducePollingWhileKeepingLiveDeliveryActive",
              ),
            },
          ] as const)
        : []),
    ] as const,
);
/// 宿主确认后才展示新设置，失败保留当前选项并允许重试。
async function change(patch: Partial<DeliveryPreferences>) {
  if (saving.value) return;
  saving.value = true;
  failed.value = false;
  try {
    await save("delivery", { ...delivery.value, ...patch });
  } catch {
    failed.value = true;
  } finally {
    saving.value = false;
  }
}
function choose(event: Event) {
  const select = event.target as HTMLSelectElement;
  const mode = select.value as DeliveryPreferences["mode"];
  select.value = delivery.value.mode;
  void change({ mode });
}
</script>
<template>
  <SettingsGroup
    :label="msg('ui.accounts.mailDelivery')"
    class="delivery"
    :aria-busy="saving"
  >
    <SettingsRow
      multiple
      :title="msg('ui.accounts.mailDelivery')"
      :hint="
        hint +
        (overrides.length
          ? msg('ui.accounts.overrides', { count: overrides.length })
          : '')
      "
      class="delivery-main"
    >
      <div class="bar delivery-options">
        <select
          data-delivery-mode
          :disabled="saving"
          :value="delivery.mode"
          :aria-label="msg('ui.accounts.checkForNewMail')"
          @change="choose"
        >
          <option value="smart">
            {{ msg("ui.accounts.smartRecommended") }}
          </option>
          <option v-for="n in minutes" :key="n" :value="String(n)">
            {{ modeTitle(`${n}`) }}
          </option>
          <option value="manual">{{ msg("ui.accounts.manual2") }}</option>
        </select>
        <button
          v-if="automatic"
          type="button"
          data-delivery-options
          :aria-expanded="open"
          :aria-label="msg('ui.accounts.syncOptions')"
          :title="msg('ui.accounts.syncOptions')"
          @click="open = !open"
        >
          <ChevronUp v-if="open" /><ChevronDown v-else />
        </button>
      </div>
    </SettingsRow>
    <template v-if="open && automatic">
      <SettingsRow
        v-for="item in options"
        :key="item.id"
        :title="item.label"
        :hint="'hint' in item ? item.hint : undefined"
      >
        <Toggle
          :label="item.label"
          :model-value="delivery[item.id]"
          :disabled="saving"
          @update:model-value="change({ [item.id]: $event })"
        />
      </SettingsRow>
    </template>
    <small v-if="failed" role="alert" class="danger">{{
      msg("ui.accounts.couldNotConfirmTheChangeReopenAccounts")
    }}</small>
  </SettingsGroup>
</template>
<style scoped>
.delivery {
  container-type: inline-size;
  flex: none;
}
.delivery-options {
  flex: none;
  max-width: 100%;
}
.delivery-options select {
  min-width: 0;
  max-width: 100%;
}
.delivery-options button {
  min-width: 30px;
  min-height: 30px;
}
@container (max-width: 490px) {
  .delivery-main {
    align-items: stretch;
    flex-direction: column;
  }
  .delivery-options select {
    flex: 1;
  }
}
</style>
