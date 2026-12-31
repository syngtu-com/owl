<script setup lang="ts">
// 只展开当前邮箱的遗漏，不修改后台收信方式。@author Andersen
import { computed, ref, watch, nextTick, useId } from "vue";
import { ChevronDown, ChevronRight, Download } from "lucide-vue-next";
import {
  errorText,
  call,
  date,
  pulse,
  type Account,
  type SkippedMail,
  msg,
} from "../../bridge";

// 是否允许收信由父层与原生端分别校验。
const props = defineProps<{ account: Account; busy: boolean }>();
// 账户行内的展开状态和内容不进入全局缓存。
const expanded = ref(false);
const items = ref<SkippedMail[]>([]);
const loading = ref(false);
const failed = ref(false);
const submitting = ref("");
const message = ref("");
const sectionId = useId();
const disclosure = ref<HTMLButtonElement>();
// 一次仅允许一个用户发起的大邮件请求。
const inProgress = computed(() =>
  Object.values(pulse.value.deliveries ?? {}).some((v) => !!v.recovering),
);
// 切换邮箱、折叠或版本变化时忽略旧响应。
let sequence = 0;
async function load() {
  const current = ++sequence;
  failed.value = false;
  loading.value = true;
  try {
    const result = await call<SkippedMail[]>("skippedMail", {
      key: props.account.key,
    });
    if (current === sequence) items.value = result;
  } catch {
    if (current === sequence) failed.value = true;
  } finally {
    if (current === sequence) loading.value = false;
  }
}
watch(
  [
    expanded,
    () => props.account.key,
    () => props.account.skippedVersion,
    () => props.account.skippedCount,
  ],
  async () => {
    if (expanded.value && props.account.skippedCount) {
      await load();
      return;
    }
    sequence++;
    items.value = [];
    message.value = "";
    loading.value = false;
    if (!props.account.skippedCount) expanded.value = false;
  },
);
// 以原始字节限制判断，避免显示舍入后误导用户。
const mib = 1024 * 1024;
function sizeText(n: number | null) {
  if (n === null) return msg("ui.accounts.sizeUnknown");
  if (n < 1024) return n + " B";
  return n < mib
    ? Math.ceil(n / 1024) + " KiB"
    : Math.ceil((n / mib) * 10) / 10 + " MiB";
}
// 优先按稳定原因码显示，同时兼容旧版宿主。
/** 只使用宿主提供的来源类型，兼容旧的收件箱和已发送信封。 */
function source(item: SkippedMail) {
  if (item.custom) return msg("ui.accounts.customFolder");
  if (item.folder === "Spam") return msg("ui.mail.junk");
  if (item.folder === "Trash") return msg("ui.mail.trash");
  if (item.folder === "Archive") return msg("ui.common.archive");
  return item.sent ? msg("ui.common.sent") : msg("ui.common.inbox");
}
function reason(item: SkippedMail) {
  if (item.size !== null && item.size > 32 * mib)
    return msg("ui.accounts.over32MibViewInWebmail");
  const reasons: Record<string, string> = {
    large: msg("receive.large"),
    quota: msg("receive.quota"),
    size: msg("receive.size"),
    unavailable: msg("receive.unavailable"),
    incomplete: msg("receive.incomplete"),
    parse: msg("receive.parse"),
    服务器未返回完整原信: msg("receive.incomplete"),
    "单封超过 16 MiB": msg("receive.large"),
    "本轮 64 MiB 额度不足": msg("receive.quota"),
    服务器未返回邮件大小: msg("receive.size"),
    服务器未返回原信: msg("receive.unavailable"),
    邮件解析失败: msg("receive.parse"),
  };
  return Object.hasOwn(reasons, item.reason)
    ? reasons[item.reason]
    : msg("receive.other");
}
// 每次点击只授权当前邮件，折叠和关闭设置不触发下载。
async function recover(item: SkippedMail) {
  if (props.busy || submitting.value || inProgress.value) return;
  submitting.value = item.token;
  message.value = "";
  try {
    await call("recoverMail", { key: props.account.key, token: item.token });
    if (expanded.value) disclosure.value?.focus({ preventScroll: true });
  } catch (error) {
    if (!expanded.value || !props.account.skippedCount) return;
    message.value = errorText(error);
    await load();
  } finally {
    submitting.value = "";
  }
}
// 收起后恢复键盘焦点，保留当前邮箱的滚动位置。
async function collapse() {
  expanded.value = false;
  await nextTick();
  disclosure.value?.focus({ preventScroll: true });
}
</script>

