<script setup lang="ts">
// 同一统计快照提供分类、容量条和操作范围。@author Andersen
import { computed } from "vue";
import {
  ChevronRight,
  HardDrive,
  Trash2,
  RefreshCw,
  ExternalLink,
  KeyRound,
  FolderOpen,
  ScrollText,
  Database,
} from "lucide-vue-next";
import { call, initial, msg } from "../../bridge";
export type StorageInfo = {
  home: string;
  logHome: string;
  custom: boolean;
  separateLog: boolean;
  temporary: boolean;
  disk: number;
  messages: number;
  cached: number;
  attachments: number;
  files: number;
  unused: number;
  freePages: number;
  mailSize: number;
  systemSize: number;
  workSize: number;
  updateSize: number;
  packages: number | null;
  partial: number | null;
  categories: [string, number, number][];
};
const props = defineProps<{
  usage: StorageInfo;
  location: boolean;
  waiting: boolean;
}>();
const emit = defineEmits<{
  action: [string, object?];
  section: [string];
  tab: [string];
}>();
import { storageSize } from "./storageSize";
const categories = computed(
  () => new Map(props.usage.categories?.map(([k, n, b]) => [k, { n, b }])),
);
const count = (k: string) => categories.value.get(k)?.n ?? 0;
const bytes = (k: string) => categories.value.get(k)?.b ?? 0;
const cleanable = computed(() => bytes("pictures") + bytes("updates"));
const rows = computed(() => {
  const u = props.usage;
  const row = (
    key: string,
    color: string,
    label: string,
    hint: string,
    action = "",
    amount = bytes(key),
  ) => ({ key, color, label, hint, action, amount });
  const updateHint = initial.value?.debug
    ? msg("ui.settings.releaseCacheExcludedInDevelopment")
    : u.packages == null
      ? msg("ui.settings.unavailableExcludedFromTotal")
      : msg("ui.settings.packages") +
        storageSize(u.packages) +
        msg("ui.settings.downloads") +
        storageSize(u.partial ?? 0);
  return [
    row(
      "mail",
      "var(--accent)",
      msg("ui.settings.mailAndMetadata"),
      u.messages +
        msg("ui.settings.messages") +
        u.cached +
        msg("ui.settings.cached"),
      msg("ui.settings.viewAccountCache"),
      u.mailSize,
    ),
    row(
      "orphans",
      "var(--success)",
      msg("ui.common.attachments"),
      u.attachments +
        msg("ui.settings.files") +
        count("orphans") +
        msg("ui.settings.unused"),
      msg("ui.settings.clearUnused"),
      u.files,
    ),
    row(
      "pictures",
      "var(--info)",
      msg("ui.common.remoteImages"),
      count("pictures") + msg("ui.settings.trustedImages"),
      msg("ui.settings.clearImages"),
    ),
    row(
      "updates",
      "var(--star)",
      msg("ui.settings.updates"),
      updateHint,
      msg("ui.settings.clearUpdates"),
      u.updateSize,
    ),
    row(
      "analyses",
      "var(--unread)",
      msg("ui.settings.analysis"),
      count("analyses") + msg("ui.settings.translationAndSummary"),
      msg("ui.settings.clearAnalysis"),
    ),
    row(
      "reports",
      "var(--success)",
      msg("ui.common.reports"),
      count("reports") + msg("ui.settings.dailyAndWeekly"),
      msg("ui.settings.clearReports"),
    ),
    row(
      "chats",
      "var(--accent)",
      msg("ui.settings.aiChats"),
      count("chats") + msg("ui.settings.chats"),
      msg("ui.settings.clearChats"),
    ),
    row(
      "calls",
      "var(--sub)",
      msg("ui.settings.aiCallLogs"),
      count("calls") + msg("ui.settings.keepUsageStatistics"),
      msg("ui.settings.clearCallLogs"),
    ),
    row(
      "tasks",
      "var(--star)",
      msg("ui.settings.automation"),
      count("tasks") + msg("ui.settings.keepUnfinishedJobs"),
      msg("ui.settings.clearFinished"),
    ),
    row(
      "content",
      "var(--warning)",
      msg("ui.settings.contentHistory"),
      count("content") + msg("ui.settings.keepSecurityRules"),
      msg("ui.settings.clearHistory"),
    ),
    row(
      "runtime",
      "var(--info)",
      msg("ui.settings.runtimeLogs"),
      u.temporary
        ? msg("ui.settings.memoryOnly")
        : count("runtime") + msg("ui.settings.includesDatabaseOverhead"),
      msg("ui.settings.clearRuntimeLogs"),
    ),
    row(
      "work",
      "var(--success)",
      msg("ui.settings.workData"),
      msg("ui.settings.tasksQuadrantsSignaturesAndTemplates"),
      "",
      u.workSize,
    ),
    row(
      "system",
      "var(--outline)",
      msg("ui.settings.systemData"),
      msg("ui.settings.configurationIndexesAndRuntimeFiles"),
      "",
      u.systemSize,
    ),
  ];
});
</script>
<template>
  <div v-if="location" class="storage-paths panel stack">
    <div class="bar">
      <FolderOpen /><b class="grow">{{ msg("ui.settings.mailData") }}</b
      ><small>{{
        usage.custom
          ? msg("ui.settings.customLocation")
          : msg("ui.settings.defaultLocation")
      }}</small>
    </div>
    <code>{{ usage.home }}</code>
    <small>{{
      msg("ui.settings.includesAllAccountsMailAttachmentsSignaturesTemplates")
    }}</small>
    <div class="bar ruled">
      <ScrollText /><b class="grow">{{ msg("ui.settings.runtimeLogs") }}</b
      ><small>{{
        usage.temporary
          ? msg("ui.settings.memoryOnly")
          : usage.separateLog
            ? msg("ui.settings.storedSeparately")
            : msg("ui.settings.storedWithMail")
      }}</small>
    </div>
    <code v-if="!usage.temporary">{{ usage.logHome }}</code>
    <div class="bar wrap ruled">
      <button
        class="primary"
        :disabled="waiting"
        @click="emit('action', 'relocate')"
      >
        <HardDrive />{{ msg("ui.settings.moveStorage") }}
      </button>
      <button @click="call('destination', { id: 'storage' })">
        <ExternalLink />{{ msg("ui.settings.openFolder") }}
      </button>
      <button
        :disabled="waiting || !usage.custom"
        @click="emit('action', 'defaultLocation')"
      >
        <RefreshCw />{{ msg("ui.settings.restoreDefaultLocation") }}
      </button>
      <button
        v-if="usage.separateLog"
        :disabled="waiting"
        @click="emit('action', 'migrateLog')"
      >
        {{ msg("ui.settings.moveRuntimeLogs") }}
      </button>
    </div>
    <small>{{ msg("ui.settings.movingStorageMovesTheMailDatabaseAnd") }}</small>
    <button @click="emit('section', 'credentials')">
      <KeyRound />{{ msg("ui.settings.viewCredentialSecurity") }}
    </button>
  </div>
  <template v-else>
    <div class="panel usage-overview">
      <div class="bar">
        <HardDrive /><b class="grow">{{ msg("ui.settings.localStorage") }}</b
        ><strong>{{ storageSize(usage.disk + usage.updateSize) }}</strong>
      </div>
      <div
        class="usage-meter"
        role="img"
        :aria-label="msg('ui.settings.storageBreakdown')"
      >
        <i
          v-for="r in rows"
          :key="r.key"
          :style="{ background: r.color, flexGrow: r.amount }"
          :title="r.label + ' · ' + storageSize(r.amount)"
        />
      </div>
      <div class="bar wrap storage-summary">
        <div class="grow">
          <b
            >{{ msg("ui.settings.reclaimableCache") }}
            {{ storageSize(cleanable) }}</b
          >
          <small>{{
            msg("ui.settings.onlyRemoteImagesAndUnusedUpdatesMail")
          }}</small>
        </div>
        <button
          data-disposable
          :disabled="waiting || !cleanable"
          @click="
            emit('action', 'disposable', { updates: bytes('updates') > 0 })
          "
        >
          <Trash2 />{{ msg("ui.settings.clearCache") }}
        </button>
      </div>
      <div class="usage-rows ruled">
        <div
          v-for="r in rows"
          :key="r.key"
          class="usage-row"
          :data-category="r.key"
        >
          <b><i :style="{ background: r.color }" />{{ r.label }}</b
          ><small>{{ r.hint }}</small>
          <span>{{ storageSize(r.amount) }}</span>
          <button
            v-if="r.action"
            :disabled="waiting || (r.key !== 'mail' && !count(r.key))"
            @click="
              r.key === 'mail'
                ? emit('tab', 'mailboxes')
                : emit('action', 'clearCategory', { category: r.key })
            "
          >
            <component :is="r.key === 'mail' ? ChevronRight : Trash2" />{{
              r.action
            }}
          </button>
        </div>
      </div>
      <div class="bar wrap ruled storage-summary">
        <Database />
        <div class="grow">
          <b
            >{{ msg("ui.settings.reclaimableDatabaseSpace") }}
            {{ storageSize(usage.unused) }}</b
          >
          <small
            >{{ msg("ui.settings.freePages") }}
            {{ storageSize(usage.freePages) }} ·
            {{ msg("ui.settings.unusedAttachments") }}
            {{ storageSize(bytes("orphans"))
            }}{{ msg("ui.settings.includedAbove") }}</small
          >
        </div>
        <button
          :disabled="waiting || !usage.unused"
          @click="emit('action', 'compact')"
        >
          <RefreshCw />{{ msg("ui.settings.compact2") }}
        </button>
      </div>
      <small>{{
        msg("ui.settings.totalsIncludeTheMailDatabaseLogsAnd")
      }}</small>
    </div>
    <div class="bar panel storage-link">
      <FolderOpen /><span class="grow ellipsis" :title="usage.home">{{
        usage.home
      }}</span
      ><button @click="emit('tab', 'location')">
        <ChevronRight />{{ msg("ui.settings.storageLocation") }}
      </button>
    </div>
  </template>
