<script setup lang="ts">
// 各处共享随包品牌图标和 v1 用户自选标识，不从网络加载图片。@author Andersen
import { computed } from "vue";
import {
  BriefcaseBusiness,
  CodeXml,
  Globe,
  GraduationCap,
  Headset,
  House,
  Mail,
  Users,
  Wallet,
} from "lucide-vue-next";
import { providerIcon } from "./mail";
import type { Account } from "../../bridge";
const props = withDefaults(
  defineProps<{
    account?: Pick<Account, "email" | "provider" | "icon">;
    size?: number;
  }>(),
  { size: 18 },
);
const glyphs = {
  mail: Mail,
  work: BriefcaseBusiness,
  home: House,
  team: Users,
  study: GraduationCap,
  finance: Wallet,
  support: Headset,
  code: CodeXml,
  globe: Globe,
};
const tones = {
  gray: "#60636b",
  blue: "#3476d9",
  indigo: "#5862d7",
  violet: "#9452c8",
  pink: "#c34580",
  red: "#d44f4c",
  orange: "#d37228",
  green: "#348852",
  teal: "#148678",
  cyan: "#2087a8",
};
const glyph = computed(
  () => glyphs[props.account?.icon?.glyph as keyof typeof glyphs],
);
const background = computed(
  () => tones[props.account?.icon?.tone as keyof typeof tones] ?? tones.gray,
);
</script>
<template>
  <span
    aria-hidden="true"
    class="mail-badge"
    :style="{
      width: size + 'px',
      height: size + 'px',
      fontSize: size * 0.64 + 'px',
      background: account?.provider === 'custom' ? background : '#fff',
    }"
  >
    <img
      v-if="account?.provider !== 'custom'"
      :src="providerIcon(account?.provider)"
      alt=""
    />
    <component v-else-if="glyph" :is="glyph" /><template v-else>{{
      account.email.trim().slice(0, 1).toUpperCase() || "A"
    }}</template>
  </span>
</template>
<style scoped>
.mail-badge {
  display: inline-flex;
  justify-content: center;
  align-items: center;
  flex: none;
  overflow: hidden;
  border-radius: 24%;
  color: #fff;
  font-weight: 600;
  vertical-align: middle;
}
.mail-badge img {
  width: 100%;
  height: 100%;
  padding: 0;
  border-radius: 0;
}
.mail-badge svg {
  width: 74%;
  height: 74%;
}
</style>
