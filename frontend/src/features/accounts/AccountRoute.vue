<script setup lang="ts">
// 识别页和登录页共用邮箱的独立网络设置。@author Andersen
import { Globe } from "lucide-vue-next";
import { t } from "../../bridge";
const route = defineModel<string>("route", { required: true });
const endpoint = defineModel<string>("endpoint", { required: true });
</script>
<template>
  <div class="account-route stack">
    <label
      ><span class="bar"
        ><Globe />{{ t("网络与代理", "Network and proxy") }}</span
      >
      <select
        :aria-label="t('网络与代理', 'Network and proxy')"
        v-model="route"
        data-account-route
      >
        <option value="Direct">
          {{ t("直连 / 系统 VPN", "Direct / System VPN") }}
        </option>
        <option value="Shared">
          {{ t("共享代理设置", "Shared proxy settings") }}
        </option>
        <option value="System">{{ t("系统代理", "System proxy") }}</option>
        <option value="Http">HTTP CONNECT</option>
        <option value="Socks5">SOCKS5</option>
        <option value="Vpn">{{ t("系统 VPN", "System VPN") }}</option>
      </select>
    </label>
    <label v-if="['Http', 'Socks5'].includes(route)"
      >{{ t("独立代理", "Account proxy")
      }}<input
        v-model.trim="endpoint"
        placeholder="127.0.0.1:7890"
        autocomplete="off"
        maxlength="260"
    /></label>
    <small v-if="route !== 'Direct'">{{
      t(
        "仅用于此邮箱。系统浏览器授权页仍使用浏览器的网络设置。",
        "Only for this mailbox. Your browser uses its own network settings.",
      )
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
