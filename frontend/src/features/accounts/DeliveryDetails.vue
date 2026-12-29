<script setup lang="ts">
// 当前邮箱的检查计划与按需读取的脱敏记录。@author Andersen
import { computed, ref, watch } from "vue";
import { ChevronDown, ChevronRight, Copy, RefreshCw } from "lucide-vue-next";
import { call, initial, save, type Account, msg } from "../../bridge";
import { minutes, modeTitle, deliveryTime } from "./delivery";
import ServerFolders from "./ServerFolders.vue";
import SettingsRow from "../../shared/ui/SettingsRow.vue";

/** 由可信宿主生成，详情只有固定分类、时间和本地编号。 */
type Trace = {
  /** 本地序号。 */ id: number;
  /** 发生时间，Unix 秒。 */ at: number;
  /** 诊断编号。 */ code: string;
  /** 归类标题。 */ title: string;
  /** 可复制的诊断摘要。 */ detail: string;
};
const props = defineProps<{ account: Account; busy: boolean }>();
defineEmits<{ renew: []; check: []; close: [] }>();
const globalMode = computed(() => initial.value?.delivery?.mode ?? "smart");
const mode = computed(() => props.account.deliveryMode ?? globalMode.value);
// 预览数据由调试宿主生成，必须匹配已注册的离线邮箱。正常邮箱只读取心跳。
const sample = ref<Partial<Account> & { logs: Trace[] }>();
const current = computed(() => sample.value ?? props.account);
const state = computed(() => current.value.reception);
// 探测按钮只作用于当前邮箱，调度器再次校验模式、授权和限流。
const canProbe = computed(
  () =>
    mode.value === "smart" &&
    current.value.nextLive &&
    current.value.liveState &&
    ["fallback", "poll", "waiting"].includes(state.value ?? ""),
);
const probing = ref(false);
const probeFailed = ref(false);
async function recheck() {
  if (
    !canProbe.value ||
    props.busy ||
    probing.value ||
    current.value.probeCooldown ||
    props.account.simulated
  )
    return;
  probing.value = true;
  probeFailed.value = false;
  try {
    await call("recheckLive", { key: props.account.key });
  } catch {
    probeFailed.value = true;
  } finally {
    probing.value = false;
  }
}
watch([state, mode, () => props.account.key], () => {
  probeFailed.value = false;
});
let previewId = 0;
// 更改示例的收信方式或手动模拟检查时重算时间，无网络操作。
async function preview(recovered = false) {
  const id = ++previewId;
  if (!props.account.simulated) return;
  try {
    const row = await call<Partial<Account> & { logs: Trace[] }>(
      "deliveryPreview",
      { key: props.account.key, recovered },
    );
    if (id === previewId) {
      sample.value = row;
      if (expanded.value) logs.value = row.logs;
    }
  } catch {
    if (id === previewId) sample.value = undefined;
  }
}
const saving = ref(false),
  failed = ref(false);
const logs = ref<Trace[]>([]),
  expanded = ref(false),
  loading = ref(false),
  loadError = ref(false);
