<script setup lang="ts">
// 仅检索内置页面和关键词。输入不进入邮件搜索、模型请求或窗口持久化。@author Andersen
import { plainKey } from "../../shared/composables/keyboard";
import { computed, ref, watch, nextTick, onMounted, onUnmounted } from "vue";
import { Search, CornerDownLeft, X, ChevronRight } from "lucide-vue-next";
import { t } from "../../bridge";
import { primaryKey } from "../../platform/desktopInput";
import { revealMenuItem } from "../../shared/ui/menuScroll";
import type { SettingsPage } from "./registry";
const props = defineProps<{ pages: SettingsPage[] }>();
const emit = defineEmits<{ seek: [page: string, tab: string] }>();
const field = ref<HTMLInputElement>(),
  query = ref(""),
  selected = ref(0),
  expanded = ref(false);
const mac = navigator.platform.includes("Mac");
const terms: Record<string, string> = {
  accounts:
    "添加邮箱 登录 授权 Outlook MSN Microsoft Gmail QQ IMAP SMTP OAuth sign in mailbox",
  ai: "模型 供应商 密钥 OpenAI DeepSeek 豆包 通义千问 API Key 配置 API 地址 模型 ID api endpoint model",
  calls: "模型调用 请求日志 API 日志 AI 调用 日志 API calls model calls",
  permissions: "权限 允许 拒绝 审批策略 权限管理 allow deny",
  data: "数据访问 邮件正文 附件 读取 mail access attachments",
  privacy: "隐私 脱敏 敏感数据 数据保护 privacy redaction",
  check: "权限检查 校验 permissions check",
  runs: "任务 失败 重试 自动化 任务日志 run history",
  audit: "权限 执行 记录 audit",
  logs: "运行日志 导出 错误 诊断 runtime logs export",
  retention: "日志保留 日志大小 日志天数 retention",
  mailboxes: "缓存 各邮箱占用 清空本地邮件 mailbox cache",
  auto: "自动清理 远程图片 缓存 上限 自动维护 maintenance cache",
  translation: "翻译 术语 glossary translation",
  usage: "调用次数 预算 token quota budget",
  rules: "规则 自动化 automation",
  scheduled: "周报 日报 智能报告 schedule",
  policy: "重试 待发送草稿 policy retry",
  incoming:
    "四象限 待办 分类 新邮件 重要客户 发票 会议提醒 翻译与总结 处理已有邮件 incoming",
  safety:
    "钓鱼 图片 二维码 拦截 扫描 防护 垃圾邮件过滤 垃圾邮件分类 反垃圾 垃圾箱 phishing qr spam junk filter",
  credentials: "钥匙串 凭据 密码 keychain password",
  proxy: "网络 VPN SOCKS5 HTTP proxy",
  notifications: "角标 声音 托盘 提醒 badge sound tray",
  appearance:
    "语言 界面语言 英文 英语 中文 简体中文 皮肤 自定义配色 主题 深色 浅色 列表密度 头像 跟随系统 language English Chinese theme colors density avatar",
  activity: "记录 日志 log",
  storage: "缓存 清理 占用 cache",
  location: "路径 目录 path folder",
  about:
    "自动检查更新 自动更新 升级 版本 许可 发布页 源码 商业授权 第三方许可 update version license source",
  execution: "历史 重试 任务 写回 retry",
  approvals: "审批 approval",
};
const results = computed(() => {
  // 兼容全角字符、APIKey、API-Key 等常见拼写，不扩展检索到真实用户数据。
  const normalize = (v: string) =>
    v.normalize("NFKC").toLowerCase().replace(/[-_]+/g, " ").trim();
  const words = normalize(query.value).split(/\s+/);
  return props.pages
    .flatMap((p) => {
      const tabs: Record<string, string> =
        p.id === "rules"
          ? {
              incoming: t("新邮件处理", "Incoming"),
              scheduled: t("定时报告", "Scheduled reports"),
              policy: t("执行策略", "Policy"),
            }
          : p.tabs
            ? { ...p.tabs }
            : {};
      if (p.id === "storage") tabs.retention = t("日志保留", "Log retention");
      if (!Object.keys(tabs).length) tabs[""] = p.title;
      return Object.entries(tabs).map(([tab, label]) => ({
        page: p,
        tab,
        label,
        keyword: [
          p.title,
          label,
          p.id,
          tab,
          terms[tab || p.id],
          words.length > 1 || !p.tabs ? terms[p.id] : "",
        ]
          .join(" ")
          .toLowerCase(),
      }));
    })
    .filter((row) =>
      words.every(
        (w) =>
          row.keyword.includes(w) || row.keyword.replace(/\s/g, "").includes(w),
      ),
    )
    .sort((a, b) => {
      const score = (row: typeof a) => {
        if (!words[0]) return 0;
        const label = normalize(row.label);
        if (label === words.join(" ")) return 4;
        if (words.every((w) => label.includes(w))) return 3;
        if (words.some((w) => label.includes(w))) return 2;
        return Number(
          words.some((w) => terms[row.tab]?.toLowerCase().includes(w)),
        );
      };
      return score(b) - score(a);
    });
});
watch(query, () => {
  selected.value = 0;
  expanded.value = document.activeElement === field.value;
  nextTick(scroll);
});
function scroll() {
  revealMenuItem(
    document.getElementById("setting-results"),
    document.getElementById("setting-hit-" + selected.value),
  );
}
// 快捷键唤起查找时，取消后让用户可以直接继续之前的输入。
let previous: HTMLElement | undefined;
function loseFocus() {
  expanded.value = false;
  previous = undefined;
}
function close() {
  expanded.value = false;
  field.value?.blur();
}
function choose(i: number) {
  const hit = results.value[i];
  if (!hit) return;
  close();
  previous = undefined;
  query.value = "";
  emit("seek", hit.page.id, hit.tab);
}
function key(e: KeyboardEvent) {
  if (!plainKey(e)) return;
  if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    if (e.repeat) return;
    const origin = previous;
    close();
    if (origin?.isConnected) origin.focus({ preventScroll: true });
    previous = undefined;
    return;
  }
  if (!["ArrowDown", "ArrowUp", "Enter"].includes(e.key)) return;
  e.preventDefault();
  if (e.key === "Enter") {
    if (!e.repeat) choose(selected.value);
    return;
  }
  const count = results.value.length;
  if (count)
    selected.value =
      (selected.value + (e.key === "ArrowDown" ? 1 : -1) + count) % count;
  nextTick(scroll);
}
function shortcut(e: KeyboardEvent) {
  if (
    primaryKey(e) &&
    e.key.toLowerCase() === "f" &&
    !e.defaultPrevented &&
    !document.querySelector("dialog[open]")
  ) {
    e.preventDefault();
    if (e.repeat) return;
    if (
      document.activeElement !== field.value &&
      document.activeElement instanceof HTMLElement
    )
      previous = document.activeElement;
    field.value?.focus();
    field.value?.select();
  }
}
onMounted(() => window.addEventListener("keydown", shortcut));
onUnmounted(() => window.removeEventListener("keydown", shortcut));
</script>
<template>
  <Teleport defer to="#settings-finder">
    <div class="search bar pref-finder">
      <Search /><input
        ref="field"
        role="combobox"
        autocomplete="off"
        aria-autocomplete="list"
        :aria-expanded="expanded"
        :aria-controls="expanded ? 'setting-results' : undefined"
        :aria-activedescendant="
          expanded && results.length ? 'setting-hit-' + selected : undefined
        "
        v-model="query"
        :aria-label="t('搜索设置', 'Search settings')"
        :placeholder="t('搜索设置', 'Search settings')"
        @keydown="key"
        @focus="
          expanded = true;
          nextTick(scroll);
        "
        @blur="loseFocus"
      />
      <button
        v-if="query"
        :aria-label="t('清空搜索', 'Clear search')"
        @mousedown.prevent
        @click="
          query = '';
          field?.focus();
        "
      >
        <X />
      </button>
      <kbd v-else>{{ mac ? "⌘ F" : "Ctrl F" }}</kbd>
      <div
        id="setting-results"
        class="finder-menu"
        @mousedown.prevent
        v-if="expanded"
        role="listbox"
        :aria-label="t('设置位置', 'Settings destinations')"
      >
        <div
          v-for="(hit, i) in results"
          :key="hit.page.id + '-' + hit.tab"
          :id="'setting-hit-' + i"
          role="option"
          class="bar"
          :aria-selected="i === selected"
          @mousedown.prevent
          @click="choose(i)"
          @mousemove="selected = i"
        >
          <component :is="hit.page.icon" /><template v-if="hit.tab"
            ><small>{{ hit.page.title }}</small
            ><ChevronRight
          /></template>
          <span class="grow">{{ hit.label }}</span><CornerDownLeft
            v-if="i === selected"
          />
        </div>
        <p role="status" v-if="!results.length">
          {{ t("未找到匹配的设置", "No matching settings") }}
        </p>
      </div>
    </div>
  </Teleport>
</template>
<style scoped>
.pref-finder {
  z-index: 12;
  top: 8px;
}
.finder-menu {
  position: absolute;
  top: calc(100% + 7px);
  left: 0;
  width: max(100%, min(340px, 64vw));
  max-height: min(420px, 65vh);
  padding: 5px;
  overflow: auto;
  scroll-padding-block: 6px;
  overflow-wrap: anywhere;
  overscroll-behavior: contain;
  background: var(--page);
  border: 1px solid var(--edge);
  border-radius: 12px;
  box-shadow: var(--elevation-menu);
  color: var(--text);
}
.finder-menu .bar {
  padding: 9px;
  gap: 7px;
  border-radius: 7px;
  cursor: pointer;
}
.finder-menu [aria-selected="true"] {
  background: var(--selected);
}
.finder-menu .bar > svg:first-child {
  color: var(--accent);
  margin-right: 3px;
}
.finder-menu p {
  padding: 15px;
  text-align: center;
  color: var(--sub);
}
.finder-menu .lucide-chevron-right {
  width: 12px;
  color: var(--dim);
}
</style>
