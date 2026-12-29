<script setup lang="ts">
import SegmentGroup from "../../shared/ui/SegmentGroup.vue";
// 窗口与设置子页之间只传递导航、变更状态及帮助主题。@author Andersen
import { defineAsyncComponent, computed, ref, watch, nextTick } from "vue";
import {
  KeyRound,
  Languages,
  ChartNoAxesColumn,
  ListFilter,
  Fingerprint,
  Database,
  LockKeyhole,
  ClipboardCheck,
  History,
  ListChecks,
  Inbox,
  Eraser,
  Folder,
  LayoutGrid,
  Workflow,
  ShieldCheck,
  HardDrive,
  Settings,
  RotateCcw,
  RefreshCw,
  ScrollText,
} from "lucide-vue-next";
import { initial, dismissError, save, call, pulse, msg } from "../../bridge";
import { defaultSection, helpTopic, settingsPages } from "./registry";
import ReadFailure from "./ReadFailure.vue";
import SettingsSearch from "./SettingsSearch.vue";
import SettingsNavigation from "./SettingsNavigation.vue";
const ApprovalQueue = defineAsyncComponent(() => import("./ApprovalQueue.vue"));
const StorageSettings = defineAsyncComponent(
  () => import("./StorageSettings.vue"),
);
const AppearanceSettings = defineAsyncComponent(
  () => import("./AppearanceSettings.vue"),
);
const Activity = defineAsyncComponent(() => import("../activity/Activity.vue"));
const Controls = defineAsyncComponent(() => import("./Controls.vue"));
const Protection = defineAsyncComponent(() => import("./Protection.vue"));
const AboutPanel = defineAsyncComponent(() => import("./AboutPanel.vue"));

import KeyPanel, { type KeyConfig } from "./KeyPanel.vue";
import Accounts from "../accounts/Accounts.vue";
const NetworkPanel = defineAsyncComponent(() => import("./NetworkPanel.vue"));
const NoticePanel = defineAsyncComponent(() => import("./NoticePanel.vue"));
const Rules = defineAsyncComponent(() => import("../automation/Rules.vue"));
const props = defineProps<{ section?: string }>();
const page = defineModel<string>({ required: true });
const emit = defineEmits<{
  changed: [];
  security: [target: "review" | "trust"];
  dirty: [boolean];
  status: [string];
  help: [{ topic: string; provider?: string }];
}>();
const prefs = computed(() => initial.value!);
const activeConnection = computed(() =>
  prefs.value.models?.find((m) => m.id === prefs.value.activeModel),
);

const connectionLabel = computed(() => {
  const current = activeConnection.value;
  if (page.value === "ai")
    return current
      ? msg("ui.settings.inUse") + current.name + "  /  " + current.model
      : msg("ui.settings.noActiveApiKey");
  return current
    ? current.name + " · " + current.model
    : msg("ui.settings.noActiveModelLocalChecksOnly");
});

const pages = computed(settingsPages);
const current = computed(
  () => pages.value.find((item) => item.id === page.value) ?? pages.value[0],
);
const group = ref(""),
  activityRevision = ref(0);
const info = ref<KeyConfig>();
const message = ref(""),
  waiting = ref(false);
// 安装被其他任务抢先占用时，只在当前更新页反馈，不留下需手动关闭的全局错误。
const installPhase = ref<"idle" | "preparing" | "interrupted">("idle");
// 子页仍在编辑时，页内跳转与关闭窗口共用宿主确认。
const policyDirty = ref(false);
function trackPolicy(v: boolean) {
  policyDirty.value = v;
  emit("dirty", v);
}
async function openTab(id: string) {
  if (id === group.value) return;
  if (policyDirty.value) {
    await call("discardRules");
    trackPolicy(false);
  }
  group.value = id;
}

