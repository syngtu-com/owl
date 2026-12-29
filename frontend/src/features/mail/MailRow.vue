<script setup lang="ts">
// 行高由虚拟滚动统一管理。仅发出当前双键对应的操作，不持有邮件正文。@author Andersen
import { computed } from "vue";
import { contextKey, plainKey } from "../../shared/composables/keyboard";
import {
  Square,
  SquareCheck,
  Star,
  Paperclip,
  ShieldAlert,
} from "lucide-vue-next";
import { date, quadrants, type Account, type Row, msg } from "../../bridge";
import MailBadge from "../../shared/icons/MailBadge.vue";
import { avatarColor, type Priority } from "../tasks/planner";
const props = defineProps<{
  r: Row;
  account?: Account;
  folder: string;
  multi: boolean;
  active: boolean;
  height: number;
  index: number;
  avatars: boolean;
}>();
// 已缓存的列表行只随语言重绘系统文字。用户填写的同名主题或地址保持原样。
const sender = computed(() =>
  props.r.missingRecipient
    ? msg("mail.noRecipient")
    : props.r.senderParts?.join(msg("risk.blocked")) ?? props.r.sender,
);
const subject = computed(() =>
  props.r.missingTitle
    ? msg("mail.noSubject")
    : props.r.titleParts?.join(msg("risk.blocked")) ?? props.r.title,
);
const emit = defineEmits<{
  pick: [MouseEvent];
  menu: [MouseEvent | KeyboardEvent];
  navigate: [KeyboardEvent, number];
}>();
function navigate(event: KeyboardEvent, index: number) {
  if (contextKey(event)) return emit("menu", event);
  if (!plainKey(event)) return;
  if (
    !["ArrowDown", "ArrowUp", "PageDown", "PageUp", "Home", "End"].includes(
      event.key,
    )
  )
    return;
  event.preventDefault();
  event.stopPropagation();
  emit("navigate", event, index);
}
</script>
<template>
  <button
    type="button"
    :aria-pressed="active"
    :data-restricted="r.restricted || undefined"
    :style="{ height: height + 'px' }"
    class="row"
    :class="{
      active,
      compact: height <= 69,
      comfortable: height >= 104,
      unread: r.unread,
      'unread-view': folder === 'Unread',
    }"
    @click="$emit('pick', $event)"
    @contextmenu.prevent="$emit('menu', $event)"
    :data-mail-index="index"
    @keydown="navigate($event, index)"
    aria-haspopup="menu"
  >
    <component v-if="multi" :is="active ? SquareCheck : Square" /><i
      v-else-if="avatars"
      :style="avatarColor(sender)"
      class="avatar"
      aria-hidden="true"
      >{{ String.fromCodePoint(sender.codePointAt(0) ?? 0x2022) }}</i
    >
    <div class="grow row-main">
      <div class="bar origin">
        <b class="ellipsis grow" :title="sender" dir="auto">{{
          sender || msg("ui.mail.unknownSender")
        }}</b>
        <Star
          v-if="r.starred"
          class="gold"
          :aria-label="msg('ui.mail.starred')"
        />
        <Paperclip
          :aria-label="r.files + msg('ui.mail.attachments')"
          v-if="r.files"
        />
        <small v-if="folder === 'Unread'" class="pin-status"
          ><span
            v-if="r.unread"
            class="new-dot"
            :aria-label="msg('ui.mail.unread')"
          ></span
          ><template v-else>{{ msg("ui.mail.read") }}</template></small
        ><small>{{ date(r.time) }}</small>
      </div>
      <div class="ellipsis subject" :title="subject" dir="auto">
        <span v-if="r.awaiting && folder === 'Drafts'" class="priority"
          >{{ msg("ui.mail.review") }} · </span
        >{{ subject || msg("ui.mail.noSubject") }}
      </div>
      <small
        v-if="height > 69"
        :class="['ellipsis', 'preview', { danger: r.restricted }]"
        dir="auto"
        ><ShieldAlert v-if="r.restricted" />{{
          r.restricted
            ? msg("ui.common.restricted")
            : r.snippet || msg("ui.mail.noMessageBody")
        }}</small
      >
      <small class="bar row-meta"
        ><span v-if="r.restricted && height <= 69" class="danger restricted"
          ><ShieldAlert />{{ msg("ui.common.restricted") }}</span
        ><span v-if="r.quadrant" class="priority" :data-q="r.quadrant">{{
          quadrants[r.quadrant as Priority]
        }}</span
        ><MailBadge :account="account" :size="13" /><span
          class="ellipsis"
          :title="account?.email"
          >{{ account?.email }}</span
        ></small
      >
    </div>
  </button>
