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
import { t, initial, call } from "../../bridge";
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
    message.value = t("已保存", "Saved");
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
        <h3 class="grow">{{ t("分邮箱占用", "Account storage") }}</h3>
        <button data-subpage="manual" @click="emit('tab', 'manual')">
          <Trash2 />{{ t("手动清理", "Manual cleanup") }}
        </button>
      </div>
      <small v-if="!info.mailboxes.length">{{
        t("暂无邮箱缓存", "No mailbox cache")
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
            t("已移除的邮箱", "Removed account")
          }}<small
            >{{ t("附件", "Files") }} {{ size(box.files) }} ·
            {{ t("图片", "Images") }} {{ size(box.images) }} ·
            {{ t("分析与报告", "Results") }} {{ size(box.results) }}</small
          ></span
        >
        <div class="cache-amount">
          <b>{{ size(box.bytes) }}</b>
          <small>{{ box.messages }} {{ t("封邮件", "messages") }}</small>
        </div>
        <button
          v-if="box.pictureCount"
          :disabled="waiting"
          @click="change('mailboxPictures', { key: box.key })"
        >
          <Trash2 />{{ t("清除图片", "Clear images") }}
        </button>
        <button
          class="outline"
          :disabled="waiting"
          v-if="box.cached"
          @click="change('cache', { key: box.key })"
        >
          <Trash2 />{{ t("清除缓存", "Clear cache") }} ({{ box.cached }})
        </button>
      </div>
    </template>
    <button
      v-if="group === 'manual'"
      class="back-to-cache"
      @click="emit('tab', 'mailboxes')"
    >
      <ChevronLeft />{{ t("返回邮箱缓存", "Back to account cache") }}
    </button>
    <details
      v-if="group === 'manual'"
      data-subpage="manual"
      class="panel active"
      open
    >
      <summary>{{ t("手动清理", "Manual cleanup") }}</summary>
      <p>
        {{
          t(
            "清除缓存保留本机草稿和已发副本，已下载邮件上的本地标记会丢失。",
            "Clearing the cache keeps local drafts and sent copies but removes local flags on downloaded messages.",
          )
        }}
      </p>
      <button
        class="outline"
        :disabled="waiting || !info.cached"
        @click="change('cache', { all: true })"
      >
        {{ t("清除所有邮箱缓存", "Clear all account caches") }} ({{
          info.cached
        }})
      </button>
      <section class="erase-zone stack">
        <h3 class="bar">
          <TriangleAlert />{{ t("永久删除本地数据", "Permanent deletion") }}
        </h3>
        <p>
          {{
            t(
              "清空本地邮件会永久删除所有邮箱的本地邮件、草稿、附件和关联审批记录，请先备份。",
              "Erasing local mail permanently deletes messages, drafts, attachments and associated approvals for all accounts. Back up first.",
            )
          }}
        </p>
        <div class="bar wrap">
          <input
            class="grow"
            v-model="erase"
            autocomplete="off"
            :aria-label="t('清空本地邮件确认词', 'Deletion confirmation')"
            :placeholder="t('输入 DELETE OWL', 'Type DELETE OWL')"
          /><button
            class="danger"
            :disabled="waiting || erase !== 'DELETE OWL'"
            @click="change('eraseLocal', { confirm: erase })"
          >
            <Trash2 />{{ t("清空本地邮件", "Erase local mail") }}
          </button>
        </div>
      </section>
    </details>
    <template v-if="group === 'auto'"
      ><SettingsRow :title="t('自动清理', 'Scheduled maintenance')"
        ><input role="switch" type="checkbox" v-model="info.policy.enabled"
      /></SettingsRow>
      <small>{{
        t(
          "首次在启动或保存后的空闲检查时运行，之后每隔 24 小时到期，空闲时执行。应用关闭期间不会执行。",
          "Runs when idle after launch or saving, then every 24 hours while running.",
        )
      }}</small>
      <template v-if="info.policy.enabled">
        <small>{{
          t(
            "保留天数为 0 表示不按时间清理。原始邮件、附件和草稿不会被定期删除。",
            "Zero days disables expiry. Original mail, attachments and drafts are kept.",
          )
        }}</small>
        <div class="retention-settings">
          <h3 class="bar">
            <CalendarClock />{{ t("保留期限", "Retention periods") }}
          </h3>
          <label
            v-for="(label, k) in {
              log_days: t('日志', 'Logs'),

              task_days: t('已完成任务', 'Completed tasks'),
              report_days: t('报告', 'Reports'),
              analysis_days: t('分析结果', 'Analysis'),
              content_days: t('内容记录', 'Content log'),
            }"
            >{{ label }} · {{ t("天", "days")
            }}<select v-model.number="info.policy[k]" :aria-label="label">
              <option v-for="n in keepDays[k]" :value="n">
                {{ n || t("不限", "No limit") }}
              </option>
            </select></label
          >
          <label
            >{{ t("日志库容量", "Log storage")
            }}<select v-model.number="info.policy.log_kib">
              <option v-for="n in [0, 64, 128, 256]" :value="n">
                {{ n ? n + " KiB" : t("不限", "No limit") }}
              </option>
            </select></label
          >
          <label
            >{{ t("清理未被邮件引用的附件", "Reclaim unreferenced files")
            }}<input type="checkbox" v-model="info.policy.orphans"
          /></label></div
      ></template>
      <h3 class="bar ruled"><Download />{{ t("升级缓存", "Updates") }}</h3>
      <small>{{
        t(
          "正式版启动后自动回收已安装的更新包。中断或取消的下载保留至少 24 小时。正在使用和归属不明的文件会保留。",
          "Installed upgrades are reclaimed at launch. Incomplete downloads are retained at least 24 hours. In-use and unknown files are kept.",
        )
      }}</small>
      <h3 class="bar ruled">
        <Image />{{ t("远程图片缓存", "Remote images") }}
      </h3>
      <small>{{
        t(
          "独立于自动清理。只保存持续授权的普通图片，超限优先淘汰旧图片。关闭磁盘缓存会清除已保存的图片副本。",
          "Independent of maintenance. Only trusted images are cached. Turning caching off clears saved copies.",
        )
      }}</small>
      <label
        >{{ t("磁盘容量", "Disk capacity")
        }}<select data-picture-cap v-model.number="info.policy.image_mib">
          <option v-for="n in [0, 64, 128, 256, 512]" :value="n">
            {{ n ? n + " MiB" : t("关闭磁盘缓存", "Disable disk cache") }}
          </option>
        </select></label
      >
      <label v-if="info.policy.image_mib > 0"
        >{{ t("保留时间", "Retention")
        }}<select data-picture-days v-model.number="info.policy.image_days">
          <option v-for="n in keepDays.image_days" :value="n">
            {{ n }} {{ t("天", "days") }}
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
          <Save />{{ t("保存设置", "Save settings") }}
        </button>
        <button
          v-if="maintenanceDirty"
          :disabled="waiting"
          data-maintenance-reset
          @click="undoMaintenance"
        >
          <X />{{ t("撤销更改", "Discard changes") }}
        </button>
        <button
          v-if="!maintenanceDirty && info.policy.enabled"
          class="outline"
          :disabled="waiting"
          @click="change('maintainNow')"
        >
          <RefreshCw />{{ t("立即清理", "Run cleanup now") }}
        </button>
        <small>{{
          maintenanceDirty
            ? t("尚未保存", "Unsaved")
            : info.lastRun
              ? t("上次执行 · ", "Last run · ") +
                new Date(info.lastRun * 1000).toLocaleString()
              : t("暂无记录", "Never")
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
