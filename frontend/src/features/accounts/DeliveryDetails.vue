<script setup lang="ts">
// 当前邮箱的检查计划与按需读取的脱敏记录。@author Andersen
import { computed, ref, watch } from "vue";
import { ChevronDown, ChevronRight, Copy, RefreshCw } from "lucide-vue-next";
import { call, initial, t, save, type Account } from "../../bridge";
import { minutes, modeTitle, deliveryTime } from "./delivery";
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
    return t(
      "离线示例邮箱。可切换收信方式，不会连接服务器。",
      "Offline sample. Changing delivery settings does not connect to a server.",
    );
  switch (state.value) {
    case "poll":
      return current.value.liveState === "unsupported"
        ? t(
            "服务器未声明支持实时监听。Owl 会自动检查新邮件。",
            "The server did not advertise IDLE. Owl checks for mail automatically.",
          )
        : t(
            "Owl 会根据使用情况调整检查频率。",
            "Owl adapts checks to your activity.",
          );
    case "fallback":
      if (current.value.liveState === "compatible")
        return t(
          "定时收信 · 兼容模式。实时监听连续异常，Owl 将每天重新检测一次。",
          "Scheduled delivery · Compatibility mode. Owl retries live delivery daily.",
        );
      return current.value.nextLive
        ? t(
            "实时监听暂不可用。Owl 会定时检查新邮件，并自动尝试恢复实时接收。",
            "Live delivery is temporarily unavailable. Scheduled checks continue while Owl retries.",
          )
        : t("正在使用定时检查。", "Using scheduled checks.");
    case "disabled":
      return t(
        "请在邮箱网页版开启 IMAP 客户端访问，或联系管理员。开启后点击「立即检查」。",
        "Enable IMAP in webmail or ask your administrator. Then check again.",
      );
    case "login":
      return t(
        "当前授权不可用。重新登录后将恢复此邮箱的自动收信。",
        "Sign in again to resume delivery for this account.",
      );
    case "queued":
      return t(
        "检查已排队，无需重复点击。",
        "This check is queued. No further action is needed.",
      );
    case "limited":
      return t(
        "服务商限制了登录频率。等待期间暂停连接，避免延长限制。",
        "The provider has limited sign-ins. Connections are paused during the cooldown.",
      );
    case "offline":
      return t(
        "当前网络不可用，恢复连接后会按设置检查。",
        "Offline. Checks will resume according to your settings.",
      );
    case "retry":
      return t(
        "上次检查未完成，可能有新邮件尚未显示。Owl 会自动重试。",
        "The last check failed. New mail may be delayed. Owl will retry automatically.",
      );
    case "waiting":
      return t(
        "已临时加快检查，收到新邮件或满 3 分钟后自动结束。",
        "Checking more often until mail arrives or three minutes pass.",
      );
    case "paused":
      return t(
        "自动收信已暂停。请确认后台收信和凭据设置。",
        "Check background delivery and credential settings.",
      );
    case "live":
      return t(
        "新邮件到达后自动收取，并定期校准收件箱。",
        "Mail is received as it arrives, with periodic inbox checks.",
      );
    default:
      return mode.value === "manual"
        ? t("点击同步时才会收取新邮件。", "Check for new mail only on request.")
        : t(
            "此邮箱单独调度，不影响其他邮箱。",
            "This account is scheduled independently.",
          );
  }
});
const next = computed(() => {
  if (props.account.simulated && !sample.value) return "—";
  if (state.value === "live") return t("来信时", "On arrival");
  if (state.value === "queued") return t("已排队", "Queued");
  if (state.value === "checking") return t("正在检查", "Checking");
  if (mode.value === "manual") return t("手动触发", "On request");
  return deliveryTime(current.value.nextCheck);
});
const live = computed(() => {
  if (mode.value !== "smart") return t("未启用", "Off");
  if (state.value === "live") return t("已连接", "Connected");
  if (state.value === "connecting") return t("正在连接", "Connecting");
  if (current.value.liveState === "unsupported")
    return t("未声明支持", "Not advertised");
  if (current.value.nextLive) return t("暂不可用", "Unavailable");
  if (["poll", "waiting"].includes(state.value ?? ""))
    return t("使用轮询", "Polling");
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
    :aria-label="t('同步详情', 'Delivery details')"
    @keydown.esc.stop="$emit('close')"
  >
    <div class="bar intro">
      <span class="grow"
        ><strong v-if="sample">{{ t("离线示例", "Offline example") }} · </strong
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
            ? t("稍后可检测", "Retry shortly")
            : t("重新检测", "Retest live delivery")
        }}
      </button>
      <button v-if="sample && canProbe" @click="preview(true)">
        {{ t("模拟恢复监听", "Simulate recovery") }}
      </button>
      <button v-if="sample" @click="preview()">
        <RefreshCw />{{ t("模拟检查", "Simulate check") }}
      </button>
      <button
        v-else-if="state === 'login'"
        :disabled="busy"
        @click="$emit('renew')"
      >
        {{ t("重新登录", "Sign in again") }}
      </button>
      <button
        v-else-if="!account.simulated && state !== 'limited'"
        :disabled="busy"
        @click="$emit('check')"
      >
        <RefreshCw />{{ t("立即检查", "Check now") }}
      </button>
    </div>
    <small v-if="probeFailed" role="status">{{
      t("当前无法检测，请稍后重试。", "Unable to retest now. Try again later.")
    }}</small>
    <dl v-if="!account.simulated || sample">
      <div>
        <dt>{{ t("上次成功收信", "Last successful check") }}</dt>
        <dd>
          {{
            current.lastSuccess
              ? deliveryTime(current.lastSuccess)
              : t("本次尚无记录", "No check this session")
          }}
        </dd>
      </div>
      <div>
        <dt>{{ t("下次收信检查", "Next mail check") }}</dt>
        <dd>{{ next }}</dd>
      </div>
      <div>
        <dt>{{ t("实时监听", "Live delivery") }}</dt>
        <dd>{{ live }}</dd>
      </div>
      <div v-if="mode === 'smart' && current.nextLive">
        <dt>{{ t("下次监听检测", "Next live check") }}</dt>
        <dd>{{ deliveryTime(current.nextLive) }}</dd>
      </div>
    </dl>
    <SettingsRow :title="t('此邮箱收信方式', 'Delivery for this account')">
      <select
        data-account-delivery
        :disabled="saving"
        :value="account.deliveryMode ?? ''"
        @change="change"
      >
        <option value="">
          {{ t("跟随全局", "Use default") }} · {{ modeTitle(globalMode) }}
        </option>
        <option value="smart">{{ modeTitle("smart") }}</option>
        <option v-for="n in minutes" :key="n" :value="String(n)">
          {{ modeTitle(`${n}`) }}
        </option>
        <option value="manual">{{ modeTitle("manual") }}</option>
      </select>
    </SettingsRow>
    <small v-if="failed" role="alert" class="danger">{{
      t("设置未保存，请重试。", "Could not save. Try again.")
    }}</small>
    <template v-if="!account.simulated || sample">
      <button
        class="journal"
        data-sync-logs
        :aria-expanded="expanded"
        @click="expanded = !expanded"
      >
        <ChevronDown v-if="expanded" /><ChevronRight v-else />{{
          t("本次运行的同步记录", "Sync log for this session")
        }}
      </button>
      <div v-if="expanded" class="entries">
        <small v-if="loading">{{ t("正在读取…", "Loading…") }}</small>
        <button v-else-if="loadError" @click="load">
          {{ t("读取失败，重试", "Could not load. Retry") }}
        </button>
        <small v-else-if="!logs.length">{{
          t("暂无手动检查或异常记录", "No manual checks or issues yet")
        }}</small>
        <details v-for="row in logs" :key="row.id">
          <summary>
            {{ deliveryTime(row.at) }} · {{ row.code }} · {{ row.title }}
          </summary>
          <p>{{ row.detail }}</p>
          <button @click="copy(row)">
            <Copy />{{
              copied === row.id
                ? t("已复制", "Copied")
                : copied === -row.id
                  ? t("复制失败，重试", "Copy failed. Retry")
                  : t("复制诊断信息", "Copy diagnostics")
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
