<script setup lang="ts">
import { mailboxLabel } from "../../shared/composables/mailboxScope";
import SegmentGroup from "../../shared/ui/SegmentGroup.vue";
// 共享连接草稿仅保存时写入，测试使用当前选项，不读取凭据。@author Andersen
import { computed, ref, watch } from "vue";
import {
  initial,
  call,
  t,
  connectionTestLabel,
  type Account,
} from "../../bridge";
import MailBadge from "../../shared/icons/MailBadge.vue";
import {
  RotateCcw,
  Save,
  Inbox,
  Monitor,
  Globe,
  Cable,
  ShieldCheck,
} from "lucide-vue-next";
import SettingsGroup from "../../shared/ui/SettingsGroup.vue";
const emit = defineEmits<{ changed: []; dirty: [boolean] }>();
const prefs = computed(() => initial.value!);
// 图标与宿主模式键对应，选择时只改变本页草稿。
const modeIcons = {
  System: Monitor,
  Http: Globe,
  Socks5: Cable,
  Vpn: ShieldCheck,
};
const modes = {
  System: t("系统代理", "System proxy"),
  Http: "HTTP CONNECT",
  Socks5: "SOCKS5",
  Vpn: t("系统 VPN", "System VPN"),
};
const message = ref(""),
  busy = ref(false);