const copied = ref(0);
let sequence = 0;
// 服务器临时异常不要求用户重新输入密码。
const hint = computed(() => {
  if (props.account.simulated && !sample.value)
    return msg("ui.accounts.offlineSampleChangingDeliverySettingsDoesNot");
  switch (state.value) {
    case "poll":
      return current.value.liveState === "unsupported"
        ? msg("ui.accounts.theServerDidNotAdvertiseIdleOwl")
        : msg("ui.accounts.owlAdaptsChecksToYourActivity");
    case "fallback":
      if (current.value.liveState === "compatible")
        return msg(
          "ui.accounts.scheduledDeliveryCompatibilityModeOwlRetriesLive",
        );
      return current.value.nextLive
        ? msg("ui.accounts.liveDeliveryIsTemporarilyUnavailableScheduledChecks")
        : msg("ui.accounts.usingScheduledChecks");
    case "disabled":
      return msg("ui.accounts.enableImapInWebmailOrAskYour");
    case "login":
      return msg("ui.accounts.signInAgainToResumeDeliveryFor");
    case "queued":
      return msg("ui.accounts.thisCheckIsQueuedNoFurtherAction");
    case "limited":
      return msg("ui.accounts.theProviderHasLimitedSignInsConnections");
    case "offline":
      return msg("ui.accounts.offlineChecksWillResumeAccordingToYour");
    case "retry":
      return msg("ui.accounts.theLastCheckFailedNewMailMay");
    case "waiting":
      return msg("ui.accounts.checkingMoreOftenUntilMailArrivesOr");
    case "paused":
      return msg("ui.accounts.checkBackgroundDeliveryAndCredentialSettings");
    case "live":
      return msg("ui.accounts.mailIsReceivedAsItArrivesWith");
    default:
      return mode.value === "manual"
        ? msg("ui.accounts.checkForNewMailOnlyOnRequest")
        : msg("ui.accounts.thisAccountIsScheduledIndependently");
  }
});
const next = computed(() => {
  if (props.account.simulated && !sample.value) return "—";
  if (state.value === "live") return msg("ui.accounts.onArrival");
  if (state.value === "queued") return msg("ui.accounts.queued2");
  if (state.value === "checking") return msg("ui.accounts.checking");
  if (mode.value === "manual") return msg("ui.accounts.onRequest");
  return deliveryTime(current.value.nextCheck);
});
const live = computed(() => {
  if (mode.value !== "smart") return msg("ui.accounts.off");
  if (state.value === "live") return msg("ui.accounts.connected2");
  if (state.value === "connecting") return msg("ui.accounts.connecting");
  if (current.value.liveState === "unsupported")
    return msg("ui.accounts.notAdvertised");
  if (current.value.nextLive) return msg("ui.accounts.unavailable");
  if (["poll", "waiting"].includes(state.value ?? ""))
    return msg("ui.accounts.polling");
  return "—";
});
// 仅发送现有邮箱键和枚举值，失败后保持原选项。
async function change(event: Event) {
  const select = event.target as HTMLSelectElement;
  const value = select.value || null;
  select.value = props.account.deliveryMode ?? "";
  saving.value = true;
  failed.value = false;
  try {
    await save("accountDelivery", value, { key: props.account.key });
  } catch {
    failed.value = true;
  } finally {
    saving.value = false;
  }
}
// 仅打开日志时读取当前会话，切换账号和折叠时丢弃迟到的响应。
async function load() {
  const id = ++sequence;
  logs.value = [];
  copied.value = 0;
  loadError.value = false;
  if (!expanded.value) return;
  if (props.account.simulated) {
    logs.value = sample.value?.logs ?? [];
    return;
  }
  loading.value = true;
  try {
    const rows = await call<Trace[]>("syncLogs", { key: props.account.key });
    if (id === sequence) logs.value = rows;
  } catch {
    if (id === sequence) loadError.value = true;
  } finally {
    if (id === sequence) loading.value = false;
  }
}
watch([mode, () => props.account.key], () => preview(), { immediate: true });
watch(
  [expanded, () => props.account.traceVersion, () => props.account.key],
  load,
);
// 只复制用户选择的脱敏条目。
async function copy(row: Trace) {
  try {
    await navigator.clipboard.writeText(row.detail);
    copied.value = row.id;
  } catch {
    copied.value = -row.id;
  }
}
</script>
<template>
  <section
    class="delivery-details"
    :aria-label="msg('ui.accounts.deliveryDetails')"
    @keydown.esc.stop="$emit('close')"
  >
    <div class="bar intro">
      <span class="grow"
        ><strong v-if="sample"
          >{{ msg("ui.accounts.offlineExample") }} · </strong
        >{{ hint }}</span
      >
      <button
        v-if="canProbe && !sample"
        data-recheck-live
        :disabled="busy || probing || current.probeCooldown"
        @click="recheck"
      >
        {{
          current.probeCooldown
            ? msg("ui.accounts.retryShortly")
            : msg("ui.accounts.retestLiveDelivery")
        }}
      </button>
      <button v-if="sample && canProbe" @click="preview(true)">
        {{ msg("ui.accounts.simulateRecovery") }}
      </button>
      <button v-if="sample" @click="preview()">
        <RefreshCw />{{ msg("ui.accounts.simulateCheck") }}
      </button>
      <button
        v-else-if="state === 'login'"
        :disabled="busy"
        @click="$emit('renew')"
      >
        {{ msg("ui.accounts.signInAgain2") }}
      </button>
      <button
        v-else-if="!account.simulated && state !== 'limited'"
        :disabled="busy"
        @click="$emit('check')"
      >
        <RefreshCw />{{ msg("ui.accounts.checkNow") }}
      </button>
    </div>
    <small v-if="probeFailed" role="status">{{
      msg("ui.accounts.unableToRetestNowTryAgainLater")
    }}</small>
    <dl v-if="!account.simulated || sample">
      <div>
        <dt>{{ msg("ui.accounts.lastSuccessfulCheck") }}</dt>
        <dd>
          {{
            current.lastSuccess
              ? deliveryTime(current.lastSuccess)
              : msg("ui.accounts.noCheckThisSession")
          }}
        </dd>
      </div>
      <div>
        <dt>{{ msg("ui.accounts.nextMailCheck") }}</dt>
        <dd>{{ next }}</dd>
      </div>
      <div>
        <dt>{{ msg("ui.accounts.liveDelivery") }}</dt>
        <dd>{{ live }}</dd>
      </div>
      <div v-if="mode === 'smart' && current.nextLive">
        <dt>{{ msg("ui.accounts.nextLiveCheck") }}</dt>
        <dd>{{ deliveryTime(current.nextLive) }}</dd>
      </div>
    </dl>
    <SettingsRow :title="msg('ui.accounts.deliveryForThisAccount')">
      <select
        data-account-delivery
        :disabled="saving"
        :value="account.deliveryMode ?? ''"
        @change="change"
      >
        <option value="">
          {{ msg("ui.accounts.useDefault") }} · {{ modeTitle(globalMode) }}
        </option>
        <option value="smart">{{ modeTitle("smart") }}</option>
        <option v-for="n in minutes" :key="n" :value="String(n)">
          {{ modeTitle(`${n}`) }}
        </option>
        <option value="manual">{{ modeTitle("manual") }}</option>
      </select>
    </SettingsRow>
    <ServerFolders
      v-if="!account.simulated"
      :key="account.key"
      :account="account"
      :busy="busy"
    />
    <small v-if="failed" role="alert" class="danger">{{
      msg("ui.accounts.couldNotSaveTryAgain")
    }}</small>
    <template v-if="!account.simulated || sample">
      <button
        class="journal"
        data-sync-logs
        :aria-expanded="expanded"
        @click="expanded = !expanded"
      >
        <ChevronDown v-if="expanded" /><ChevronRight v-else />{{
          msg("ui.accounts.syncLogForThisSession")
        }}
      </button>
      <div v-if="expanded" class="entries">
        <small v-if="loading">{{ msg("ui.accounts.loading") }}</small>
        <button v-else-if="loadError" @click="load">
          {{ msg("ui.accounts.couldNotLoadRetry") }}
        </button>
        <small v-else-if="!logs.length">{{
          msg("ui.accounts.noManualChecksOrIssuesYet")
        }}</small>
        <details v-for="row in logs" :key="row.id">
          <summary>
            {{ deliveryTime(row.at) }} · {{ row.code }} · {{ row.title }}
          </summary>
          <p>{{ row.detail }}</p>
          <button @click="copy(row)">
            <Copy />{{
              copied === row.id
                ? msg("ui.common.copied")
                : copied === -row.id
                  ? msg("ui.accounts.copyFailedRetry")
                  : msg("ui.accounts.copyDiagnostics")
            }}
          </button>
        </details>
      </div>
    </template>
  </section>