</template>

<style scoped>
.storage-paths .bar > svg,
.usage-overview > .bar > svg,
.storage-link > svg {
  color: var(--accent);
}
.storage-paths code {
  display: block;
  font-size: 13px;
  padding: 10px 12px;
  user-select: text;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  background: var(--field);
  border-radius: 8px;
}
.storage-paths .grow,
.storage-link .grow {
  min-width: 0;
  overflow-wrap: anywhere;
}
.usage-overview .usage-meter {
  border-radius: 5px;
  margin: 14px 0;
}
.usage-meter i {
  flex-basis: 0;
}
.usage-overview .storage-summary:not(.ruled) {
  background: var(--page);
  padding: 12px;
  border-radius: 8px;
}
.storage-summary .grow {
  min-width: min(180px, 100%);
}
.usage-overview .storage-summary small {
  line-height: 1.55;
}
.usage-overview .usage-row {
  border-radius: 6px;
  padding-inline: 5px;
}
.usage-overview .usage-row:hover,
.usage-overview .usage-row:focus-within {
  background: var(--hover);
}
.usage-overview strong,
.usage-overview .storage-summary b {
  font-variant-numeric: tabular-nums;
}
.usage-overview .usage-row > span {
  color: var(--text);
}
.usage-overview .usage-row button {
  min-height: 30px;
  height: 30px;
}
.usage-overview .usage-row > small {
  overflow-wrap: anywhere;
}
@container (min-width:601px) {
  .usage-overview .usage-row {
    grid-template-columns: 134px minmax(0, 1fr) 90px 119px;
  }
}
@container (max-width:410px) {
  .usage-overview .usage-row {
    grid-template-columns: minmax(0, 1fr) auto;
  }
  .usage-overview .usage-row > button {
    grid-row: 2;
    grid-column: 2;
  }
  .usage-overview .usage-row > small {
    grid-column: 1;
    grid-row: 2;
  }
}
</style>