</template>
<style scoped>
/* 虚拟行只分配内部留白，外部尺寸始终由滚动窗口决定。 */
.list button.row {
  border: 0;
  border-radius: 10px;
  gap: 10px;
  padding: 0 11px 0 15px;
  color: var(--text);
  font-weight: 400;
  align-items: center;
}
.list .row:not(.active):hover {
  background: var(--hover);
}
.list .row.active {
  background: var(--selected);
}
.row-main {
  display: grid;
  min-width: 0;
  grid-template-columns: minmax(0, 1fr);
  gap: 2px;
}
.list .row .origin {
  gap: 5px;
  min-height: 18px;
  line-height: 18px;
}
.list .row .origin b {
  font-size: 14px;
  font-weight: 550;
  letter-spacing: -0.012em;
  text-align: start;
}
.list .row.unread .origin b {
  font-weight: 700;
}
.list .row .origin small {
  font-weight: 400;
  white-space: nowrap;
  color: var(--dim);
  font-size: var(--caption);
  font-variant-numeric: tabular-nums;
}
.list .row.unread .origin small {
  color: var(--accent);
}
.row .origin svg {
  width: 14px;
  height: 14px;
  color: var(--sub);
}
.row .origin .gold {
  color: var(--star);
  fill: currentColor;
}
.list .row .avatar {
  align-self: flex-start;
  margin-top: 10px;
  width: 32px;
  height: 32px;
  font-size: 13px;
}
.list .row.compact .avatar {
  width: 28px;
  height: 28px;
  margin-top: 8px;
}
.list .row.comfortable .avatar {
  width: 36px;
  height: 36px;
  margin-top: 13px;
  font-size: 14px;
}
.row > svg {
  align-self: flex-start;
  margin-top: 11px;
}
.row.active > svg {
  color: var(--accent);
}
.list .row .row-main > .subject {
  opacity: 1;
  font-size: var(--body-size);
  line-height: 18px;
  text-align: start;
}
.list .row.unread .subject {
  font-weight: 600;
}
.list .row .row-main > small.preview {
  margin: 0;
  opacity: 1;
  font-size: var(--caption);
  line-height: 16px;
  text-align: start;
  color: var(--dim);
}
.list .row .row-main > small.preview.danger {
  color: var(--error);
}
.preview svg,
.restricted svg {
  width: 13px;
  height: 13px;
  margin-right: 3px;
}
.list .row .row-meta {
  opacity: 1;
  min-width: 0;
  gap: 4px;
  line-height: 16px;
  font-size: 11.5px;
  margin-top: 1px;
  color: var(--dim);
}
.list .row .priority {
  color: var(--sub);
  margin-right: 4px;
}
.list .row .row-meta span.ellipsis {
  flex: 0 1 auto;
  min-width: 0;
}
.row.compact .row-main {
  gap: 1px;
}
.row.comfortable .row-main {
  gap: 4px;
}
.row.comfortable .origin b {
  font-size: 15px;
}
.row.comfortable .row-main > .subject {
  font-size: 14px;
}
.row.active:before {
  inset-block: 19%;
  width: 3px;
}
/* 未读视图会固定刚刚阅读的一封邮件，保留状态宽度以免时间跳动。 */
.list .row.unread-view:after {
  content: none;
}
.list .row .pin-status {
  width: 2.3em;
  flex: none;
  text-align: right;
}
.list .row .new-dot {
  display: inline-block;
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--unread);
}
.list .row.unread:after {
  width: 6px;
  height: 6px;
  top: 15px;
  left: 5px;
  background: var(--unread);
}
.list .row.compact.unread:after {
  top: 13px;
}
.list .row.comfortable.unread:after {
  top: 19px;
}
.row .restricted {
  white-space: nowrap;
  display: flex;
  align-items: center;
  flex: none;
}
.list .row .row-main > .danger + small.row-meta {
  display: flex;
}
.list .row .row-meta .priority {
  white-space: nowrap;
  min-width: 0;
  max-width: 56%;
  text-overflow: ellipsis;
  overflow: hidden;
}
.list .row .row-meta .restricted {
  min-width: 0;
  max-width: 52%;
  overflow: hidden;
}
.list .row:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}
</style>
