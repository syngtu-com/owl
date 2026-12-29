<script setup lang="ts">
// 仅检索内置页面和关键词。输入不进入邮件搜索、模型请求或窗口持久化。@author Andersen
import { plainKey } from "../../shared/composables/keyboard";
import { computed, ref, watch, nextTick, onMounted, onUnmounted } from "vue";
import { Search, CornerDownLeft, X, ChevronRight } from "lucide-vue-next";
import { searchAliases } from "../../shared/i18n";
import { msg } from "../../bridge";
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
// 关键词只来自已注册的内置资源，界面换语言后仍能用原来的词查找。
const terms: Record<string, string> = {
  accounts: searchAliases("search.accounts"),
  ai: searchAliases("search.ai"),
  calls: searchAliases("search.calls"),
  permissions: searchAliases("search.permissions"),
  data: searchAliases("search.data"),
  privacy: searchAliases("search.privacy"),
  check: searchAliases("search.check"),
  runs: searchAliases("search.runs"),
  audit: searchAliases("search.audit"),
  logs: searchAliases("search.logs"),
  retention: searchAliases("search.retention"),
  mailboxes: searchAliases("search.mailboxes"),
  auto: searchAliases("search.auto"),
  translation: searchAliases("search.translation"),
  usage: searchAliases("search.usage"),
  rules: searchAliases("search.rules"),
  scheduled: searchAliases("search.scheduled"),
  policy: searchAliases("search.policy"),
  incoming: searchAliases("search.incoming"),
  safety: searchAliases("search.safety"),
  credentials: searchAliases("search.credentials"),
  proxy: searchAliases("search.proxy"),
  notifications: searchAliases("search.notifications"),
  appearance: searchAliases("search.appearance"),
  activity: searchAliases("search.activity"),
  storage: searchAliases("search.storage"),
  location: searchAliases("search.location"),
  about: searchAliases("search.about"),
  execution: searchAliases("search.execution"),
  approvals: searchAliases("search.approvals"),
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
              incoming: msg("ui.common.incoming"),
              scheduled: msg("ui.common.scheduledReports"),
              policy: msg("ui.common.policy"),
            }
          : p.tabs
            ? { ...p.tabs }
            : {};
      if (p.id === "storage") tabs.retention = msg("ui.settings.logRetention");
      if (!Object.keys(tabs).length) tabs[""] = p.title;
      return Object.entries(tabs).map(([tab, label]) => ({
        page: p,
        tab,
        label,
        keyword: normalize(
          [
            p.title,
            label,
            p.id,
            tab,
            terms[tab || p.id],
            words.length > 1 || !p.tabs ? terms[p.id] : "",
          ].join(" "),
        ),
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
        :aria-label="msg('ui.settings.searchSettings')"
        :placeholder="msg('ui.settings.searchSettings')"
        @keydown="key"
        @focus="
          expanded = true;
          nextTick(scroll);
        "
        @blur="loseFocus"
      />
      <button
        v-if="query"
        :aria-label="msg('ui.common.clearSearch')"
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
        :aria-label="msg('ui.settings.settingsDestinations')"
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
          {{ msg("ui.settings.noMatchingSettings") }}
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