const pane = ref<HTMLElement>();
const tabIcons: Record<string, typeof Workflow> = {
  ai: KeyRound,
  translation: Languages,
  usage: ChartNoAxesColumn,
  calls: ScrollText,
  permissions: ShieldCheck,
  data: Database,
  privacy: LockKeyhole,
  check: Fingerprint,
  approvals: ClipboardCheck,
  execution: History,
  storage: HardDrive,
  mailboxes: Inbox,
  auto: Eraser,
  location: Folder,
  all: LayoutGrid,
  runs: ListChecks,
  audit: ShieldCheck,
  logs: ListFilter,
};
// 搜索只发起页面切换，不执行命中的配置。跨页时等待用户确认放弃本页草稿。
const destination = ref<{ page: string; tab: string }>();
const automationJump = ref<{ tab: string }>();
async function seek(id: string, tab: string) {
  if (id === page.value) {
    if (id === "rules") automationJump.value = { tab };
    else if (tab) await openTab(tab);
    if (pane.value) pane.value.scrollTop = 0;
  } else {
    if (policyDirty.value) {
      await call("discardRules");
      trackPolicy(false);
    }
    destination.value = { page: id, tab };
    page.value = id;
  }
  // 搜索结果卸载后让 Tab 从命中的设置继续。异步确认期间已转移的焦点优先。
  await nextTick();
  const root = pane.value;
  if (
    !root ||
    page.value !== id ||
    document.activeElement !== document.body ||
    document.querySelector("dialog[open]")
  )
    return;
  const target =
    root.querySelector<HTMLElement>(
      ".settings-heading button.active, .subnav button.active",
    ) ?? root;
  target.focus({ preventScroll: true });
}
watch(
  page,
  () => {
    if (installPhase.value === "interrupted") installPhase.value = "idle";
    policyDirty.value = false;
    const target =
      destination.value?.page === page.value
        ? destination.value.tab
        : undefined;
    destination.value = undefined;
    automationJump.value =
      page.value === "rules" && target ? { tab: target } : undefined;
    group.value =
      target === "retention" && page.value === "storage"
        ? "retention"
        : defaultSection(current.value, target ?? props.section);
    if (pane.value) pane.value.scrollTop = 0;
  },
  { immediate: true },
);
watch(
  [page, group],
  () => emit("help", { topic: helpTopic(page.value, group.value) }),
  { immediate: true },
);
// 更换目标或离开编辑页时不复用刚才输入的密钥。
watch(group, () => {
  dismissError();
  emit(
    "status",
    page.value === "ai" ? msg("ui.settings.aiAssistantOneActiveApiKeyAt") : "",
  );
  if (pane.value) pane.value.scrollTop = 0;

  message.value = "";
});

// 恢复默认外观仍保留已有的自定义配色。
function restoreAppearance() {
  return save("appearance", () => ({
    ...prefs.value.appearance,
    skin: "night",
    density: "standard",
    hide_avatars: false,
  }));
}
// 读取实际勾选状态，不能用仍在写入中的旧偏好取反。
async function toggle(k: string, event: Event) {
  const el = event.target as HTMLInputElement;
  const next = el.checked;
  try {
    if (k === "auto") await save("auto", next);
    else
      await save("notifications", () => ({
        ...prefs.value.notifications,
        [k]: next,
      }));
  } catch (e) {
    el.checked = k === "auto" ? prefs.value.auto : prefs.value.notifications[k];
    throw e;
  }
}