<template>
  <div
    v-if="account.skippedCount"
    class="skipped"
    @keydown.esc.stop.prevent="collapse"
  >
    <button
      ref="disclosure"
      type="button"
      data-skipped-toggle
      :aria-expanded="expanded"
      :aria-controls="sectionId"
      @click="expanded = !expanded"
    >
      <ChevronDown v-if="expanded" aria-hidden="true" /><ChevronRight
        v-else
        aria-hidden="true"
      />
      {{
        expanded
          ? msg("ui.accounts.hideSkippedMessages")
          : msg("ui.accounts.viewSkippedMessages")
      }}
      ({{ account.skippedCount }})
    </button>
    <section
      :id="sectionId"
      v-show="expanded"
      :aria-label="msg('ui.accounts.skippedMessages') + ' · ' + account.email"
      :aria-busy="loading"
    >
      <p v-if="failed" role="alert">
        {{ msg("ui.accounts.couldNotLoadMessages") }}
        <button @click="load">{{ msg("ui.accounts.reload") }}</button>
      </p>
      <p v-else-if="loading && !items.length" role="status">
        {{ msg("ui.accounts.loading") }}
      </p>
      <template v-else>
        <p v-if="account.simulated">
          {{ msg("ui.accounts.offlineDemoCreateA17MibSample") }}
        </p>
        <p v-else>
          {{ msg("ui.accounts.syncOnlyTheMessagesYouChooseUp") }}
        </p>
        <p v-if="message" role="alert">{{ message }}</p>
        <ul>
          <li v-for="item in items" :key="item.token">
            <div class="description">
              <strong dir="auto">{{
                item.subject || msg("ui.accounts.noSubject")
              }}</strong>
              <small
                >{{ source(item) }}
                ·
                <bdi>{{
                  item.address || msg("ui.accounts.unknownAddress")
                }}</bdi><template v-if="item.time">
                  · {{ date(item.time, true) }}</template
                ></small
              >
              <small>{{ sizeText(item.size) }} · {{ reason(item) }}</small>
            </div>
            <button
              v-if="item.size === null || item.size <= 32 * mib"
              type="button"
              data-recover-mail
              :aria-label="
                msg('ui.accounts.syncThisMessage') +
                ' · ' +
                (item.subject || item.address) +
                ' · ' +
                sizeText(item.size)
              "
              :disabled="busy || inProgress || !!submitting || loading"
              @click="recover(item)"
            >
              <Download aria-hidden="true" />
              {{
                account.recovering === item.token || submitting === item.token
                  ? msg("ui.accounts.syncing")
                  : msg("ui.accounts.syncThisMessage")
              }}
            </button>
          </li>
        </ul>
      </template>
    </section>
  </div>
</template>

<style scoped>
.skipped {
  flex: 0 0 100%;
  min-width: 0;
  box-sizing: border-box;
  padding-inline-start: 46px;
}
.skipped button {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  min-height: 28px;
  color: var(--accent);
}
.skipped button:hover:not(:disabled) {
  background: var(--hover);
}
.skipped [data-skipped-toggle] {
  padding: 0 5px;
  margin-inline-start: -5px;
}
.skipped section {
  padding-block: 4px;
}
.skipped p,
.skipped small {
  font-size: 12px;
  line-height: 1.55;
  margin: 0;
  color: var(--dim);
  display: block;
}
.skipped ul {
  list-style: none;
  margin: 8px 0 0;
  padding: 0;
}
.skipped li {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px 16px;
  border-top: 1px solid var(--line);
  padding-block: 10px;
}
.skipped li:last-child {
  padding-bottom: 0;
}
.description {
  flex: 1 1 220px;
  min-width: 0;
  overflow-wrap: anywhere;
}
.description strong {
  display: block;
  font-weight: 500;
  font-size: 13px;
  margin-bottom: 2px;
}
.skipped [data-recover-mail] {
  padding-inline: 10px;
  background: var(--hover);
  border: 1px solid var(--line);
}
@container (max-width:460px) {
  .skipped {
    padding-inline-start: 0;
  }
}
</style>
