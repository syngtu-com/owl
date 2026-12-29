<script setup lang="ts">
// 统计、手动清理和自动维护共享同一份宿主快照。@author Andersen
import { computed, ref, onMounted, watch } from "vue";
import MailBadge from "../../shared/icons/MailBadge.vue";
import {
  CalendarClock,
  TriangleAlert,
  Image,
  Download,
  Save,
  X,
  Trash2,
  RefreshCw,
  ChevronLeft,
} from "lucide-vue-next";
import { currentLanguage,  initial, call, msg } from "../../bridge";
import ReadFailure from "./ReadFailure.vue";
import StoragePanel, { type StorageInfo } from "./StoragePanel.vue";
import { storageSize as size } from "./storageSize";
import SettingsRow from "../../shared/ui/SettingsRow.vue";
const props = defineProps<{ group: string }>();
const emit = defineEmits<{
  changed: [];
  section: [string];
  tab: [string];
  dirty: [boolean];
}>();
const prefs = computed(() => initial.value!);
const info = ref<Config>(),
  waiting = ref(false),
  message = ref("");
const erase = ref("");
// StorageInfo 仅负责展示。此处附加的可编辑策略不会提交任何统计值。
type Config = StorageInfo & {
  lastRun: number;
  policy: {
    enabled: boolean;
    orphans: boolean;
    log_days: number;
    log_kib: number;
    image_days: number;
    image_mib: number;
    task_days: number;
    report_days: number;
    analysis_days: number;
    content_days: number;
  };
  mailboxes: {
    pictureCount: number;
    address: string;
    files: number;
    images: number;
    results: number;
    cached: number;
    key: string;
    messages: number;
    bytes: number;
  }[];
};
const savedPolicy = ref("");
const maintenanceDirty = computed(
  () =>
    props.group === "auto" &&
    !!info.value?.policy &&
    !!savedPolicy.value &&
    JSON.stringify(info.value.policy) !== savedPolicy.value,
);
watch(maintenanceDirty, (v) => emit("dirty", v), { flush: "sync" });
function undoMaintenance() {
  if (info.value && savedPolicy.value)
    info.value.policy = JSON.parse(savedPolicy.value);
}
const keepDays = {
  log_days: [1, 7, 14, 30],
  image_days: [1, 7, 14, 30, 90],
  task_days: [0, 7, 30, 90],
  analysis_days: [0, 7, 30, 90],
  report_days: [0, 30, 90, 180, 365],
  content_days: [0, 7, 30, 90],
};

