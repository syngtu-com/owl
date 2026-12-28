<script setup lang="ts">
// 连接测试和目录查询只更新本次编辑。保存与激活由宿主分别验证。@author Andersen
import { computed, ref, reactive, watch, nextTick, onBeforeUnmount } from "vue";
import {
  KeyRound,
  Search,
  LockKeyhole,
  Power,
  Check,
  CircleCheck,
  PlugZap,
  Plus,
  Pencil,
  Trash2,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  X,
  Save,
  RefreshCw,
  Info,
} from "lucide-vue-next";
import ProviderMark from "../../shared/icons/ProviderMark.vue";
import { call, t } from "../../bridge";
type Key = {
  id: string;
  name: string;
  endpoint: string;
  provider: string;
  model: string;
};

// 宿主只返回连接元数据，已有 API Key 的明文始终保留在凭据库内。
export type KeyConfig = {
  autoAnalysis?: boolean;
  keys: Key[];
  active: string | null;
  presets: string[][];
};
const props = defineProps<{ config: KeyConfig; busy: boolean }>();
const emit = defineEmits<{ change: [string, object]; dirty: [boolean] }>();
// 仅对已展示的元数据筛选，不读取密钥、绝对地址或调用外部接口。
const keyQuery = ref("");
// 结果单独滚动，筛选、换页不会重建搜索框或把焦点移出输入法。
const keyResults = ref<HTMLElement>(),
  modelResults = ref<HTMLElement>(),
  modelInput = ref<HTMLInputElement>();
watch(
  keyQuery,
  () => {
    if (keyResults.value) keyResults.value.scrollTop = 0;
  },
  { flush: "post" },
);
const visibleKeys = computed(() => {
  const q = keyQuery.value.trim().toLowerCase();
  if (!q || props.config.keys.length < 5) return props.config.keys;
  return props.config.keys.filter((m) =>
    [m.name, m.provider, m.model].some((v) => v.toLowerCase().includes(q)),
  );
});
const draft = reactive({
  id: "",
  name: "",
  model: "",
  key: "",
  endpoint: "",
  preset: 0,
  editor: "",
});
const edit = ref(false),
  loading = ref(false),
  note = ref(""),
  catalog = ref<string[]>(),
  // 收起或选定模型后可继续使用已获取的目录，切换端点或密钥时清空。
  expanded = ref(false),
  fetching = ref(false),
  query = ref(""),
  offset = ref(0),
  filter = ref<HTMLInputElement>();
const current = computed(() =>
  props.config.keys.find((k) => k.id === draft.id),
);
const removing = ref("");
// 只比较可见配置，密钥输入仅检查是否非空，不复制到任何快照。
const modified = computed(() => {
  const old = current.value;
  return !!(
    edit.value &&
    old &&
    (draft.key ||
      old.model !== draft.model ||
      old.name !== draft.name ||
      old.endpoint !== draft.endpoint ||
      old.provider !== provider.value)
  );
});
const active = computed(() => !!draft.id && draft.id === props.config.active);
const filtered = computed(
  () =>
    catalog.value?.filter((id) =>
      id.toLowerCase().includes(query.value.trim().toLowerCase()),
    ) ?? [],
);
const pageSize = 5;
const provider = computed(() => props.config.presets[draft.preset]?.[0] ?? "");
watch(modified, (value) => emit("dirty", value), { flush: "sync" });
// 只按本次编辑的端点和供应商判断原密钥能否继续使用。
const reusable = computed(
  () =>
    !!current.value &&
    current.value.provider === provider.value &&
    current.value.endpoint.replace(/\/+$/, "") ===
      draft.endpoint.trim().replace(/\/+$/, ""),
);
async function reopenCatalog() {
  expanded.value = true;
  await nextTick();
  focusCatalog();
}
// 只在显式打开目录后定位搜索栏，刷新期间转到其他表单时不抢焦点。
function focusCatalog() {
  const input = filter.value;
  if (!input) return;
  input.focus({ preventScroll: true });
  input.closest(".model-catalog")?.scrollIntoView({ block: "nearest" });
}
// 关闭或选定模型后恢复编辑位置。
async function collapseCatalog() {
  expanded.value = false;
  await nextTick();
  modelInput.value?.focus();
}
const ready = computed(() => draft.endpoint.trim() && draft.model.trim());
// 每次验证独立分配标识。取消只针对这一次，旧回调不得启用密钥。
const testing = ref(""),
  stopping = ref(false);
