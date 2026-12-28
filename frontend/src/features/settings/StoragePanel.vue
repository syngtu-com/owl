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
import { call, t, initial } from "../../bridge";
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
    ? t("开发版不访问正式版缓存", "Release cache excluded in development")
    : u.packages == null
      ? t("暂时无法统计，未计入总量", "Unavailable, excluded from total")
      : t("安装包 ", "Packages ") +
        storageSize(u.packages) +
        t(" · 临时下载 ", " · Downloads ") +
        storageSize(u.partial ?? 0);
  return [
    row(
      "mail",
      "var(--accent)",
      t("邮件及元数据", "Mail and metadata"),
      u.messages +
        t(" 封 · ", " messages · ") +
        u.cached +
        t(" 封服务器缓存", " cached"),
      t("查看邮箱缓存", "View account cache"),
      u.mailSize,
    ),
    row(
      "orphans",
      "var(--success)",
      t("附件", "Attachments"),
      u.attachments +
        t(" 个 · ", " files · ") +
        count("orphans") +
        t(" 个未引用", " unused"),
      t("清理未引用", "Clear unused"),
      u.files,
    ),
    row(
      "pictures",
      "var(--info)",
      t("远程图片", "Remote images"),
      count("pictures") + t(" 张 · 持续信任的普通图片", " · Trusted images"),
      t("清除图片", "Clear images"),
    ),
    row(
      "updates",
      "var(--star)",
      t("升级缓存", "Updates"),
      updateHint,
      t("清理升级缓存", "Clear updates"),
      u.updateSize,
    ),
    row(
      "analyses",
      "var(--unread)",
      t("邮件分析", "Analysis"),
      count("analyses") + t(" 条 · 译文与摘要", " · Translation and summary"),
      t("清除分析", "Clear analysis"),
    ),
    row(
      "reports",
      "var(--success)",
      t("智能报告", "Reports"),
      count("reports") + t(" 份 · 日报与周报", " · Daily and weekly"),
      t("清除报告", "Clear reports"),
    ),
    row(
      "chats",
      "var(--accent)",
      t("AI 会话", "AI chats"),
      count("chats") + t(" 个会话", " chats"),
      t("清除会话", "Clear chats"),
    ),
    row(
      "calls",
      "var(--sub)",
      t("AI 调用日志", "AI call logs"),
      count("calls") + t(" 条 · 保留用量统计", " · Keep usage statistics"),
      t("清除调用日志", "Clear call logs"),
    ),
    row(
      "tasks",
      "var(--star)",
      t("自动化任务", "Automation"),
      count("tasks") +
        t(" 项可清理 · 保留未完成任务", " · Keep unfinished jobs"),
      t("清理已结束", "Clear finished"),
    ),
    row(
      "content",
      "var(--warning)",
      t("内容操作记录", "Content history"),
      count("content") + t(" 条 · 保留安全规则", " · Keep security rules"),
      t("清除记录", "Clear history"),
    ),
    row(
      "runtime",
      "var(--info)",
      t("运行日志", "Runtime logs"),
      u.temporary
        ? t("只保存在内存", "Memory only")
        : count("runtime") +
            t(" 条 · 含日志库基础空间", " · Includes database overhead"),
      t("清除运行日志", "Clear runtime logs"),
    ),
    row(
      "work",
      "var(--success)",
      t("工作数据", "Work data"),
      t(
        "待办、四象限、签名和模板",
        "Tasks, quadrants, signatures and templates",
      ),
      "",
      u.workSize,
    ),
    row(
      "system",
      "var(--outline)",
      t("系统数据", "System data"),
      t(
        "配置、索引、其他数据及运行文件",
        "Configuration, indexes and runtime files",
      ),
      "",
      u.systemSize,
    ),
  ];
});
</script>
<template>
  <div v-if="location" class="storage-paths panel stack">
    <div class="bar">
      <FolderOpen /><b class="grow">{{ t("邮件数据", "Mail data") }}</b
      ><small>{{
        usage.custom
          ? t("自定义位置", "Custom location")
          : t("默认位置", "Default location")
      }}</small>
    </div>
    <code>{{ usage.home }}</code>
    <small>{{
      t(
        "包含全部邮箱、邮件、附件、签名、模板、AI 会话、待办、自动化记录和偏好设置。",
        "Includes all accounts, mail, attachments, signatures, templates, AI chats, tasks, automation history and preferences.",
      )
    }}</small>
    <div class="bar ruled">
      <ScrollText /><b class="grow">{{ t("运行日志", "Runtime logs") }}</b
      ><small>{{
        usage.temporary
          ? t("只保存在内存", "Memory only")
          : usage.separateLog
            ? t("单独存放", "Stored separately")
            : t("与邮件统一存放", "Stored with mail")
      }}</small>
    </div>
    <code v-if="!usage.temporary">{{ usage.logHome }}</code>
    <div class="bar wrap ruled">
      <button
        class="primary"
        :disabled="waiting"
        @click="emit('action', 'relocate')"
      >
        <HardDrive />{{ t("更改位置", "Move storage") }}
      </button>
      <button @click="call('destination', { id: 'storage' })">
        <ExternalLink />{{ t("打开文件夹", "Open folder") }}
      </button>
      <button
        :disabled="waiting || !usage.custom"
        @click="emit('action', 'defaultLocation')"
      >
        <RefreshCw />{{ t("恢复默认位置", "Restore default location") }}
      </button>
      <button
        v-if="usage.separateLog"
        :disabled="waiting"
        @click="emit('action', 'migrateLog')"
      >
        {{ t("迁移运行日志", "Move runtime logs") }}
      </button>
    </div>
    <small>{{
      t(
        "更改位置会一同迁移邮件库和运行日志。目录指针、启动锁、手动备份和已另存的文件保留原处。加密凭据库保留在初始目录。",
        "Moving storage moves the mail database and logs. The directory pointer, startup lock, backups, exported files and encrypted vault stay in place.",
      )
    }}</small>
    <button @click="emit('section', 'credentials')">
      <KeyRound />{{ t("查看凭据安全", "View credential security") }}
    </button>
  </div>
  <template v-else>
    <div class="panel usage-overview">
      <div class="bar">
        <HardDrive /><b class="grow">{{ t("本机占用", "Local storage") }}</b
        ><strong>{{ storageSize(usage.disk + usage.updateSize) }}</strong>
      </div>
      <div
        class="usage-meter"
        role="img"
        :aria-label="t('存储占用分类', 'Storage breakdown')"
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
            >{{ t("可清理缓存", "Reclaimable cache") }}
            {{ storageSize(cleanable) }}</b
          >
          <small>{{
            t(
              "仅清理远程图片副本和闲置升级文件，保留邮件、附件与会话。",
              "Only remote images and unused updates. Mail, files and conversations are kept.",
            )
          }}</small>
        </div>
        <button
          data-disposable
          :disabled="waiting || !cleanable"
          @click="
            emit('action', 'disposable', { updates: bytes('updates') > 0 })
          "
        >
          <Trash2 />{{ t("清理缓存", "Clear cache") }}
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
            >{{ t("数据库可整理约", "Reclaimable database space") }}
            {{ storageSize(usage.unused) }}</b
          >
          <small
            >{{ t("空闲页", "Free pages") }}
            {{ storageSize(usage.freePages) }} ·
            {{ t("未引用附件", "Unused attachments") }}
            {{ storageSize(bytes("orphans"))
            }}{{ t("，已包含在上方分类中。", ", included above.") }}</small
          >
        </div>
        <button
          :disabled="waiting || !usage.unused"
          @click="emit('action', 'compact')"
        >
          <RefreshCw />{{ t("整理空间", "Compact") }}
        </button>
      </div>
      <small>{{
        t(
          "按邮件库、日志库与升级下载文件统计。清理后的空闲页可复用，整理后才可能缩小文件。同一邮箱内相同的图片只计一次。",
          "Totals include the mail database, logs and updates. Free pages can be reused. Compaction may shrink files. Duplicate images count once per account.",
        )
      }}</small>
    </div>
    <div class="bar panel storage-link">
      <FolderOpen /><span class="grow ellipsis" :title="usage.home">{{
        usage.home
      }}</span
      ><button @click="emit('tab', 'location')">
        <ChevronRight />{{ t("存储位置", "Storage location") }}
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
