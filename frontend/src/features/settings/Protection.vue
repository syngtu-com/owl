<script setup lang="ts">
import { confirmEnter } from "../../shared/composables/keyboard";
import { globalAccountsLabel } from "../../shared/composables/mailboxScope";
import SettingsGroup from "../../shared/ui/SettingsGroup.vue";
import SegmentGroup from "../../shared/ui/SegmentGroup.vue";
// 只展示无密钥的检查结果，撤销与迁移操作需经原生确认。@author Andersen
import { ref, computed, onMounted, watch } from "vue";
import { call, t, initial } from "../../bridge";
import {
  KeyRound,
  Languages,
  BookOpen,
  RotateCcw,
  History,
  CircleCheck,
  Pause,
  Play,
  ShieldAlert,
  Mail,
  ShieldCheck,
  Sparkles,
  ChevronRight,
  LockKeyhole,
  ArrowRightLeft,
  Unplug,
  RefreshCw,
  Save,
  Trash2,
} from "lucide-vue-next";
const emit = defineEmits<{ navigate: [page: string]; dirty: [boolean] }>();
const busy = ref(false);
const notes = [
  [
    LockKeyhole,
    t("系统授权", "System permission"),
    t(
      "首次使用或升级后，系统可能请求访问主密钥。阅读本地邮件无需登录凭据。",
      "Your OS may request vault access after an upgrade. Local mail does not need a sign-in.",
    ),
  ],
  [
    ShieldCheck,
    t("凭据保留", "Retention"),
    t(
      "停用邮箱、切换密钥、迁移邮件目录或清空本地邮件时，凭据仍会保留。换机后需重新授权。",
      "Disabling accounts, switching keys or moving mail keeps credentials. Sign in again on a new device.",
    ),
  ],
  [
    ArrowRightLeft,
    t("替换与清除", "Replacement"),
    t(
      "保存新凭据会替换旧凭据。移除邮箱、清除登录信息或删除 API Key 会清除对应的本机凭据。",
      "Saving replaces the previous credential. Removing an account, sign-in or API key clears its local credential.",
    ),
  ],
  [
    Unplug,
    t("撤销授权", "Revocation"),
    t(
      "如需彻底撤销授权，请前往服务商的安全设置。请勿手动删除主密钥，以免凭据无法恢复。",
      "Revoke access in your provider's security settings. Do not manually delete the master key.",
    ),
  ],
] as const;
const props = defineProps<{ page: string; section?: string }>();
const credentials = ref<
  { name: string; index: number; status: string; kind: string }[]
>([]);
const book = ref<{
  rules: {
    kind: string;
    host: string;
    block: boolean;
    paused: boolean;
    rule: {
      owner?: string;
      scope: string | { message?: string; sender?: string };
    };
  }[];
  events: { owner?: string; time: number; action: string; kind: string }[];
}>();
const translation = ref<{ style: string; terms: string }>();
// 数量仅供用户估算，提交时仍由宿主完整校验词表。
const termCount = computed(
  () =>
    translation.value?.terms.split(/[;；]/).filter((v) => v.trim()).length ?? 0,
);
// 翻译风格和术语作为一个设置保存，切页前由宿主处理未保存的编辑。
const original = ref("");
const changed = computed(
  () =>
    !!translation.value && JSON.stringify(translation.value) !== original.value,
);
watch(changed, (v) => {
  emit("dirty", v);
  if (v) notice.value = "";
});
function undoTranslation() {
  if (original.value) translation.value = JSON.parse(original.value);
}
const notice = ref("");
const access = ref<{ master: number; legacy: number; cleanup: number }>();
const scopeName = (key?: string) =>
  key
    ? (initial.value?.accounts.find((a) => a.key === key)?.email ??
      t("已移除邮箱", "Removed account"))
    : globalAccountsLabel();