function beginTest() {
  stopping.value = false;
  return (testing.value = crypto.randomUUID());
}
function verify(action: "activate" | "model", data: object) {
  if (testing.value || loading.value || props.busy) return;
  emit("change", action, { ...data, ticket: beginTest() });
}
async function stopTest() {
  if (!testing.value || stopping.value) return;
  const ticket = testing.value;
  stopping.value = true;
  try {
    await call("stopModel", { ticket });
  } catch (e) {
    if (ticket === testing.value) stopping.value = false;
    throw e;
  }
}
watch(
  () => props.busy,
  (waiting) => {
    if (!waiting && !loading.value) testing.value = "";
  },
);
let alive = true;
onBeforeUnmount(() => {
  alive = false;
  if (modified.value) emit("dirty", false);
  edit.value = false;
  if (testing.value) void stopTest().catch(() => {});
  draft.key = "";
});
watch(query, () => (offset.value = 0));
watch(
  [query, offset],
  () => {
    if (modelResults.value) modelResults.value.scrollTop = 0;
  },
  { flush: "post" },
);
// 最后一条记录的二次确认也应完整可见，不替用户确认操作。
watch(
  removing,
  (id) => {
    if (id)
      keyResults.value
        ?.querySelector(".key-deletion")
        ?.scrollIntoView({ block: "nearest" });
  },
  { flush: "post" },
);
watch(
  () => [draft.endpoint, draft.key, draft.preset],
  () => {
    catalog.value = undefined;
    note.value = "";
    draft.editor = crypto.randomUUID();
  },
  { flush: "sync" },
);
watch(
  () => draft.model,
  () => (note.value = ""),
);
function preset(i: number) {
  const [, endpoint, model] = props.config.presets[i];
  Object.assign(draft, { preset: i, endpoint, model, key: "" });
}
function open(m?: Key) {
  removing.value = "";
  const i = props.config.presets.findIndex((v) => v[0] === m?.provider);
  preset(i < 0 ? 0 : i);
  Object.assign(draft, {
    id: m?.id ?? "",
    name: m?.name ?? "",
    editor: crypto.randomUUID(),
  });
  if (m) Object.assign(draft, { endpoint: m.endpoint, model: m.model });
  note.value = "";
  catalog.value = undefined;
  edit.value = true;
}
async function close() {
  if (loading.value || props.busy) return;
  if (modified.value) await call("discardRules");
  draft.key = "";
  edit.value = false;
  catalog.value = undefined;
  note.value = "";
}
async function inspect(action: "modelTest" | "modelCatalog") {
  if (loading.value || props.busy) return;
  loading.value = true;
  fetching.value = action === "modelCatalog";
  note.value = "";
  try {
    const result = await call<string[]>("settings", {
      action,
      ...draft,
      ...(action === "modelTest" ? { ticket: beginTest() } : {}),
    });
    if (!alive) return;
    if (action === "modelTest")
      note.value = t(
        "连接成功，尚未保存更改。",
        "Connection verified. No changes saved.",
      );
    else {
      catalog.value = result;
      expanded.value = true;
      query.value = "";
      offset.value = 0;
      await nextTick();
    }
  } finally {
    testing.value = "";
    loading.value = false;
    fetching.value = false;
    if (action === "modelCatalog") {
      await nextTick();
      if (
        document.activeElement === document.body ||
        document.activeElement?.matches("[data-catalog]")
      )
        focusCatalog();
    }
  }
}
</script>
<template>
  <template v-if="!edit">
    <fieldset class="stack key-list" :disabled="busy">
      <section v-if="!config.keys.length" class="panel stack key-empty">
        <span><KeyRound /></span>
        <h3>{{ t("添加第一条 API Key", "Add your first API key") }}</h3>
        <small>{{
          t(
            "同一供应商可添加多条密钥，每次只启用一条。",
            "You can save multiple keys per provider and activate one at a time.",
          )
        }}</small>
        <button class="primary" @click="open()">
          <Plus />{{ t("添加 API Key", "Add API key") }}
        </button>
      </section>
      <template v-else>
        <div class="bar wrap">
          <h3 class="grow">
            {{ t("已保存的密钥 · ", "Saved keys · ") + config.keys.length }}
          </h3>
          <button class="primary" @click="open()">
            <Plus />{{ t("添加 API Key", "Add API key") }}
          </button>
        </div>
        <small>{{
          t(
            "切换成功后沿用全局模型权限。验证失败时，原密钥继续使用。",
            "Switches retain global permissions. Failed verification keeps the previous key active.",
          )
        }}</small>
        <div class="bar key-filter" v-if="config.keys.length >= 5">
          <Search aria-hidden="true" /><input
            class="grow"
            type="search"
            :aria-label="t('筛选密钥', 'Filter keys')"
            v-model="keyQuery"
            :placeholder="
              t('按名称、供应商或模型筛选', 'Filter by name, provider or model')
            "
            @keydown.esc.stop="
              !$event.isComposing && $event.keyCode !== 229 && (keyQuery = '')
            "
            @input="removing = ''"
          />
          <small role="status"
            >{{ visibleKeys.length }} / {{ config.keys.length }}</small
          >
        </div>
        <section
          class="panel key-rows pinned-results"
          ref="keyResults"
          role="region"
          tabindex="0"
          :aria-label="t('密钥列表', 'Saved keys')"
        >
          <div v-if="!visibleKeys.length" class="bar key-no-match">
            <small class="grow">{{
              t("没有匹配的密钥", "No matching keys")
            }}</small><button @click="keyQuery = ''">
              <X />{{ t("清除筛选", "Clear filter") }}
            </button>
          </div>
          <div
            v-for="m in visibleKeys"
            :key="m.id"
            :class="{ 'key-in-use': m.id === config.active }"
          >
            <div class="bar key-row">
              <span class="key-emblem"
                ><ProviderMark :provider="m.provider"
              /></span>
              <div class="grow">
                <div class="bar wrap">
                  <b class="ellipsis" :title="m.name">{{ m.name }}</b><span
                    v-if="m.id === config.active"
                    class="key-active"
                    ><Check aria-hidden="true" />{{
                      t("使用中", "Active")
                    }}</span
                  >
                </div>
                <small class="ellipsis" :title="m.provider + ' · ' + m.model"
                  >{{ m.provider }} · {{ m.model
                  }}{{
                    m.id === config.active && config.autoAnalysis
                      ? t(" · 自动分析", " · Auto analysis")
                      : ""
                  }}</small
                >
              </div>
              <div class="bar key-actions">
                <button
                  v-if="m.id !== config.active"
                  @click="verify('activate', { id: m.id })"
                >
                  <CircleCheck />{{ t("验证并启用", "Verify and activate") }}
                </button>
                <button
                  v-else
                  @click="emit('change', 'deactivate', { id: m.id })"
                >
                  <Power />{{ t("停用", "Disable") }}
                </button>
                <button
                  :title="t('编辑密钥', 'Edit key')"
                  :aria-label="t('编辑密钥', 'Edit key')"
                  @click="open(m)"
                >
                  <Pencil />
                </button>
                <button
                  :title="t('删除密钥', 'Delete key')"
                  :aria-label="t('删除密钥', 'Delete key')"
                  data-remove-key
                  :aria-expanded="removing === m.id"
                  @click="removing = removing === m.id ? '' : m.id"
                >
                  <Trash2 />
                </button>
              </div>
            </div>
            <div
              v-if="removing === m.id"
              class="bar wrap key-deletion"
              @keydown.esc.stop="removing = ''"
            >
              <small class="grow">{{
                m.id === config.active
                  ? t(
                      "删除后将停用 AI，并清除这条本机密钥。",
                      "Removing this local key disables AI.",
                    )
                  : t(
                      "同时清除这条本机密钥，不影响其他配置。",
                      "This local key will be removed. Other keys are unaffected.",
                    )
              }}</small>
              <button data-keep-key @click="removing = ''">
                <X />{{ t("取消", "Cancel") }}
              </button>
              <button
                class="danger"
                data-confirm-key-removal
                @click="emit('change', 'removeModel', { id: m.id })"
              >
                <Trash2 />{{ t("确认删除", "Confirm removal") }}
              </button>
            </div>
          </div>
        </section>
      </template>
    </fieldset>
    <small v-if="config.keys.length" class="bar budget-note"
      ><Info />{{
        t(
          "密钥在本机加密保存。验证仅发送测试文本，可能产生少量费用。",
          "Keys are encrypted locally. Verification sends test text only and may incur a small charge.",
        )
      }}</small
    >
  </template>

  <fieldset v-else class="stack model-editor" :disabled="busy || loading">
    <div class="bar">
      <button @click="close" :aria-label="t('返回密钥列表', 'Back to keys')">
        <ChevronLeft />
      </button>

      <h3 class="grow">
        {{
          draft.id
            ? t("编辑 API Key", "Edit API key")
            : t("添加 API Key", "Add API key")
        }}
      </h3>
      <small v-if="modified" role="status">{{
        t("尚未保存修改", "Unsaved changes")
      }}</small>
    </div>
    <div class="panel stack model-fields">
      <label
        >{{ t("密钥名称", "Key name")
        }}<input
          maxlength="32"
          v-model="draft.name"
          :placeholder="
            t('例如 工作邮箱、个人备用', 'e.g. Work, Personal backup')
          "
      /></label>
      <label
        >{{ t("接入供应商", "Provider")
        }}<span class="model-provider bar"
          ><ProviderMark :provider="config.presets[draft.preset][0]" /><select
            data-providers
            :value="draft.preset"
            @change="preset(Number(($event.target as HTMLSelectElement).value))"
          >
            <option
              v-for="(v, i) in config.presets"
              :key="i"
              :value="i"
              :data-provider-icon="v[0]"
            >
              {{ v[0] }}
            </option>
          </select></span
        ></label
      >
      <label
        >{{ t("API 地址", "API URL")
        }}<input v-model="draft.endpoint" spellcheck="false" autocomplete="off"
      /></label>
      <label
        >API Key<input
          type="password"
          autocomplete="new-password"
          v-model="draft.key"
          :placeholder="
            reusable
              ? t(
                  '服务商和地址不变时，留空沿用原密钥',
                  'Leave blank to reuse on the same endpoint',
                )
              : t('请输入 API Key', 'Enter API key')
          "
      /></label>
      <label
        >{{ t("模型 ID", "Model ID")
        }}<span class="bar"
          ><input
            class="grow"
            ref="modelInput"
            v-model="draft.model"
            :placeholder="
              t('填写模型 ID 或从列表中选择', 'Enter a model ID or pick one')
            "
          /><button v-if="catalog && !expanded" @click="reopenCatalog">
            <ChevronRight />{{ t("选择模型", "Choose model") }}
          </button>
          <button
            data-catalog
            :disabled="!draft.endpoint.trim()"
            @click="inspect('modelCatalog')"
          >
            <RefreshCw />{{
              fetching
                ? t("拉取中…", "Fetching…")
                : catalog
                  ? t("刷新列表", "Refresh list")
                  : t("拉取模型", "Fetch models")
            }}
          </button>
        </span></label
      >

      <section
        v-if="catalog && expanded"
        class="model-catalog"
        @keydown.esc.stop="
          !$event.isComposing && $event.keyCode !== 229 && collapseCatalog()
        "
      >
        <div class="bar">
          <input
            ref="filter"
            :aria-label="t('搜索模型', 'Filter models')"
            class="grow"
            v-model="query"
            :placeholder="t('搜索模型', 'Filter models')"
          />
          <small role="status"
            >{{ filtered.length }} {{ t("个模型", "models") }}</small
          >
          <button
            :disabled="offset === 0"
            :aria-label="t('上一页模型', 'Previous models')"
            @click="offset -= pageSize"
          >
            <ChevronLeft />
          </button>
          <button
            :disabled="offset + pageSize >= filtered.length"
            :aria-label="t('下一页模型', 'Next models')"
            @click="offset += pageSize"
          >
            <ChevronRight />
          </button>
          <button @click="collapseCatalog">
            <ChevronUp />{{ t("收起模型列表", "Collapse models") }}
          </button>
        </div>
        <div
          ref="modelResults"
          class="model-results"
          role="region"
          :aria-label="t('模型列表', 'Models')"
        >
          <button
            v-for="id in filtered.slice(offset, offset + pageSize)"
            :key="id"
            class="catalog-item"
            :aria-pressed="id === draft.model"
            :title="id"
            @click="
              draft.model = id;
              collapseCatalog();
            "
          >
            <span class="ellipsis">{{ id }}</span><Check
              v-if="id === draft.model"
            />
          </button>
        </div>
        <small>{{
          filtered.length
            ? t(
                "列表可能包含非对话模型，请选择支持 Chat Completions 的模型。",
                "Choose a model that supports Chat Completions.",
              )
            : t(
                "没有匹配的模型，可以手动填写模型 ID。",
                "No matches. Enter a model ID manually.",
              )
        }}</small>
      </section>
      <small>{{
        provider === "豆包"
          ? t(
              "可填写火山方舟模型 ID 或接入点 ID（ep-…）。",
              "Enter an Ark model ID or endpoint ID (ep-…).",
            )
          : provider === "通义千问"
            ? t(
                "可使用百炼工作空间的兼容接口地址。",
                "You can use your Model Studio workspace compatibility endpoint.",
              )
            : t(
                "支持 OpenAI Chat Completions 协议，基础地址和完整接口地址均可。",
                "Use a base URL or full OpenAI Chat Completions endpoint.",
              )
      }}</small>
      <small
        class="bar key-boundary"
        :class="{ threshold: current && !reusable }"
        ><LockKeyhole aria-hidden="true" />{{
          current && !reusable
            ? t(
                "更换供应商或 API 地址需重新填写密钥。启用后沿用全局模型权限。",
                "Changing the provider or endpoint requires a new key. Global model permissions still apply.",
              )
            : t(
                "启用后沿用全局模型权限。验证只发送测试文本，可能产生少量费用。",
                "Activation retains global permissions. Test text may incur a small charge.",
              )
        }}</small
      >
    </div>
    <div class="bar wrap key-actions-editor">
      <button
        class="primary"
        :disabled="!ready"
        @click="verify('model', { ...draft })"
      >
        <CircleCheck />{{
          active
            ? t("验证并保存", "Verify and save")
            : t("保存并启用", "Save and activate")
        }}
      </button>
      <button
        v-if="!active"
        data-standby
        :disabled="!ready"
        @click="emit('change', 'modelStandby', { ...draft })"
      >
        <Save />{{ t("仅保存", "Save only") }}
      </button>
      <button data-test-key :disabled="!ready" @click="inspect('modelTest')">
        <PlugZap />{{ t("测试连接", "Test connection") }}
      </button>
      <button @click="close"><X />{{ t("取消", "Cancel") }}</button>
    </div>
    <small role="status" v-if="note || fetching">{{
      loading ? t("正在连接…", "Connecting…") : note
    }}</small>
  </fieldset>
  <div class="bar" v-if="testing">
    <small class="grow" role="status">{{
      stopping
        ? t("正在取消…", "Cancelling…")
        : t("正在验证连接…", "Verifying connection…")
    }}</small>
    <button data-cancel-model :disabled="stopping" @click="stopTest">
      <X />{{ t("取消验证", "Cancel verification") }}
    </button>
  </div>
