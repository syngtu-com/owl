<script setup lang="ts">
import { confirmEnter } from "../../shared/composables/keyboard";
import { globalAccountsLabel } from "../../shared/composables/mailboxScope";
import SettingsGroup from "../../shared/ui/SettingsGroup.vue";
import SegmentGroup from "../../shared/ui/SegmentGroup.vue";
// 只展示无密钥的检查结果，撤销与迁移操作需经原生确认。@author Andersen
import { ref, computed, onMounted, watch } from "vue";
import { currentLanguage,  call, initial, msg } from "../../bridge";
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
    msg("ui.settings.systemPermission"),
    msg("ui.settings.yourOsMayRequestVaultAccessAfter"),
  ],
  [
    ShieldCheck,
    msg("ui.settings.retention"),
    msg("ui.settings.disablingAccountsSwitchingKeysOrMovingMail"),
  ],
  [
    ArrowRightLeft,
    msg("ui.settings.replacement"),
    msg("ui.settings.savingReplacesThePreviousCredentialRemovingAn"),
  ],
  [
    Unplug,
    msg("ui.settings.revocation"),
    msg("ui.settings.revokeAccessInYourProvidersSecuritySettings"),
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
      msg("ui.common.removedAccount"))
    : globalAccountsLabel();

const checked = ref(false);
const pending = computed(
  () =>
    credentials.value.filter((c) => ["Pending", "Cleanup"].includes(c.status))
      .length,
);
const kinds: Record<string, string> = {
  Password: msg("ui.settings.passwordOrAppCode"),
  OAuth: "OAuth",
  ApiKey: "API Key",
};
const statuses: Record<string, string> = {
  Encrypted: msg("ui.settings.encrypted"),
  Pending: msg("ui.settings.pending"),
  Cleanup: msg("ui.settings.cleanupPending"),
  Invalid: msg("ui.settings.invalidReference"),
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
    ? msg("ui.settings.macosKeychain")
    : initial.value?.platform.startsWith("windows")
      ? msg("ui.settings.windowsCredentialManager")
      : msg("ui.settings.systemCredentialStore"),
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
    notice.value = msg("ui.settings.saved3");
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
          <b>{{ msg("ui.settings.localEncryptedVault") }}</b>
          <small
            >{{ msg("ui.settings.masterKeyHeldBy") }}{{ system
            }}{{ msg("ui.settings.refreshDoesNotReadTheKey") }}</small
          >
          <small v-if="access"
            >{{ msg("ui.settings.sessionMasterReads") }} {{ access.master }} ·
            {{ msg("ui.settings.legacyReads") }} {{ access.legacy }} ·
            {{ msg("ui.settings.cleanups") }} {{ access.cleanup }}</small
          >
        </div>
        <small v-if="!credentials.length" class="no-credentials">{{
          msg("ui.settings.noCredentials")
        }}</small>
        <small
          v-else
          class="vault-count"
          :data-status="
            encrypted === credentials.length ? 'success' : 'warning'
          "
          ><CircleCheck v-if="encrypted === credentials.length" /><ShieldAlert
            v-else
          />{{ msg("ui.settings.encrypted") }} {{ encrypted }} /
          {{ credentials.length }}</small
        >
      </div>
      <div v-for="v in categories" class="bar" :key="v.kind">
        <component :is="v.icon" /><b class="grow">{{ kinds[v.kind] }}</b
        ><small>{{ v.count }} {{ msg("ui.settings.items") }}</small>
        <button
          @click="$emit('navigate', v.kind === 'ApiKey' ? 'ai' : 'accounts')"
        >
          {{
            v.kind === "ApiKey"
              ? msg("ui.settings.apiKeys")
              : msg("ui.common.accounts")
          }}<ChevronRight />
        </button>
      </div>
    </div>
    <div class="bar wrap" v-if="checked && pending">
      <RefreshCw /><b>{{ msg("ui.settings.legacyCredentials") }}</b>
      <small v-for="(v, k) in statuses"
        >{{ v }} · {{ credentials.filter((c) => c.status === k).length }}</small
      ><button
        v-if="pending"
        class="outline"
        :disabled="busy"
        @click="save('migrateAll')"
      >
        {{ msg("ui.settings.migrateAll") }} ({{ pending }})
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
        {{ msg("ui.settings.migrate") }}
      </button>
    </div>
    <h3>{{ msg("ui.settings.aboutCredentials") }}</h3>
    <SettingsGroup
      class="vault-notes"
      :label="msg('ui.settings.aboutCredentials')"
    >
      <div class="bar" v-for="[icon, name, text] in notes" :key="name">
        <component :is="icon" aria-hidden="true" /><b>{{ name }}</b
        ><span class="grow">{{ text }}</span>
      </div>
    </SettingsGroup>
  </template>
  <template v-if="book">
    <small>{{
      msg("ui.settings.mailRunsInIsolationLinksAndUnapproved")
    }}</small>
    <template v-if="section !== 'events'"
      ><h3>{{ msg("ui.settings.contentRules") }} · {{ book.rules.length }}</h3>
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
                ? msg("ui.common.exactDomain")
                : v.rule.scope.sender || msg("ui.settings.oneMessage")
            }}</small
          ></b
        ><span :data-status="v.paused ? 'sub' : v.block ? 'warning' : 'success'"
          >{{ v.block ? msg("ui.settings.block") : msg("ui.common.allow")
          }}{{ v.paused ? msg("ui.settings.paused") : "" }}</span
        >
        <button :disabled="busy" @click="save('content', v.rule)">
          <Play v-if="v.paused" /><Pause v-else />
          {{ v.paused ? msg("ui.common.resume") : msg("ui.common.pause") }}
        </button>
        <button
          :disabled="busy"
          @click="save('content', v.rule, { remove: true })"
        >
          <Trash2 />{{ msg("ui.common.remove") }}
        </button>
      </div> </template
    ><template v-if="section !== 'rules'"
      ><h3>{{ msg("ui.settings.accessHistory") }}</h3>
      <div v-if="book.events.length" class="panel rows">
        <div v-for="v in book.events" class="bar wrap content-event">
          <History />
          <div class="grow">
            {{ v.kind }} · {{ v.action }}<small>{{ scopeName(v.owner) }}</small>
          </div>
          <small>{{ new Date(v.time * 1000).toLocaleString(currentLanguage.format) }}</small>
        </div>
      </div>
      <small v-else>{{ msg("ui.settings.noAccessHistory") }}</small>
    </template> </template
  ><template v-if="translation">
    <section class="panel stack translation-panel">
      <h3 class="bar">
        <Languages />{{ msg("ui.settings.translationStyle") }}
      </h3>
      <SegmentGroup
        class="bar wrap"
        :aria-label="msg('ui.settings.translationStyle')"
      >
        <button
          v-for="(label, k) in {
            Auto: msg('ui.settings.auto'),
            Business: msg('ui.settings.business'),
            Technical: msg('ui.settings.technical'),
            Natural: msg('ui.settings.natural'),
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
          msg("ui.settings.chineseEnglishGlossary")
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
        :placeholder="msg('ui.settings.eGSupportCenter')"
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
        >{{ msg("ui.settings.reduceTheGlossaryTo32EntriesBefore") }}</small
      >
      <small>{{ msg("ui.settings.enterUpTo32ChineseEnglishPairs") }}</small>
      <small>{{ msg("ui.settings.appliesToAllMailboxesTheGlossaryIs") }}</small>
    </section>
    <div class="bar">
      <button
        class="primary"
        :disabled="busy || termCount > 32"
        @click="save('translation', translation)"
      >
        <Save />{{ msg("ui.common.saveSettings") }}
      </button>
      <button v-if="changed" :disabled="busy" @click="undoTranslation">
        <RotateCcw />{{ msg("ui.common.discardChanges") }}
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