// 取消未保存更改的确认由设置导航完成。离开手动清理页立即销毁确认词。
watch(
  () => props.group,
  () => {
    erase.value = "";
    message.value = "";
    undoMaintenance();
    if (policyOnly && props.group !== "auto") {
      info.value = undefined;
      return load();
    }
  },
);
// 直接进入自动维护时无需扫描文件大小。返回统计页再补齐完整快照。
let policyOnly = false;
let revision = 0;
const failed = ref(false);
async function load() {
  const id = ++revision;
  policyOnly = props.group === "auto";
  failed.value = false;
  // 即便统计刷新失败也销毁上次输入的清空确认词，避免误操作。
  erase.value = "";
  try {
    const result = await call<Config>("config", {
      page: "storage",
      policyOnly,
    });
    if (id !== revision) return;
    savedPolicy.value = JSON.stringify(result.policy);
    info.value = result;
  } catch (e) {
    if (id !== revision) return;
    info.value = undefined;
    failed.value = true;
    throw e;
  }
}
onMounted(load);
async function change(action: string, extra: object = {}) {
  if (waiting.value) return;
  waiting.value = true;
  try {
    await call("settings", { action, ...extra });
    emit("changed");
    await load();
    message.value = msg("ui.settings.saved2");
  } finally {
    waiting.value = false;
  }
}
</script>
<template>
  <ReadFailure v-if="failed" @retry="load" />
  <StoragePanel
    v-if="info && ['storage', 'location'].includes(group)"
    :usage="info"
    :location="group === 'location'"
    :waiting="waiting"
    @action="change"
    @section="emit('section', $event)"
    @tab="emit('tab', $event)"
  />
  <section
    class="stack panel storage-options"
    :class="{ 'storage-policy': group === 'auto' }"
    v-if="['mailboxes', 'manual', 'auto'].includes(group) && info?.policy"
  >
    <template v-if="group === 'mailboxes'"
      ><div class="bar">
        <h3 class="grow">{{ msg("ui.settings.accountStorage") }}</h3>
        <button data-subpage="manual" @click="emit('tab', 'manual')">
          <Trash2 />{{ msg("ui.settings.manualCleanup") }}
        </button>
      </div>
      <small v-if="!info.mailboxes.length">{{
        msg("ui.settings.noMailboxCache")
      }}</small>
      <div
        v-for="box in info.mailboxes"
        :key="box.key"
        class="bar wrap mailbox-cache"
      >
        <MailBadge
          :account="prefs.accounts.find((a) => a.key === box.key)"
          :size="26"
        />
        <span class="grow"
          >{{
            prefs.accounts.find((a) => a.key === box.key)?.email ||
            box.address ||
            msg("ui.settings.removedAccount")
          }}<small
            >{{ msg("ui.settings.files2") }} {{ size(box.files) }} ·
            {{ msg("ui.settings.images") }} {{ size(box.images) }} ·
            {{ msg("ui.settings.results") }} {{ size(box.results) }}</small
          ></span
        >
        <div class="cache-amount">
          <b>{{ size(box.bytes) }}</b>
          <small>{{ box.messages }} {{ msg("ui.settings.messages2") }}</small>
        </div>
        <button
          v-if="box.pictureCount"
          :disabled="waiting"
          @click="change('mailboxPictures', { key: box.key })"
        >
          <Trash2 />{{ msg("ui.settings.clearImages") }}
        </button>
        <button
          class="outline"
          :disabled="waiting"
          v-if="box.cached"
          @click="change('cache', { key: box.key })"
        >
          <Trash2 />{{ msg("ui.settings.clearCache2") }} ({{ box.cached }})
        </button>
      </div>
    </template>
    <button
      v-if="group === 'manual'"
      class="back-to-cache"
      @click="emit('tab', 'mailboxes')"
    >
      <ChevronLeft />{{ msg("ui.settings.backToAccountCache") }}
    </button>
    <details
      v-if="group === 'manual'"
      data-subpage="manual"
      class="panel active"
      open
    >
      <summary>{{ msg("ui.settings.manualCleanup") }}</summary>
      <p>
        {{ msg("ui.settings.clearingTheCacheKeepsLocalDraftsAnd") }}
      </p>
      <button
        class="outline"
        :disabled="waiting || !info.cached"
        @click="change('cache', { all: true })"
      >
        {{ msg("ui.settings.clearAllAccountCaches") }} ({{ info.cached }})
      </button>
      <section class="erase-zone stack">
        <h3 class="bar">
          <TriangleAlert />{{ msg("ui.settings.permanentDeletion") }}
        </h3>
        <p>
          {{
            msg("ui.settings.erasingLocalMailPermanentlyDeletesMessagesDrafts")
          }}
        </p>
        <div class="bar wrap">
          <input
            class="grow"
            v-model="erase"
            autocomplete="off"
            :aria-label="msg('ui.settings.deletionConfirmation')"
            :placeholder="msg('ui.settings.typeDeleteOwl')"
          /><button
            class="danger"
            :disabled="waiting || erase !== 'DELETE OWL'"
            @click="change('eraseLocal', { confirm: erase })"
          >
            <Trash2 />{{ msg("ui.settings.eraseLocalMail") }}
          </button>
        </div>
      </section>
    </details>
    <template v-if="group === 'auto'"
      ><SettingsRow :title="msg('ui.settings.scheduledMaintenance')"
        ><input role="switch" type="checkbox" v-model="info.policy.enabled"
      /></SettingsRow>
      <small>{{ msg("ui.settings.runsWhenIdleAfterLaunchOrSaving") }}</small>
      <template v-if="info.policy.enabled">
        <small>{{
          msg("ui.settings.zeroDaysDisablesExpiryOriginalMailAttachments")
        }}</small>
        <div class="retention-settings">
          <h3 class="bar">
            <CalendarClock />{{ msg("ui.settings.retentionPeriods") }}
          </h3>
          <label
            v-for="(label, k) in {
              log_days: msg('ui.settings.logs'),

              task_days: msg('ui.settings.completedTasks'),
              report_days: msg('ui.settings.reports'),
              analysis_days: msg('ui.settings.analysis2'),
              content_days: msg('ui.settings.contentLog'),
            }"
            >{{ label }} · {{ msg("ui.settings.days")
            }}<select v-model.number="info.policy[k]" :aria-label="label">
              <option v-for="n in keepDays[k]" :value="n">
                {{ n || msg("ui.settings.noLimit") }}
              </option>
            </select></label
          >
          <label
            >{{ msg("ui.settings.logStorage")
            }}<select v-model.number="info.policy.log_kib">
              <option v-for="n in [0, 64, 128, 256]" :value="n">
                {{ n ? n + " KiB" : msg("ui.settings.noLimit") }}
              </option>
            </select></label
          >
          <label
            >{{ msg("ui.settings.reclaimUnreferencedFiles")
            }}<input type="checkbox" v-model="info.policy.orphans"
          /></label></div
      ></template>
      <h3 class="bar ruled"><Download />{{ msg("ui.settings.updates") }}</h3>
      <small>{{
        msg("ui.settings.installedUpgradesAreReclaimedAtLaunchIncomplete")
      }}</small>
      <h3 class="bar ruled"><Image />{{ msg("ui.settings.remoteImages") }}</h3>
      <small>{{
        msg("ui.settings.independentOfMaintenanceOnlyTrustedImagesAre")
      }}</small>
      <label
        >{{ msg("ui.settings.diskCapacity")
        }}<select data-picture-cap v-model.number="info.policy.image_mib">
          <option v-for="n in [0, 64, 128, 256, 512]" :value="n">
            {{ n ? n + " MiB" : msg("ui.settings.disableDiskCache") }}
          </option>
        </select></label
      >
      <label v-if="info.policy.image_mib > 0"
        >{{ msg("ui.settings.retention2")
        }}<select data-picture-days v-model.number="info.policy.image_days">
          <option v-for="n in keepDays.image_days" :value="n">
            {{ n }} {{ msg("ui.settings.days") }}
          </option>
        </select></label
      >
      <div class="bar wrap ruled maintenance-actions">
        <button
          class="primary"
          data-maintenance-save
          :disabled="waiting || !maintenanceDirty"
          @click="change('maintenance', { value: info.policy })"
        >
          <Save />{{ msg("ui.common.saveSettings") }}
        </button>
        <button
          v-if="maintenanceDirty"
          :disabled="waiting"
          data-maintenance-reset
          @click="undoMaintenance"
        >
          <X />{{ msg("ui.common.discardChanges") }}
        </button>
        <button
          v-if="!maintenanceDirty && info.policy.enabled"
          class="outline"
          :disabled="waiting"
          @click="change('maintainNow')"
        >
          <RefreshCw />{{ msg("ui.settings.runCleanupNow") }}
        </button>
        <small>{{
          maintenanceDirty
            ? msg("ui.settings.unsaved")
            : info.lastRun
              ? msg("ui.settings.lastRun") +
                new Date(info.lastRun * 1000).toLocaleString(currentLanguage.format)
              : msg("ui.settings.never")
        }}</small>
      </div></template
    >
  </section>
  <small role="status" v-if="message">{{ message }}</small>