// 其他页面按需读取自身数据，只有密钥编辑页依赖这份脱敏元数据。
const keyLoadFailed = ref(false);
let generation = 0;
async function load() {
  const index = ++generation;
  activityRevision.value++;
  message.value = "";
  info.value = undefined;
  if (page.value !== "ai" || group.value !== "ai") return;
  keyLoadFailed.value = false;
  try {
    const result = await call<KeyConfig>("config", { page: "ai" });
    if (index === generation) info.value = result;
  } catch (e) {
    if (index !== generation) return;
    keyLoadFailed.value = true;
    throw e;
  }
}
watch([page, group], load, { immediate: true });
async function change(action: string, extra: object = {}) {
  waiting.value = true;
  try {
    const index = generation;
    await call("settings", { action, ...extra });
    if (index !== generation) {
      emit("changed");
      return;
    }
    emit("changed");
    await load();
    message.value = msg("ui.settings.saved2");
  } finally {
    waiting.value = false;
  }
}
// 不排队、不自动重试。检查期间新开始的同步由宿主拒绝，回读状态后允许用户重新安装。
async function update(install = false) {
  if (waiting.value) return;
  waiting.value = true;
  installPhase.value = install ? "preparing" : "idle";
  try {
    await call("upgrade", { install });
  } catch (e) {
    if (
      !install ||
      !(e && typeof e === "object" && "code" in e) ||
      ![
        "error.updateSync",
        "error.updateSettings",
        "error.draft",
        "error.busy",
      ].includes(String(e.code))
    )
      throw e;
    if (page.value === "about") installPhase.value = "interrupted";
  } finally {
    try {
      pulse.value = await call("state");
    } finally {
      if (installPhase.value === "preparing") installPhase.value = "idle";
      waiting.value = false;
    }
  }
}
</script>
<template>
  <SettingsSearch :pages="pages" @seek="seek" />
  <SettingsNavigation v-model="page" :pages="pages" />
  <div
    class="scroll grow settings-pane"
    ref="pane"
    tabindex="-1"
    role="region"
    :aria-label="current.title"
  >
    <section
      class="settings stack"
      :class="{ automation: page === 'rules' || page === 'safety' }"
    >
      <div class="bar settings-heading" :key="page" v-if="page !== 'accounts'">
        <h2 class="grow">{{ current.title }}</h2>
        <small
          v-if="page === 'ai'"
          class="ellipsis ai-current"
          :title="connectionLabel"
          >{{ connectionLabel }}</small
        >
        <button v-if="page === 'appearance'" @click="restoreAppearance()">
          <RotateCcw />{{ msg("ui.settings.restoreDefaults") }}
        </button>
        <small
          v-if="page === 'rules' || page === 'safety'"
          class="ellipsis rule-model"
          :title="connectionLabel"
          >{{ connectionLabel }}</small
        >
        <button
          :disabled="policyDirty"
          :title="
            policyDirty
              ? msg('ui.settings.saveOrUndoRuleChangesFirst')
              : undefined
          "
          v-if="page === 'rules' || page === 'safety'"
          @click="page = 'permissions'"
        >
          <ShieldCheck />{{ msg("ui.common.permissions") }}
        </button>
        <button v-if="['rules', 'safety'].includes(page)" @click="page = 'ai'">
          <Settings />{{ msg("ui.common.models") }}
        </button>
        <button v-if="page === 'permissions'" @click="page = 'rules'">
          <Workflow />{{ msg("ui.common.automation") }}
        </button>
        <button
          v-if="page === 'storage'"
          data-subpage="retention"
          :class="{ active: group === 'retention' }"
          @click="openTab('retention')"
        >
          <ScrollText />{{ msg("ui.settings.logRetention") }}
        </button>
        <button
          v-if="['storage', 'activity', 'permissions'].includes(page)"
          :disabled="policyDirty"
          @click="load"
        >
          <RefreshCw />{{
            page === "storage"
              ? msg("ui.settings.refreshStats")
              : msg("ui.common.refresh")
          }}
        </button>
        <button v-if="page === 'activity'" @click="page = 'storage'">
          <HardDrive />{{ msg("ui.common.storage") }}
        </button>
        <button v-if="page === 'credentials'" @click="activityRevision++">
          <RefreshCw />{{ msg("ui.settings.refreshStatus") }}
        </button>
      </div>
      <SegmentGroup
        class="bar subnav wrap"
        v-if="current.tabs"
        :aria-label="current.title"
      >
        <button
          v-for="(v, id) in current.tabs"
          :key="id"
          :data-subpage="id"
          :class="{ active: group === id }"
          @click="openTab(id)"
          :aria-pressed="group === id"
        >
          <component :is="tabIcons[id]" aria-hidden="true" />{{ v }}
        </button>
      </SegmentGroup>
      <Controls
        v-if="
          [
            'permissions',
            'privacy',
            'data',
            'check',
            'retention',
            'usage',
          ].includes(group)
        "
        :key="group + activityRevision"
        :view="group"
        @dirty="trackPolicy"
      />
      <Accounts
        @dirty="trackPolicy"
        @help="emit('help', $event)"
        v-if="page === 'accounts'"
        @status="emit('status', $event)"
        @changed="emit('changed')"
      />
      <Protection
        v-if="['credentials', 'translation'].includes(group)"
        :key="group + activityRevision"
        @navigate="page = $event"
        @dirty="trackPolicy"
        :page="group"
      />

      <AppearanceSettings v-if="page === 'appearance'" />
      <NoticePanel v-if="page === 'notifications'" @toggle="toggle" />
      <NetworkPanel
        v-if="page === 'proxy'"
        @dirty="trackPolicy"
        @changed="emit('changed')"
      />
      <ApprovalQueue v-if="group === 'approvals'" :key="activityRevision" />
      <Rules
        @help="emit('help', $event)"
        v-if="page === 'rules'"
        :jump="automationJump"
        @navigate="seek($event, 'incoming')"
        :scheduled="props.section === 'scheduled'"
        @dirty="trackPolicy"
      /><Rules
        v-if="page === 'safety'"
        security
        @dirty="trackPolicy"
        @review="emit('security', $event)"
        @navigate="seek($event, 'incoming')"
      />
      <ReadFailure v-if="group === 'ai' && keyLoadFailed" @retry="load" />
      <KeyPanel
        @dirty="trackPolicy"
        v-if="group === 'ai' && info"
        :config="info"
        :busy="waiting"
        @change="change"
      />

      <StorageSettings
        v-if="page === 'storage' && group !== 'retention'"
        :key="activityRevision"
        :group="group"
        @dirty="trackPolicy"
        @section="page = $event"
        @tab="openTab"
        @changed="emit('changed')"
      />
      <Activity
        @navigate="
          (target, tab) => {
            page = target;
            $nextTick(() => openTab(tab));
          }
        "
        :ai="page === 'ai'"
        @storage="page = 'storage'"
        v-if="
          ['all', 'runs', 'logs', 'execution', 'calls', 'audit'].includes(group)
        "
        :group="group"
        :key="page === 'activity' ? 'activity' : group + activityRevision"
        :refresh="activityRevision"
      />
      <template v-if="page === 'about'">
        <AboutPanel
          :waiting="waiting"
          :install-phase="installPhase"
          @update="update"
          @toggle="toggle('auto', $event)"
        />
      </template>
      <small v-if="message">{{ message }}</small>
    </section>
  </div>
</template>
