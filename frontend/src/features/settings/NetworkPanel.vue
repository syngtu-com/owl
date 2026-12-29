<script setup lang="ts">
import { mailboxLabel } from "../../shared/composables/mailboxScope";
import SegmentGroup from "../../shared/ui/SegmentGroup.vue";
// 共享连接草稿仅保存时写入，测试使用当前选项，不读取凭据。@author Andersen
import { computed, ref, watch } from "vue";
import {
  errorText,
  initial,
  call,
  connectionTestLabel,
  type Account,
  msg,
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
  System: msg("ui.common.systemProxy"),
  Http: "HTTP CONNECT",
  Socks5: "SOCKS5",
  Vpn: msg("ui.common.systemVpn"),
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
    ? msg("ui.settings.systemRouting")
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
    ? msg("ui.settings.individualProxy")
    : v.mode === "Vpn"
      ? msg("ui.settings.systemRouting")
      : v.selected.includes(key)
        ? msg("ui.settings.proxied")
        : msg("ui.settings.direct");
}
async function submit(a?: Account) {
  if (busy.value || (!a && !dirty.value)) return;
  busy.value = true;
  message.value = a
    ? msg("ui.settings.connectingTo") + a.imap + "…"
    : msg("ui.settings.saving");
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
        a.imap + " · " + result + msg("ui.settings.withoutSigningIn");
    else {
      message.value = msg("ui.settings.saved2");
      baseline.value = identity();
      emit("changed");
    }
  } catch (err) {
    message.value = errorText(err);
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <fieldset class="stack proxy-form" :disabled="busy">
    <div class="panel stack">
      <h3>{{ msg("ui.settings.connection") }}</h3>
      <SegmentGroup
        class="bar wrap route-modes"
        :aria-label="msg('ui.settings.connection')"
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
        >{{ msg("ui.settings.proxyAddress")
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
          ? msg("ui.settings.useHostAndPortWithoutCredentialsConnection")
          : draft.mode === "Vpn"
            ? msg("ui.settings.connectYourVpnFirstAccountsWithoutAn")
            : msg("ui.settings.usesStaticSystemHttpsAndEnvironmentProxies")
      }}</small>
    </div>
    <h3>{{ msg("ui.settings.accounts") }}</h3>
    <small v-if="draft.mode === 'Vpn'">{{
      msg("ui.settings.sharedSelectionsAreInactiveInVpnMode")
    }}</small>
    <small v-else>{{
      msg("ui.settings.chooseAccountsForTheSharedProxyEdit")
    }}</small>
    <small v-if="prefs.accounts.length" class="ellipsis" :title="sharedScope"
      >{{ msg("ui.settings.sharedProxy") }}{{ sharedScope }}</small
    >
    <SettingsGroup :label="msg('ui.settings.accounts')">
      <small v-if="!prefs.accounts.length">{{
        msg("ui.settings.saveTheProxyNowAndSelectIt")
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
        message || (dirty ? msg("ui.settings.unsavedChanges2") : "")
      }}</small>
      <button v-if="dirty" data-proxy-reset @click="reset">
        <RotateCcw aria-hidden="true" />{{ msg("ui.settings.revertChanges") }}
      </button>
      <button
        class="primary"
        data-proxy-save
        :disabled="!dirty"
        @click="submit()"
      >
        <Save aria-hidden="true" />{{ msg("ui.common.saveSettings") }}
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
