<script setup lang="ts">
// 只读同步范围与写回权限分别管理。@author Andersen
import { computed, ref, watch } from "vue";
import { ChevronDown, ChevronRight } from "lucide-vue-next";
import { call, errorText, msg, type Account } from "../../bridge";

/** 按账号保存固定类型和宿主签发的目录摘要，不接受用户输入路径。 */
type Plan = {
  /** 服务商归档。 */ archive: boolean;
  /** 服务商已删除。 */ trash: boolean;
  /** 最近成功发现的自定义目录摘要。 */ custom: string[];
};
/** 展开详情时按需加载，折叠时丢弃目录清单。 */
type Options = {
  /** 已保存的同步范围。 */ plan: Plan;
  /** 显示名只作为纯文本使用。 */ names: { id: string; label: string }[];
};
const props = defineProps<{ account: Account; busy: boolean }>();
const expanded = ref(false);
const saving = ref(false);
// 目录回读可独立重试，失败时保留已保存的勾选状态。
const failure = ref("");
const retry = ref(0);
const loading = ref(false);
const options = ref<Options>();
const status = computed(() => props.account.folderStatus);
const result = computed(() => {
  const s = status.value;
  switch (s?.junk) {
    case "checked":
      return msg("ui.accounts.junkChecked", {
        downloaded: s.downloaded,
        skipped: s.skipped,
      });
    case "ambiguous":
      return msg("ui.accounts.junkAmbiguous");
    case "failed":
      return msg("ui.accounts.junkFailed");
    case "missing":
      return msg("ui.accounts.junkMissing");
    default:
      return msg("ui.accounts.junkPending");
  }
});
// 名称丢失时仍允许逐个取消，绝不通过猜测名称建立绑定。
const choices = computed(() => {
  const rows = options.value;
  if (!rows) return [];
  const missing = rows.plan.custom.filter(
    (k) => !rows.names.some((n) => n.id === k),
  );
  return [
    ...rows.names,
    ...missing.map((id, i) => ({
      id,
      label: msg("ui.accounts.customUnavailable", { index: i + 1 }),
    })),
  ];
});
let loadedVersion: number | undefined;
// 展开期间按实际目录版本刷新。写入期间若收到新版本，保存结束后再读。
watch(
  [
    expanded,
    () => props.account.key,
    () => props.account.folderVersion,
    retry,
    saving,
  ],
  async (
    [open, key, version, attempt, writing],
    [wasOpen, previous, , lastAttempt],
    cleanup,
  ) => {
    if (!open || key !== previous) {
      options.value = undefined;
      failure.value = "";
    }
    if (!open) return;
    if (writing) return;
    if (
      wasOpen &&
      key === previous &&
      version === loadedVersion &&
      attempt === lastAttempt &&
      options.value
    )
      return;
    let stale = false;
    cleanup(() => {
      stale = true;
      loading.value = false;
    });
    failure.value = "";
    loading.value = true;
    try {
      const rows = await call<Options>("serverFolders", { key });
      if (!stale) {
        options.value = rows;
        loadedVersion = version;
      }
    } catch {
      if (!stale) failure.value = msg("ui.accounts.folderLoadFailed");
    } finally {
      if (!stale) loading.value = false;
    }
  },
);
/** 先由宿主保存，失败保持原选择。 */
async function toggle(event: Event, field: keyof Plan, id = "") {
  const input = event.target as HTMLInputElement;
  const checked = input.checked;
  input.checked = !checked;
  const rows = options.value;
  if (!rows || saving.value || loading.value) return;
  const plan = { ...rows.plan };
  if (field === "custom")
    plan.custom = checked
      ? [...plan.custom, id]
      : plan.custom.filter((k) => k !== id);
  else plan[field] = checked;
  saving.value = true;
  failure.value = "";
  try {
    // 该选择只由 serverFolders 读取，不依赖全局偏好的二次回读。
    await call("settings", {
      action: "accountFolders",
      value: plan,
      key: props.account.key,
    });
    rows.plan = plan;
  } catch (error) {
    failure.value = errorText(error) || msg("ui.accounts.folderSaveFailed");
  } finally {
    saving.value = false;
  }
}
</script>
<template>
  <div class="server-folders">
    <button
      data-server-folders
      :aria-expanded="expanded"
      :disabled="saving"
      @click="expanded = !expanded"
    >
      <ChevronDown v-if="expanded" /><ChevronRight v-else />{{
        msg("ui.accounts.serverFolders")
      }}
    </button>
    <small>{{ result }}</small>
    <small v-if="status?.extraError" class="danger">{{
      msg("ui.accounts.extraFailed")
    }}</small>
    <template v-if="expanded">
      <p>{{ msg("ui.accounts.folderHelp") }}</p>
      <fieldset
        v-if="options"
        :disabled="busy || saving || loading || !!account.recovering"
      >
        <legend>{{ msg("ui.accounts.folderOptions") }}</legend>
        <p>{{ msg("ui.accounts.folderOptionalHelp") }}</p>
        <label v-for="field in ['archive', 'trash'] as const" :key="field">
          <input
            type="checkbox"
            :checked="options.plan[field]"
            @change="toggle($event, field)"
          />
          {{
            field === "archive"
              ? msg("ui.common.archive")
              : msg("ui.mail.trash")
          }}
        </label>
        <p v-if="choices.length">{{ msg("ui.accounts.customHelp") }}</p>
        <div v-if="choices.length" class="choices">
          <label v-for="row in choices" :key="row.id">
            <input
              type="checkbox"
              :checked="options.plan.custom.includes(row.id)"
              :disabled="
                options.plan.custom.length >= 8 &&
                !options.plan.custom.includes(row.id)
              "
              @change="toggle($event, 'custom', row.id)"
            />
            <bdi>{{ row.label }}</bdi>
          </label>
        </div>
      </fieldset>
      <small v-if="loading" role="status">{{
        msg("ui.accounts.loading")
      }}</small>
      <template v-if="failure">
        <small role="alert" class="danger">{{ failure }}</small>
        <button @click="retry++">{{ msg("ui.accounts.reload") }}</button>
      </template>
    </template>
  </div>
</template>
<style scoped>
.server-folders {
  border-bottom: 1px solid var(--line);
  padding-block: 4px 10px;
  overflow-wrap: anywhere;
}
button {
  padding-inline: 0;
  color: var(--accent);
}
small,
p {
  display: block;
  color: var(--sub);
  font-size: var(--caption);
  line-height: 1.6;
  margin: 3px 0;
}
fieldset {
  border: 0;
  margin: 10px 0 0;
  padding: 0;
  min-width: 0;
}
legend {
  font-weight: 500;
  padding: 0;
}
label {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 30px;
  cursor: pointer;
}
.choices {
  max-height: 180px;
  overflow: auto;
}
input {
  flex: none;
}
</style>