</template>
<style scoped>
.model-editor {
  padding: 0;
  border: 0;
  margin: 0;
  min-width: 0;
  gap: 10px;
}
.model-provider {
  position: relative;
}
.model-provider :is(.provider-mark, svg) {
  width: 16px;
  height: 16px;
  left: 10px;
  position: absolute;
  pointer-events: none;
}
.settings .model-provider select[data-providers] {
  padding-left: 33px;
}
.settings .model-editor .model-fields label {
  grid-template-columns: 97px minmax(0, 1fr);
  gap: 10px;
  min-height: 30px;
  color: var(--sub);
}
.model-fields .bar {
  min-width: 0;
}
.model-fields .bar input.grow {
  min-width: 0;
  flex: 1;
}
.model-fields .bar button {
  flex: none;
}
.key-list {
  margin: 0;
  border: 0;
  padding: 0;
  min-width: 0;
  gap: 10px;
}
.key-empty {
  align-items: center;
  padding-block: 28px;
}
.key-empty span {
  display: grid;
  place-items: center;
  width: 44px;
  height: 44px;
  border-radius: 50%;
  background: var(--hover);
}
.key-empty svg {
  width: 21px;
  height: 21px;
}
.key-empty button svg {
  width: 14px;
  height: 14px;
}
.settings .key-list:has(.key-rows) {
  min-height: 184px;
}
.settings .key-rows.pinned-results {
  flex: 0 1 auto;
  min-height: 76px;
  padding: 0;
}
.key-rows > div + div {
  border-top: 1px solid var(--line);
}
.key-row {
  padding: 10px 14px;
  gap: 8px;
}
.key-row .provider-mark {
  height: 22px;
  width: 22px;
  flex: none;
}
.key-row .ellipsis {
  display: block;
}
.key-row .grow > .bar {
  flex-wrap: nowrap;
  margin-bottom: 4px;
}
.key-actions,
.key-active {
  flex: none;
}
.key-actions button:first-child {
  min-width: 100px;
}
.key-deletion {
  padding: 0 14px 10px;
}
.model-fields {
  padding: 14px;
  gap: 10px;
}
.key-list .grow {
  min-width: 0;
  overflow-wrap: anywhere;
}
.model-catalog {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 4px;
  padding: 8px;
  border: 1px solid var(--line);
  border-radius: 8px;
}
.model-catalog .bar {
  flex-wrap: wrap;
}
.model-catalog input {
  min-width: 100px;
  width: 0;
}
/* 目录嵌在编辑表单中，保留原有分页，矮窗只滚当前页的候选项。 */
.model-results {
  max-height: clamp(96px, 24vh, 190px);
  overflow: auto;
  overscroll-behavior: contain;
  scroll-padding-block: 5px;
  padding: 3px;
}
.catalog-item {
  width: 100%;
  justify-content: space-between;
}

