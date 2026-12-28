<script setup lang="ts">
// 邮箱管理中的收信偏好。显示已保存的值，网络工作完全由宿主负责。@author Andersen
import { minutes, modeTitle } from "./delivery";
import { computed, ref } from "vue";
import { ChevronDown, ChevronUp } from "lucide-vue-next";
import SettingsRow from "../../shared/ui/SettingsRow.vue";
import SettingsGroup from "../../shared/ui/SettingsGroup.vue";
import Toggle from "../../shared/ui/Toggle.vue";
import { initial, t, save, type DeliveryPreferences } from "../../bridge";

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
    ? t(
        "优先实时接收。邮箱不支持时，根据使用情况自动调整检查频率。",
        "Receive mail in real time when supported. Otherwise, check based on activity.",
      )
    : delivery.value.mode !== "manual"
      ? t(
          "跟随全局的邮箱按所选间隔检查新邮件。",
          "Check signed-in, enabled accounts at the selected interval.",
        )
      : t(
          "跟随全局的邮箱仅在你点击同步时收取新邮件。",
          "Get new mail only when you sync.",
        ),
);
// 切换模式时保留子项偏好，避免来回选择时丢失个性化设置。
const options = computed(
  () =>
    [
      {
        id: "background",
        label: t("在后台收信", "Receive in the background"),
        hint: t(
          "切换到其他应用后继续收信。关窗后需在通知管理中开启后台运行。",
          "Keep receiving mail in other apps. To continue after closing the window, enable background operation in Notifications.",
        ),
      },
      {
        id: "reconnect",
        label: t("联网或唤醒后检查", "Check on reconnect or wake"),
      },
      ...(smart.value
        ? ([
            {
              id: "boost",
              label: t("手动刷新后加快检查", "Check more often after refresh"),
              hint: t(
                "等待验证码时可用。未实时连接的邮箱最多加速 3 分钟。",
                "For time-sensitive mail, check more often for up to 3 minutes without a live connection.",
              ),
            },
            {
              id: "conserve",
              label: t("使用电池时减少检查", "Check less often on battery"),
              hint: t(
                "降低自动检查频率，保持实时接收。",
                "Reduce polling while keeping live delivery active.",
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
    :label="t('收信与同步', 'Mail delivery')"
    class="delivery"
    :aria-busy="saving"
  >
    <SettingsRow
      multiple
      :title="t('收信与同步', 'Mail delivery')"
      :hint="
        hint +
        (overrides.length
          ? t(
              ' ' + overrides.length + ' 个邮箱已单独设置。',
              ' ' + overrides.length + ' account overrides.',
            )
          : '')
      "
      class="delivery-main"
    >
      <div class="bar delivery-options">
        <select
          data-delivery-mode
          :disabled="saving"
          :value="delivery.mode"
          :aria-label="t('检查新邮件', 'Check for new mail')"
          @change="choose"
        >
          <option value="smart">
            {{ t("智能同步（推荐）", "Smart (recommended)") }}
          </option>
          <option v-for="n in minutes" :key="n" :value="String(n)">
            {{ modeTitle(`${n}`) }}
          </option>
          <option value="manual">{{ t("手动", "Manual") }}</option>
        </select>
        <button
          v-if="automatic"
          type="button"
          data-delivery-options
          :aria-expanded="open"
          :aria-label="t('同步选项', 'Sync options')"
          :title="t('同步选项', 'Sync options')"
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
      t(
        "无法确认同步设置，请重新打开邮箱管理后重试。",
        "Could not confirm the change. Reopen Accounts and try again.",
      )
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