</template>
<style scoped>
.delivery-details {
  flex: 1 0 100%;
  min-width: 0;
  margin: 8px 0 4px;
  padding: 12px 16px;
  border-radius: var(--radius-menu);
  background: var(--hover);
  container-type: inline-size;
  overflow-wrap: anywhere;
}
.intro {
  line-height: 1.6;
  flex-wrap: wrap;
  gap: 8px;
  color: var(--sub);
}
.intro span {
  flex: 1 1 210px;
}
.intro button,
.journal {
  color: var(--accent);
}
dl {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(130px, 100%), 1fr));
  gap: 12px;
  margin: 12px 0 4px;
  border-bottom: 1px solid var(--line);
  padding-bottom: 12px;
}
dt,
.entries {
  color: var(--sub);
  font-size: var(--caption);
}
dd {
  margin: 4px 0 0;
  font-weight: 500;
}
.journal {
  padding-inline: 0;
}
.entries details {
  position: static;
  border-top: 1px solid var(--line);
  padding-block: 6px;
}
.entries summary {
  cursor: pointer;
  line-height: 2;
}
.entries p {
  white-space: pre-wrap;
  user-select: text;
  line-height: 1.6;
}
@container (max-width:410px) {
  .settings-row {
    flex-direction: column;
    align-items: stretch;
    gap: 6px;
  }
  .settings-row select {
    max-width: 100%;
    width: 100%;
    min-width: 0;
  }
}
</style>