// 只传递要保留的独立代理的标识，独立地址由 Rust 取回。
function snapshot() {
  const { mode, endpoint, selected, overrides } = prefs.value.proxy;
  const keep = Object.keys(overrides ?? {});
  return {
    mode,
    endpoint,
    selected: [...new Set([...selected, ...keep])],
    keep,
  };
}
const draft = ref(snapshot());
// 共享设置不包含独立代理，也不把 VPN 模式下保留的勾选显示成已生效。
const sharedScope = computed(() => {
  const v = draft.value;
  const accounts = prefs.value.accounts.filter(
    (a) => v.selected.includes(a.key) && !v.keep.includes(a.key),
  );
  return v.mode === "Vpn"
    ? t("系统路由", "System routing")
    : mailboxLabel(accounts);
});
const manual = computed(() => ["Http", "Socks5"].includes(draft.value.mode));
function identity() {
  const { mode, endpoint, selected, keep } = draft.value;
  return JSON.stringify([
    mode,
    manual.value ? endpoint : "",
    [...selected].sort(),
    [...keep].sort(),
  ]);
}
const baseline = ref(identity());
const dirty = computed(() => identity() !== baseline.value);
watch(dirty, (value) => emit("dirty", value), { flush: "sync" });
function reset() {
  draft.value = snapshot();
  baseline.value = identity();
  message.value = "";
}
watch(
  () => prefs.value.proxy,
  (next, previous) => {
    if (dirty.value || JSON.stringify(next) === JSON.stringify(previous))
      return;
    // 回读刚保存的配置时保留操作结果，其他窗口改变路由时清除旧提示。
    const saved = baseline.value;
    draft.value = snapshot();
    baseline.value = identity();
    if (saved !== baseline.value) message.value = "";
  },
);
function select(key: string, e: Event) {
  const v = draft.value;
  if ((e.target as HTMLInputElement).checked) v.selected.push(key);
  else {
    v.selected = v.selected.filter((k) => k !== key);
    v.keep = v.keep.filter((k) => k !== key);
  }
  message.value = "";
}
function status(key: string) {
  const v = draft.value;
  return v.keep.includes(key)
    ? t("独立代理", "Individual proxy")
    : v.mode === "Vpn"
      ? t("系统路由", "System routing")
      : v.selected.includes(key)
        ? t("使用代理", "Proxied")
        : t("直连", "Direct");
}
async function submit(a?: Account) {
  if (busy.value || (!a && !dirty.value)) return;
  busy.value = true;
  message.value = a
    ? t("正在连接 ", "Connecting to ") + a.imap + "…"
    : t("正在保存…", "Saving…");
  try {
    const result = await call<string>("account", {
      ...draft.value,
      endpoint: manual.value ? draft.value.endpoint : "",
      action: a ? "testRoute" : "network",
      index: a?.index,
      key: a?.key,
    });
    if (a)
      message.value =
        a.imap + " · " + result + t("，未尝试登录", " (without signing in)");
    else {
      message.value = t("已保存", "Saved");
      baseline.value = identity();
      emit("changed");
    }
  } catch (err) {
    message.value = String(err);
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <fieldset class="stack proxy-form" :disabled="busy">
    <div class="panel stack">
      <h3>{{ t("连接方式", "Connection") }}</h3>
      <SegmentGroup
        class="bar wrap route-modes"
        :aria-label="t('连接方式', 'Connection')"
      >
        <button
          v-for="(name, id) in modes"
          :key="id"
          :data-proxy-mode="id"
          :aria-pressed="draft.mode === id"
          :class="draft.mode === id ? 'active' : 'outline'"
          @click="
            draft.mode = id;
            message = '';
          "
        >
          <component :is="modeIcons[id]" aria-hidden="true" />{{ name }}
        </button>
      </SegmentGroup>
      <label v-if="manual"
        >{{ t("代理地址", "Proxy address")
        }}<input
          class="grow"
          v-model.trim="draft.endpoint"
          maxlength="260"
          placeholder="127.0.0.1:7890"
          autocomplete="off"
          @input="message = ''"
      /></label>
      <small>{{
        manual
          ? t(
              "填入主机和端口，例如 127.0.0.1:7890。仅支持免认证代理，连接失败时不会回退到直连。",
              "Use host and port without credentials. Connection failures never fall back to direct access.",
            )
          : draft.mode === "Vpn"
            ? t(
                "请先在系统中连接 VPN。未设置独立代理的邮箱遵循系统路由。",
                "Connect your VPN first. Accounts without an individual proxy follow system routes.",
              )
            : t(
                "使用系统静态 HTTPS 代理和环境变量。未匹配代理时直连，不解析 PAC 脚本。",
                "Uses static system HTTPS and environment proxies, with direct fallback. PAC scripts are unsupported.",
              )
      }}</small>
    </div>
    <h3>{{ t("适用邮箱", "Accounts") }}</h3>
    <small v-if="draft.mode === 'Vpn'">{{
      t(
        "共享勾选在 VPN 模式下不生效。取消勾选独立代理可改用系统路由。",
        "Shared selections are inactive in VPN mode. Uncheck an individual proxy to use system routing.",
      )
    }}</small>
    <small v-else>{{
      t(
        "共享设置适用于勾选的邮箱。独立代理请在邮箱管理中编辑，取消勾选可改为直连。",
        "Choose accounts for the shared proxy. Edit individual routes in Accounts or uncheck to remove them.",
      )
    }}</small>
    <small v-if="prefs.accounts.length" class="ellipsis" :title="sharedScope"
      >{{ t("共享设置 · ", "Shared proxy · ") }}{{ sharedScope }}</small
    >
    <SettingsGroup :label="t('适用邮箱', 'Accounts')">
      <small v-if="!prefs.accounts.length">{{
        t(
          "可以先保存代理，添加邮箱时选择「共享设置」。",
          "Save the proxy now and select it when adding an account.",
        )
      }}</small>
      <div class="bar route-row" v-for="a in prefs.accounts" :key="a.key">
        <label class="grow"
          ><input
            type="checkbox"
            data-proxy-account
            :checked="draft.selected.includes(a.key)"
            :disabled="draft.mode === 'Vpn' && !draft.keep.includes(a.key)"
            @change="select(a.key, $event)"
          /><MailBadge :account="a" :size="22" /><span
            class="truncate"
            :title="a.email"
            >{{ a.email }}</span
          ></label
        >
        <small :class="{ independent: draft.keep.includes(a.key) }">{{
          status(a.key)
        }}</small>
        <button v-if="!a.simulated" @click="submit(a)">
          <Inbox aria-hidden="true" />{{ connectionTestLabel("IMAP") }}
        </button>
      </div>
    </SettingsGroup>
    <div class="bar wrap">
      <small role="status" class="grow">{{
        message || (dirty ? t("尚未保存修改", "Unsaved changes") : "")
      }}</small>
      <button v-if="dirty" data-proxy-reset @click="reset">
        <RotateCcw aria-hidden="true" />{{ t("撤销更改", "Revert changes") }}
      </button>
      <button
        class="primary"
        data-proxy-save
        :disabled="!dirty"
        @click="submit()"
      >
        <Save aria-hidden="true" />{{ t("保存设置", "Save settings") }}
      </button>
    </div>
  </fieldset>
</template>
<style scoped>
.proxy-form {
  border: 0;
  margin: 0;
  padding: 0;
  min-width: 0;
  gap: 12px;
}
.proxy-form h3 {
  margin: 0;
}
.proxy-form .bar label {
  min-width: 0;
  justify-content: flex-start;
  gap: 12px;
}
.proxy-form input:not([type="checkbox"]) {
  max-width: none;
}
.proxy-form .truncate {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.proxy-form .bar small {
  overflow-wrap: anywhere;
}

.route-modes {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 6px;
}
.route-modes button {
  min-height: 34px;
}
.settings .proxy-form .route-row {
  min-height: 55px;
  gap: 14px;
}
.proxy-form .route-row label {
  cursor: pointer;
}
.proxy-form .route-row label:has(input:disabled) {
  cursor: default;
}
.route-row small,
.route-row button {
  flex: none;
}
.route-row .independent {
  color: var(--accent);
}
@container (max-width:600px) {
  .route-modes {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
@container (max-width:440px) {
  .route-row {
    flex-wrap: wrap;
  }
  .route-row label {
    flex-basis: 100%;
  }
  .route-row small {
    margin-right: auto;
  }
}
</style>
