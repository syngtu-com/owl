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
import { modelName } from "../../app/providers";
import ProviderMark from "../../shared/icons/ProviderMark.vue";
import { call, msg } from "../../bridge";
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
    [m.name, m.provider, modelName(m.provider), m.model].some((v) =>
      v.toLowerCase().includes(q),
    ),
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
      note.value = msg("ui.settings.connectionVerifiedNoChangesSaved");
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
        <h3>{{ msg("ui.settings.addYourFirstApiKey") }}</h3>
        <small>{{
          msg("ui.settings.youCanSaveMultipleKeysPerProvider")
        }}</small>
        <button class="primary" @click="open()">
          <Plus />{{ msg("ui.settings.addApiKey") }}
        </button>
      </section>
      <template v-else>
        <div class="bar wrap">
          <h3 class="grow">
            {{ msg("ui.settings.savedKeys") + config.keys.length }}
          </h3>
          <button class="primary" @click="open()">
            <Plus />{{ msg("ui.settings.addApiKey") }}
          </button>
        </div>
        <small>{{
          msg(
            "ui.settings.switchesRetainGlobalPermissionsFailedVerificationKeeps",
          )
        }}</small>
        <div class="bar key-filter" v-if="config.keys.length >= 5">
          <Search aria-hidden="true" /><input
            class="grow"
            type="search"
            :aria-label="msg('ui.settings.filterKeys')"
            v-model="keyQuery"
            :placeholder="msg('ui.settings.filterByNameProviderOrModel')"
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
          :aria-label="msg('ui.settings.savedKeys2')"
        >
          <div v-if="!visibleKeys.length" class="bar key-no-match">
            <small class="grow">{{
              msg("ui.settings.noMatchingKeys")
            }}</small><button @click="keyQuery = ''">
              <X />{{ msg("ui.common.clearFilter") }}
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
                      msg("ui.settings.active")
                    }}</span
                  >
                </div>
                <small
                  class="ellipsis"
                  :title="modelName(m.provider) + ' · ' + m.model"
                  >{{ modelName(m.provider) }} · {{ m.model
                  }}{{
                    m.id === config.active && config.autoAnalysis
                      ? msg("ui.settings.autoAnalysis")
                      : ""
                  }}</small
                >
              </div>
              <div class="bar key-actions">
                <button
                  v-if="m.id !== config.active"
                  @click="verify('activate', { id: m.id })"
                >
                  <CircleCheck />{{ msg("ui.settings.verifyAndActivate") }}
                </button>
                <button
                  v-else
                  @click="emit('change', 'deactivate', { id: m.id })"
                >
                  <Power />{{ msg("ui.settings.disable") }}
                </button>
                <button
                  :title="msg('ui.settings.editKey')"
                  :aria-label="msg('ui.settings.editKey')"
                  @click="open(m)"
                >
                  <Pencil />
                </button>
                <button
                  :title="msg('ui.settings.deleteKey')"
                  :aria-label="msg('ui.settings.deleteKey')"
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
                  ? msg("ui.settings.removingThisLocalKeyDisablesAi")
                  : msg("ui.settings.thisLocalKeyWillBeRemovedOther")
              }}</small>
              <button data-keep-key @click="removing = ''">
                <X />{{ msg("ui.common.cancel") }}
              </button>
              <button
                class="danger"
                data-confirm-key-removal
                @click="emit('change', 'removeModel', { id: m.id })"
              >
                <Trash2 />{{ msg("ui.settings.confirmRemoval") }}
              </button>
            </div>
          </div>
        </section>
      </template>
    </fieldset>
    <small v-if="config.keys.length" class="bar budget-note"
      ><Info />{{
        msg("ui.settings.keysAreEncryptedLocallyVerificationSendsTest")
      }}</small
    >
  </template>

  <fieldset v-else class="stack model-editor" :disabled="busy || loading">
    <div class="bar">
      <button @click="close" :aria-label="msg('ui.settings.backToKeys')">
        <ChevronLeft />
      </button>

      <h3 class="grow">
        {{
          draft.id
            ? msg("ui.settings.editApiKey")
            : msg("ui.settings.addApiKey")
        }}
      </h3>
      <small v-if="modified" role="status">{{
        msg("ui.settings.unsavedChanges2")
      }}</small>
    </div>
    <div class="panel stack model-fields">
      <label
        >{{ msg("ui.settings.keyName")
        }}<input
          maxlength="32"
          v-model="draft.name"
          :placeholder="msg('ui.settings.eGWorkPersonalBackup')"
      /></label>
      <label
        >{{ msg("ui.settings.provider")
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
              {{ modelName(v[0]) }}
            </option>
          </select></span
        ></label
      >
      <label
        >{{ msg("ui.settings.apiUrl")
        }}<input v-model="draft.endpoint" spellcheck="false" autocomplete="off"
      /></label>
      <label
        >API Key<input
          type="password"
          autocomplete="new-password"
          v-model="draft.key"
          :placeholder="
            reusable
              ? msg('ui.settings.leaveBlankToReuseOnTheSame')
              : msg('ui.settings.enterApiKey')
          "
      /></label>
      <label
        >{{ msg("ui.settings.modelId")
        }}<span class="bar"
          ><input
            class="grow"
            ref="modelInput"
            v-model="draft.model"
            :placeholder="msg('ui.settings.enterAModelIdOrPickOne')"
          /><button v-if="catalog && !expanded" @click="reopenCatalog">
            <ChevronRight />{{ msg("ui.settings.chooseModel") }}
          </button>
          <button
            data-catalog
            :disabled="!draft.endpoint.trim()"
            @click="inspect('modelCatalog')"
          >
            <RefreshCw />{{
              fetching
                ? msg("ui.settings.fetching")
                : catalog
                  ? msg("ui.settings.refreshList")
                  : msg("ui.settings.fetchModels")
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
            :aria-label="msg('ui.settings.filterModels')"
            class="grow"
            v-model="query"
            :placeholder="msg('ui.settings.filterModels')"
          />
          <small role="status"
            >{{ filtered.length }} {{ msg("ui.settings.models") }}</small
          >
          <button
            :disabled="offset === 0"
            :aria-label="msg('ui.settings.previousModels')"
            @click="offset -= pageSize"
          >
            <ChevronLeft />
          </button>
          <button
            :disabled="offset + pageSize >= filtered.length"
            :aria-label="msg('ui.settings.nextModels')"
            @click="offset += pageSize"
          >
            <ChevronRight />
          </button>
          <button @click="collapseCatalog">
            <ChevronUp />{{ msg("ui.settings.collapseModels") }}
          </button>
        </div>
        <div
          ref="modelResults"
          class="model-results"
          role="region"
          :aria-label="msg('ui.settings.models2')"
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
            ? msg("ui.settings.chooseAModelThatSupportsChatCompletions")
            : msg("ui.settings.noMatchesEnterAModelIdManually")
        }}</small>
      </section>
      <small>{{
        provider === "豆包"
          ? msg("ui.settings.enterAnArkModelIdOrEndpoint")
          : provider === "通义千问"
            ? msg("ui.settings.youCanUseYourModelStudioWorkspace")
            : msg("ui.settings.useABaseUrlOrFullOpenai")
      }}</small>
      <small
        class="bar key-boundary"
        :class="{ threshold: current && !reusable }"
        ><LockKeyhole aria-hidden="true" />{{
          current && !reusable
            ? msg("ui.settings.changingTheProviderOrEndpointRequiresA")
            : msg("ui.settings.activationRetainsGlobalPermissionsTestTextMay")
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
            ? msg("ui.common.verifyAndSave")
            : msg("ui.settings.saveAndActivate")
        }}
      </button>
      <button
        v-if="!active"
        data-standby
        :disabled="!ready"
        @click="emit('change', 'modelStandby', { ...draft })"
      >
        <Save />{{ msg("ui.settings.saveOnly") }}
      </button>
      <button data-test-key :disabled="!ready" @click="inspect('modelTest')">
        <PlugZap />{{ msg("ui.settings.testConnection") }}
      </button>
      <button @click="close"><X />{{ msg("ui.common.cancel") }}</button>
    </div>
    <small role="status" v-if="note || fetching">{{
      loading ? msg("ui.common.connecting") : note
    }}</small>
  </fieldset>
  <div class="bar" v-if="testing">
    <small class="grow" role="status">{{
      stopping
        ? msg("ui.settings.cancelling")
        : msg("ui.settings.verifyingConnection")
    }}</small>
    <button data-cancel-model :disabled="stopping" @click="stopTest">
      <X />{{ msg("ui.settings.cancelVerification") }}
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