const checked = ref(false);
const pending = computed(
  () =>
    credentials.value.filter((c) => ["Pending", "Cleanup"].includes(c.status))
      .length,
);
const kinds: Record<string, string> = {
  Password: t("邮箱密码或授权码", "Password or app code"),
  OAuth: "OAuth",
  ApiKey: "API Key",
};
const statuses: Record<string, string> = {
  Encrypted: t("已加密", "Encrypted"),
  Pending: t("待核查", "Pending"),
  Cleanup: t("待清理旧记录", "Cleanup pending"),
  Invalid: t("引用无效", "Invalid reference"),
};
const categories = computed(() =>
  ["Password", "OAuth", "ApiKey"]
    .map((kind) => ({
      kind,
      icon:
        kind === "ApiKey" ? Sparkles : kind === "Password" ? Mail : ShieldCheck,
      count: credentials.value.filter((c) => c.kind === kind).length,
    }))
    .filter((v) => v.count),
);
const encrypted = computed(
  () =>
    credentials.value.filter((c) => ["Encrypted", "Cleanup"].includes(c.status))
      .length,
);
const system = computed(() =>
  initial.value?.platform.startsWith("macos")
    ? t("macOS 钥匙串", "macOS Keychain")
    : initial.value?.platform.startsWith("windows")
      ? t("Windows 凭据管理器", "Windows Credential Manager")
      : t("系统凭据库", "System credential store"),
);
async function load() {
  const p = { page: props.page };
  if (p.page === "credentials") {
    checked.value = false;
    credentials.value = await call("config", p);
    access.value = await call("config", { page: "vaultStatus" });
    checked.value = true;
  } else if (p.page === "safety") book.value = await call("config", p);
  else {
    translation.value = await call("config", p);
    original.value = JSON.stringify(translation.value);
  }
}
async function save(action: string, value?: object, extra: object = {}) {
  if (busy.value) return;
  busy.value = true;
  notice.value = "";
  try {
    await call("settings", { action, value, ...extra });
    await load();
    notice.value = t("设置已更新", "Saved");
  } finally {
    busy.value = false;
  }
}
onMounted(load);
</script>
<template>
  <template v-if="page === 'credentials'">
    <div v-if="checked" class="panel pref-rows vault">
      <div class="bar wrap">
        <span class="vault-icon"><KeyRound /></span>
        <div class="grow">
          <b>{{ t("本机加密凭据库", "Local encrypted vault") }}</b>
          <small
            >{{ t("主密钥由 ", "Master key held by ") }}{{ system
            }}{{
              t(" 保管，刷新不会读取密钥。", ". Refresh does not read the key.")
            }}</small
          >
          <small v-if="access"
            >{{ t("本次运行 · 主密钥读取", "Session · Master reads") }}
            {{ access.master }} · {{ t("旧凭据读取", "Legacy reads") }}
            {{ access.legacy }} · {{ t("旧项清理", "Cleanups") }}
            {{ access.cleanup }}</small
          >
        </div>
        <small v-if="!credentials.length" class="no-credentials">{{
          t("暂无凭据", "No credentials")
        }}</small>
        <small
          v-else
          class="vault-count"
          :data-status="
            encrypted === credentials.length ? 'success' : 'warning'
          "
          ><CircleCheck v-if="encrypted === credentials.length" /><ShieldAlert
            v-else
          />{{ t("已加密", "Encrypted") }} {{ encrypted }} /
          {{ credentials.length }}</small
        >
      </div>
      <div v-for="v in categories" class="bar" :key="v.kind">
        <component :is="v.icon" /><b class="grow">{{ kinds[v.kind] }}</b
        ><small>{{ v.count }} {{ t("项", "items") }}</small>
        <button
          @click="$emit('navigate', v.kind === 'ApiKey' ? 'ai' : 'accounts')"
        >
          {{
            v.kind === "ApiKey"
              ? t("密钥管理", "API keys")
              : t("邮箱管理", "Accounts")
          }}<ChevronRight />
        </button>
      </div>
    </div>
    <div class="bar wrap" v-if="checked && pending">
      <RefreshCw /><b>{{ t("旧版凭据迁移", "Legacy credentials") }}</b>
      <small v-for="(v, k) in statuses"
        >{{ v }} · {{ credentials.filter((c) => c.status === k).length }}</small
      ><button
        v-if="pending"
        class="outline"
        :disabled="busy"
        @click="save('migrateAll')"
      >
        {{ t("批量迁移", "Migrate all") }} ({{ pending }})
      </button>
    </div>
    <div
      v-for="v in credentials.filter((c) => c.status !== 'Encrypted')"
      class="bar wrap panel"
    >
      <b class="grow">{{ v.name }}</b><small>{{
        kinds[v.kind] ?? v.kind
      }}</small
      ><span
        :data-status="
          v.status === 'Invalid'
            ? 'error'
            : v.status === 'Pending'
              ? 'warning'
              : 'sub'
        "
        >{{ statuses[v.status] ?? v.status }}</span
      >
      <button
        v-if="['Pending', 'Cleanup'].includes(v.status)"
        class="outline"
        :disabled="busy"
        @click="save('migrate', undefined, { name: v.name, index: v.index })"
      >
        {{ t("迁移历史凭据", "Migrate") }}
      </button>
    </div>
    <h3>{{ t("凭据使用说明", "About credentials") }}</h3>
    <SettingsGroup
      class="vault-notes"
      :label="t('凭据使用说明', 'About credentials')"
    >
      <div class="bar" v-for="[icon, name, text] in notes" :key="name">
        <component :is="icon" aria-hidden="true" /><b>{{ name }}</b
        ><span class="grow">{{ text }}</span>
      </div>
    </SettingsGroup>
  </template>
  <template v-if="book">
    <small>{{
      t(
        "邮件正文始终隔离。打开外部链接或加载未授权的图片需要确认。",
        "Mail runs in isolation. Links and unapproved remote images require confirmation.",
      )
    }}</small>
    <template v-if="section !== 'events'"
      ><h3>{{ t("来源规则", "Content rules") }} · {{ book.rules.length }}</h3>
      <div class="panel bar wrap source-policy" v-for="v in book.rules">
        <ShieldAlert v-if="v.block" data-status="warning" /><ShieldCheck
          v-else
          data-status="success"
        />
        <b class="grow"
          >{{ v.kind }} · {{ v.host
          }}<small
            >{{ scopeName(v.rule.owner) }} ·
            {{
              typeof v.rule.scope === "string"
                ? t("精确域名", "Exact domain")
                : v.rule.scope.sender || t("单封邮件", "One message")
            }}</small
          ></b
        ><span :data-status="v.paused ? 'sub' : v.block ? 'warning' : 'success'"
          >{{ v.block ? t("拒绝", "Block") : t("允许", "Allow")
          }}{{ v.paused ? t(" · 已暂停", " · Paused") : "" }}</span
        >
        <button :disabled="busy" @click="save('content', v.rule)">
          <Play v-if="v.paused" /><Pause v-else />
          {{ v.paused ? t("恢复", "Resume") : t("暂停", "Pause") }}
        </button>
        <button
          :disabled="busy"
          @click="save('content', v.rule, { remove: true })"
        >
          <Trash2 />{{ t("移除", "Remove") }}
        </button>
      </div> </template
    ><template v-if="section !== 'rules'"
      ><h3>{{ t("访问记录", "Access history") }}</h3>
      <div v-if="book.events.length" class="panel rows">
        <div v-for="v in book.events" class="bar wrap content-event">
          <History />
          <div class="grow">
            {{ v.kind }} · {{ v.action }}<small>{{ scopeName(v.owner) }}</small>
          </div>
          <small>{{ new Date(v.time * 1000).toLocaleString() }}</small>
        </div>
      </div>
      <small v-else>{{ t("暂无访问记录", "No access history") }}</small>
    </template> </template
  ><template v-if="translation">
    <section class="panel stack translation-panel">
      <h3 class="bar"><Languages />{{ t("翻译风格", "Translation style") }}</h3>
      <SegmentGroup
        class="bar wrap"
        :aria-label="t('翻译风格', 'Translation style')"
      >
        <button
          v-for="(label, k) in {
            Auto: t('自动识别', 'Auto'),
            Business: t('商务', 'Business'),
            Technical: t('技术', 'Technical'),
            Natural: t('自然', 'Natural'),
          }"
          :key="k"
          :class="{ active: translation.style === k }"
          :data-style="k"
          :aria-pressed="translation.style === k"
          :disabled="busy"
          @click="translation.style = k"
        >
          {{ label }}
        </button>
      </SegmentGroup>
      <h3 class="bar ruled-title">
        <BookOpen /><label class="grow" for="glossary">{{
          t("中英文固定译法", "Chinese–English glossary")
        }}</label>
        <small
          class="term-count"
          :data-status="termCount > 32 ? 'warning' : 'sub'"
          >{{ termCount }} / 32</small
        >
      </h3>
      <textarea
        id="glossary"
        :aria-invalid="termCount > 32"
        :aria-describedby="termCount > 32 ? 'glossary-limit' : undefined"
        rows="3"
        spellcheck="false"
        v-model="translation.terms"
        :disabled="busy"
        :placeholder="
          t('例如 工单中心=Support Center', 'e.g. 工单中心=Support Center')
        "
        autocomplete="off"
        @keydown.enter="
          confirmEnter($event) &&
          termCount <= 32 &&
          save('translation', translation)
        "
      />
      <small
        v-if="termCount > 32"
        class="danger"
        id="glossary-limit"
        role="status"
        >{{
          t(
            "词条超过 32 对，请删减后保存。",
            "Reduce the glossary to 32 entries before saving.",
          )
        }}</small
      >
      <small>{{
        t(
          "每对写作 中文=English，用分号分隔，最多 32 对。仅在本机双向匹配完整标题或短句，单段重译不套用。",
          "Enter up to 32 Chinese=English pairs separated by semicolons. Local matching applies to full titles and short phrases in either direction, excluding single-paragraph retries.",
        )
      }}</small>
      <small>{{
        t(
          "设置对所有邮箱生效。词表以普通设置保存在本机，请勿填写敏感信息。",
          "Applies to all mailboxes. The glossary is a local preference. Do not include sensitive data.",
        )
      }}</small>
    </section>
    <div class="bar">
      <button
        class="primary"
        :disabled="busy || termCount > 32"
        @click="save('translation', translation)"
      >
        <Save />{{ t("保存设置", "Save settings") }}
      </button>
      <button v-if="changed" :disabled="busy" @click="undoTranslation">
        <RotateCcw />{{ t("撤销更改", "Discard changes") }}
      </button>
    </div>
  </template>
  <small v-if="notice" role="status">{{ notice }}</small>
