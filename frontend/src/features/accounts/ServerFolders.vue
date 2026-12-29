<script setup lang="ts">
// 只读同步范围与写回权限分别管理。@author Andersen
import { computed, ref, watch } from "vue";
import { ChevronDown, ChevronRight } from "lucide-vue-next";
import { call, msg, save, type Account } from "../../bridge";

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
const failed = ref(false);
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
watch(expanded, async (open, _, cleanup) => {
  let stale = false;
  cleanup(() => {
    stale = true;
  });
  options.value = undefined;
  failed.value = false;
  if (!open) return;
  try {
    const rows = await call<Options>("serverFolders", {
      key: props.account.key,
    });
    if (!stale) options.value = rows;
  } catch {
    if (!stale) failed.value = true;
  }
});
/** 先由宿主保存，失败保持原选择。 */
async function toggle(event: Event, field: keyof Plan, id = "") {
  const input = event.target as HTMLInputElement;
  const checked = input.checked;
  input.checked = !checked;
  const rows = options.value;
  if (!rows || saving.value) return;
  const plan = { ...rows.plan };
  if (field === "custom")
    plan.custom = checked
      ? [...plan.custom, id]
      : plan.custom.filter((k) => k !== id);
  else plan[field] = checked;
  saving.value = true;
  failed.value = false;
  try {
    await save("accountFolders", plan, { key: props.account.key });
    rows.plan = plan;
  } catch {
    failed.value = true;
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
        :disabled="busy || saving || !!account.recovering"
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
      <small v-else-if="!failed" role="status">{{
        msg("ui.accounts.loading")
      }}</small>
      <small v-if="failed" role="alert" class="danger">{{
        options
          ? msg("ui.accounts.folderSaveFailed")
          : msg("ui.accounts.couldNotSaveTryAgain")
      }}</small>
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