.settings .key-filter input {
  min-width: 0;
  max-width: none;
}
.key-filter > svg {
  color: var(--dim);
}
.key-no-match,
.key-row {
  padding: 12px 14px;
  gap: 12px;
}
.key-row {
  min-height: 70px;
}
.key-emblem {
  width: 34px;
  height: 34px;
  flex: none;
  background: var(--field);
  border-radius: 8px;
  display: grid;
  place-items: center;
}
.key-in-use .key-emblem,
.settings .key-active {
  color: var(--accent);
  background: var(--selected);
}
.settings .key-active {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-size: 12px;
  padding: 1px 6px;
}
.settings .key-active svg {
  width: 12px;
  height: 12px;
}
.key-row b {
  font-size: 14px;
  font-weight: 500;
}
.key-actions {
  gap: 4px;
}
.key-actions button {
  min-height: 34px;
}
.key-actions button:not(:first-child) {
  min-width: 34px;
}
.key-actions [data-remove-key]:hover,
.key-actions [aria-expanded="true"] {
  color: var(--error);
  background: var(--hover);
}
.key-deletion {
  margin-inline: 14px;
  border-top: 1px solid var(--line);
  padding: 12px 0;
}
.settings .model-fields label input,
.settings .model-fields label select {
  height: 34px;
}
.settings .model-editor .model-fields {
  gap: 12px;
}
.key-boundary {
  border-top: 1px solid var(--line);
  padding-top: 12px;
  line-height: 1.55;
}
.key-actions-editor {
  gap: 8px;
}
@container (max-width:460px) {
  .key-row {
    flex-wrap: wrap;
  }
  .key-actions {
    margin-inline-start: auto;
  }
  .key-row > .grow {
    min-width: calc(100% - 48px);
  }
  .settings .model-editor .model-fields label {
    grid-template-columns: 1fr;
    gap: 4px;
  }
  .model-fields .bar:has([data-catalog]) {
    flex-wrap: wrap;
  }
  .model-fields .bar:has([data-catalog]) input {
    flex-basis: 100%;
  }
}
</style>