</template>

<style scoped>
.vault-icon {
  display: grid;
  place-items: center;
  width: 38px;
  height: 38px;
  border-radius: 10px;
  background: var(--selected);
  color: var(--accent);
  flex: none;
}
.vault .vault-icon svg {
  width: 20px;
  height: 20px;
}
.vault .vault-count {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-variant-numeric: tabular-nums;
}
.vault .grow,
.vault-notes span,
.source-policy b,
.content-event .grow {
  min-width: 0;
  overflow-wrap: anywhere;
}
.source-policy small,
.content-event small {
  display: block;
  margin-top: 4px;
  font-weight: 400;
}
.content-event svg,
.translation-panel h3 svg {
  color: var(--accent);
}
.translation-panel .term-count {
  font-variant-numeric: tabular-nums;
  font-weight: 400;
}
.translation-panel [role="group"] {
  gap: 6px;
}
.translation-panel [data-style] {
  padding-inline: 12px;
  min-height: 34px;
  border: 1px solid var(--edge);
  border-radius: 8px;
}
.translation-panel [data-style].active {
  border-color: var(--accent);
  color: var(--accent);
  background: var(--selected);
}
.translation-panel #glossary {
  width: 100%;
  min-height: 78px;
  max-height: 240px;
  padding: 9px 11px;
  line-height: 1.6;
  border-radius: 8px;
  resize: vertical;
  color: var(--pageInk);
  background: var(--field);
  border: 1px solid var(--edge);
  font: inherit;
  line-height: 1.6;
}
@container (max-width:500px) {
  .vault .grow,
  .source-policy b {
    flex-basis: calc(100% - 56px);
  }
  .vault-notes .bar {
    flex-wrap: wrap;
    row-gap: var(--space-xs);
  }
  .vault-notes .bar span {
    flex-basis: 100%;
    padding-inline-start: calc(var(--icon-size) + 10px);
  }
}
</style>
