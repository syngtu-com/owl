<script setup lang="ts">
// 阅读区发件摘要和收发件详情。@author Andersen
import { computed } from "vue";
import { ChevronDown, Search } from "lucide-vue-next";
import { date, initial, type Row, type Reading, msg } from "../../bridge";
import { isJunk } from "./folders";
import { avatarColor } from "../tasks/planner";
import MailBadge from "../../shared/icons/MailBadge.vue";
const emit = defineEmits<{ search: [string] }>();
const props = defineProps<{
  row: Row;
  mail: Pick<Reading, "from" | "to" | "cc">;
}>();
// 详情只从宿主提供的当前邮箱和过滤后的收发件字段取值。
const owner = computed(() =>
  initial.value?.accounts.find((a) => a.key === props.row.owner),
);
const senderName = computed(() => {
  const name = props.row.sender;
  const address = props.mail.from;
  return address && name && address !== name
    ? `${name}  <${address}>`
    : name || address;
});
</script>
<template>
  <div class="bar sender-row">
    <i class="avatar" :style="avatarColor(row.sender)">{{
      String.fromCodePoint((row.sender || mail.from).codePointAt(0) ?? 0x2022)
    }}</i>
    <div class="sender-identity grow">
      <b class="ellipsis" :title="senderName" dir="auto">{{
        row.sender || mail.from || msg("ui.mail.unknownSender")
      }}</b>
      <span
        v-if="mail.from && row.sender && mail.from !== row.sender"
        class="ellipsis"
        dir="ltr"
        :title="mail.from"
        >{{ mail.from }}</span
      >
      <span v-else-if="mail.to" class="ellipsis" :title="mail.to"
        >{{ msg("ui.common.to") }} · {{ mail.to }}</span
      >
    </div>
    <small class="full-date">{{ date(row.time, true) }}</small>
    <small class="short-date">{{ date(row.time) }}</small>
    <details class="relative sender-details">
      <summary
        :title="msg('ui.mail.messageDetails')"
        :aria-label="msg('ui.mail.messageDetails')"
      >
        <ChevronDown />
      </summary>
      <section class="popover">
        <div>
          <i class="avatar" :style="avatarColor(row.sender)">{{
            String.fromCodePoint(
              (row.sender || mail.from).codePointAt(0) ?? 0x2022,
            )
          }}</i>
          <div class="grow">
            <strong dir="auto">{{
              row.sender || mail.from || msg("ui.mail.unknownSender")
            }}</strong>
            <bdi
              v-if="mail.from && row.sender && row.sender !== mail.from"
              dir="ltr"
              >{{ mail.from }}</bdi
            >
            <div class="address-row" v-if="mail.to">
              <span>{{ msg("ui.common.to") }}</span><bdi>{{ mail.to }}</bdi>
            </div>
            <div class="address-row" v-if="mail.cc">
              <span>{{ msg("ui.common.cc") }}</span><bdi>{{ mail.cc }}</bdi>
            </div>
            <div
              v-if="owner && (initial?.accounts.length ?? 0) > 1"
              class="address-row"
            >
              <span>{{ msg("ui.mail.mailbox") }}</span>
              <div class="bar">
                <MailBadge :account="owner" :size="13" /><bdi dir="ltr">{{
                  owner.email
                }}</bdi>
              </div>
            </div>
            <small>{{ date(row.time, true) }}</small>
            <button
              v-if="
                mail.from &&
                !row.restricted &&
                !isJunk(row) &&
                !['Drafts', 'Sent'].includes(row.folder)
              "
              class="outline"
              @click="emit('search', mail.from)"
            >
              <Search />{{ msg("ui.mail.searchThisAddress") }}
            </button>
          </div>
        </div>
      </section>
    </details>
  </div>
</template>
<style scoped>
.sender-row {
  color: var(--sub);
  font-size: 13px;
  gap: 8px;
}
.sender-row > .avatar {
  width: 36px;
  height: 36px;
  font-size: 14px;
}
.sender-identity {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  min-width: 0;
  line-height: 1.48;
}
.sender-identity b {
  font-size: 14px;
  font-weight: 620;
  color: var(--text);
}
.sender-identity span {
  font-size: var(--caption);
  color: var(--sub);
}
.sender-row > small {
  font-variant-numeric: tabular-nums;
}
.sender-row small {
  color: var(--dim);
  font-size: var(--caption);
  white-space: pre;
}
.short-date {
  display: none;
}
.sender-details summary {
  width: 30px;
  height: 30px;
  justify-content: center;
}
.sender-details summary:before {
  display: none;
}
.sender-details[open] summary svg {
  transform: rotate(180deg);
}
.sender-details .popover {
  width: min(360px, 95vw);
  background: var(--list);
  color: var(--sub);
  padding: var(--space-md);
  user-select: text;
}
.sender-details .popover > div {
  display: flex;
  gap: 12px;
  align-items: flex-start;
  line-height: 1.6;
  font-size: 12px;
}
.sender-details .popover .avatar {
  width: 40px;
  height: 40px;
}
.sender-details .popover strong {
  font-size: 14px;
  color: var(--text);
  display: block;
}
.sender-details .address-row {
  display: grid;
  grid-template-columns: 5em minmax(0, 1fr);
  gap: var(--space-xs);
  margin-top: var(--space-xs);
}
.sender-details .address-row > span {
  color: var(--dim);
}
.sender-details .address-row .bar {
  gap: var(--space-xs);
}
.sender-details bdi {
  user-select: text;
  min-width: 0;
}
@container (width < 560px) {
  .short-date {
    display: inline;
  }
  .full-date {
    display: none;
  }
}

.sender-details:has(summary:focus-visible) summary,
.sender-details[open] summary {
  background: var(--hover);
}
.sender-details .popover .grow {
  min-width: 0;
  overflow-wrap: anywhere;
}
.sender-details .popover > div > .avatar {
  flex-shrink: 0;
}
.sender-details .popover small {
  display: block;
  margin-top: 6px;
  font-variant-numeric: tabular-nums;
}
</style>
