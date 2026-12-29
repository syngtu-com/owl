<script setup lang="ts">
// 识别页和登录页共用邮箱的独立网络设置。@author Andersen
import { Globe } from "lucide-vue-next";
import { msg } from "../../bridge";
const route = defineModel<string>("route", { required: true });
const endpoint = defineModel<string>("endpoint", { required: true });
</script>
<template>
  <div class="account-route stack">
    <label
      ><span class="bar"
        ><Globe />{{ msg("ui.accounts.networkAndProxy") }}</span
      >
      <select
        :aria-label="msg('ui.accounts.networkAndProxy')"
        v-model="route"
        data-account-route
      >
        <option value="Direct">
          {{ msg("ui.accounts.directSystemVpn") }}
        </option>
        <option value="Shared">
          {{ msg("ui.accounts.sharedProxySettings") }}
        </option>
        <option value="System">{{ msg("ui.common.systemProxy") }}</option>
        <option value="Http">HTTP CONNECT</option>
        <option value="Socks5">SOCKS5</option>
        <option value="Vpn">{{ msg("ui.common.systemVpn") }}</option>
      </select>
    </label>
    <label v-if="['Http', 'Socks5'].includes(route)"
      >{{ msg("ui.accounts.accountProxy")
      }}<input
        v-model.trim="endpoint"
        placeholder="127.0.0.1:7890"
        autocomplete="off"
        maxlength="260"
    /></label>
    <small v-if="route !== 'Direct'">{{
      msg("ui.accounts.onlyForThisMailboxYourBrowserUses")
    }}</small>
  </div>
</template>

<style scoped>
.settings .account-route label:first-child span {
  font-weight: 500;
  color: var(--listInk);
}
.account-route .bar svg {
  color: var(--accent);
}
.settings .account-route label:first-child select[data-account-route] {
  height: 34px;
  min-width: 0;
}
.account-route small {
  line-height: 1.55;
}
@container (max-width:360px) {
  .settings .account-route label:first-child {
    flex-wrap: wrap;
  }
  .settings .account-route label:first-child select[data-account-route] {
    margin-left: 0;
    max-width: 100%;
  }
}
</style>
