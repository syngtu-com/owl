<script setup lang="ts">
// 勾选保留菜单，单选/管理关闭。Esc 只处理本层并把焦点还给邮箱入口。@author Andersen
import { plainKey } from "../../shared/composables/keyboard";
import { computed, ref, nextTick } from "vue";
import {
  Mails,
  Settings,
  ChevronsUpDown,
  ChevronRight,
  Check,
} from "lucide-vue-next";
import {
  allAccountsLabel,
  mailboxLabel,
} from "../../shared/composables/mailboxScope";
import MailBadge from "../../shared/icons/MailBadge.vue";
import { type Account, msg } from "../../bridge";
const props = defineProps<{
  accounts: Account[];
  active: Account[];
  all: boolean;
  open: boolean;
}>();
const emit = defineEmits<{
  manage: [];
  "update:open": [boolean];
  choose: ["visible" | "select" | "all", Account?];
}>();
const trigger = ref<HTMLButtonElement>();
// 只勾选部分邮箱时显示范围与简名，避免误以为正在查看所有邮箱。
const summary = computed(() => {
  const { active, all } = props;
  if (!active.length)
    return [msg("ui.common.accounts"), msg("ui.common.addAccount")];
  return [
    mailboxLabel(active, all),
    active.length === 1
      ? msg("ui.mail.singleAccount")
      : active.map((a) => a.email.split("@")[0]).join(msg("ui.mail.separator")),
  ];
});
function last(a: Account) {
  return a.visible && props.active.length === 1;
}

const panel = ref<HTMLElement>();
// 在邮箱选择器内移动，不触发勾选或切换。
async function navigate(e: KeyboardEvent) {
  if (!plainKey(e)) return;
  if (e.key === "Escape" && props.open) {
    e.preventDefault();
    e.stopPropagation();
    close();
    return;
  }
  if (
    !(e.target instanceof HTMLElement) ||
    !e.target.matches("button,input[type=checkbox]")
  )
    return;
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
  const fromTrigger = e.target === trigger.value;
  if (!props.open && (!fromTrigger || e.key === "Home" || e.key === "End"))
    return;
  e.preventDefault();
  e.stopPropagation();
  if (!props.open) {
    emit("update:open", true);
    await nextTick();
  }
  const items = Array.from(
    panel.value?.querySelectorAll<HTMLElement>(
      "button:enabled,input[type=checkbox]:enabled",
    ) ?? [],
  );
  if (!items.length) return;
  const index = items.indexOf(e.target);
  const next =
    e.key === "Home"
      ? 0
      : e.key === "End"
        ? items.length - 1
        : index < 0
          ? e.key === "ArrowUp"
            ? items.length - 1
            : 0
          : (index + items.length + (e.key === "ArrowUp" ? -1 : 1)) %
            items.length;
  items[next].focus({ preventScroll: true });
  items[next].scrollIntoView({ block: "nearest", inline: "nearest" });
}
function close() {
  emit("update:open", false);
  trigger.value?.focus();
}
function blur(e: FocusEvent) {
  if (
    e.relatedTarget instanceof Node &&
    !(e.currentTarget as HTMLElement).contains(e.relatedTarget)
  )
    emit("update:open", false);
}
</script>
<template>
  <div
    class="relative mailbox-switch"
    @click.stop
    @keydown="navigate"
    @focusout="blur"
  >
    <button
      ref="trigger"
      class="account"
      :aria-expanded="open"
      :title="summary.join(' · ')"
      :aria-label="msg('ui.mail.filterAccounts') + ' · ' + summary.join(' · ')"
      @click="$emit('update:open', !open)"
    >
      <MailBadge
        v-if="active.length === 1"
        :account="active[0]"
        :size="30"
      /><Mails v-else class="account-mark" /><span class="ellipsis grow">
        <b class="ellipsis">{{ summary[0] }}</b>
        <small class="ellipsis">{{ summary[1] }}</small> </span
      ><ChevronsUpDown />
    </button>
    <section
      ref="panel"
      class="popover"
      v-if="open"
      :aria-label="msg('ui.mail.viewAccounts')"
    >
      <template v-if="accounts.length">
        <small class="bar"
          ><span class="grow">{{ msg("ui.mail.viewAccounts") }}</span>
          {{ msg("ui.common.selected") }} {{ active.length }} /
          {{ accounts.length }}</small
        >
        <button :aria-pressed="all" @click="$emit('choose', 'all')">
          <Mails />{{ allAccountsLabel(accounts.length)
          }}<small v-if="all"><Check /></small
          ><small v-else>{{ msg("ui.mail.selectAll") }}</small>
        </button>
        <div class="mailbox-rows">
          <div class="bar" v-for="a in accounts" :key="a.key">
            <label class="mailbox-tick"
              ><input
                type="checkbox"
                :aria-label="a.email"
                :checked="a.visible"
                :disabled="last(a)"
                :title="
                  last(a)
                    ? msg('ui.mail.keepAtLeastOneAccountSelected')
                    : undefined
                "
                @change="$emit('choose', 'visible', a)" /></label
            ><button
              :title="msg('ui.mail.showOnly') + a.email"
              :class="{ muted: !a.visible }"
              @click="$emit('choose', 'select', a)"
            >
              <MailBadge :account="a" :size="18" /><span class="ellipsis">{{
                a.email
              }}</span>
            </button>
          </div>
        </div>
        <small>{{
          msg("ui.mail.checkToCombineClickAnAddressTo")
        }}</small></template
      >
      <button
        @click="
          $emit('manage');
          $emit('update:open', false);
        "
      >
        <Settings />{{ msg("ui.mail.manageAccounts")
        }}<ChevronRight class="end" />
      </button>
    </section>
  </div>
</template>
<style scoped>
.mailbox-switch .popover {
  width: min(288px, 75vw);
  max-height: min(420px, calc(100vh - 120px));
  padding: 9px;
  border-radius: var(--radius-panel);
  box-shadow: var(--elevation-menu);
}
.mailbox-rows {
  max-height: min(184px, 28vh);
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: 0 2px;
  border-top: 1px solid var(--edge);
}
.mailbox-rows .bar {
  gap: 0;
}
.mailbox-tick {
  display: grid;
  place-items: center;
  justify-content: center;
  flex: 0 0 30px;
  align-self: stretch;
  cursor: pointer;
  border-radius: var(--radius-control);
}
.mailbox-tick:has(input:enabled):hover {
  background: var(--hover);
}
.mailbox-tick:has(input:disabled) {
  cursor: default;
}
.mailbox-tick input {
  margin: 0;
}
.mailbox-rows .bar button {
  flex: 1;
  min-height: var(--control-height);
}
.mailbox-rows .bar button.muted {
  color: var(--sub);
}
.popover button .end {
  margin-left: auto;
  color: var(--dim);
}
.popover button span.ellipsis {
  display: block;
}
.popover .bar button {
  min-width: 0;
  overflow-wrap: anywhere;
  text-align: left;
  justify-content: flex-start;
}
.popover > small {
  padding: 5px 7px;
  color: var(--dim);
}
.popover > button:last-child {
  border-top: 1px solid var(--edge);
  margin-top: 4px;
}
</style>