</template>
<style scoped>
.back-to-cache {
  align-self: flex-start;
}

.storage-options .mailbox-cache {
  padding: 12px 0 0;
  border-top: 1px solid var(--edge);
  gap: 12px;
}
.mailbox-cache .grow {
  min-width: min(210px, 100%);
  overflow-wrap: anywhere;
  font-weight: 500;
}
.mailbox-cache small {
  display: block;
  margin-top: 4px;
  line-height: 1.5;
  font-weight: 400;
}
.cache-amount {
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.storage-options details.panel {
  border: none;
  padding: 0;
}
.storage-options details p {
  font-size: 13px;
  line-height: 1.6;
  color: var(--sub);
}
.storage-options details .erase-zone {
  border-top: 1px solid var(--edge);
  margin-top: 22px;
  padding-top: 16px;
  gap: 10px;
}
.erase-zone h3 {
  color: var(--error);
}
.erase-zone p {
  margin: 0;
}
.erase-zone input.grow {
  min-width: min(190px, 100%);
}
.storage-policy h3 svg {
  color: var(--accent);
}
.storage-policy small {
  line-height: 1.55;
}
.storage-policy .retention-settings {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px 24px;
  background: var(--page);
  padding: 14px;
  border-radius: 8px;
}
.retention-settings h3,
.retention-settings label:last-child {
  grid-column: 1/-1;
}
.storage-policy .retention-settings label,
.storage-policy > label {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  align-items: center;
  flex-wrap: wrap;
}
.storage-policy .retention-settings select {
  width: min(128px, 100%);
}
.storage-policy .maintenance-actions {
  position: sticky;
  bottom: 0;
  background: var(--list);
  padding-block: 10px;
  z-index: 2;
}
.maintenance-actions small {
  margin-left: auto;
}
@container (max-width:650px) {
  .storage-policy .retention-settings {
    grid-template-columns: minmax(0, 1fr);
  }
  .mailbox-cache .grow {
    flex-basis: calc(100% - 42px);
    min-width: 0;
  }
}
</style>
