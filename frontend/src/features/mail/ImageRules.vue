<script setup lang="ts">
import { globalAccountsLabel } from "../../shared/composables/mailboxScope";
// 意图、范围、保存分开。仅传双键与用户意图，规则和授权由 Rust 再验证。@author Andersen
import { computed, ref, watch, nextTick } from "vue";
import {
  ChevronDown,
  ShieldCheck,
  ShieldBan,
  Save,
  Trash2,
  Pause,
  Play,
  X,
} from "lucide-vue-next";
import SegmentGroup from "../../shared/ui/SegmentGroup.vue";
import ActionMenu from "../../shared/ui/ActionMenu.vue";
import {
  call,
  t,
  initial,
  type Key,
  type ImageSource,
  type SourceRule,
} from "../../bridge";
const props = defineProps<{
  mail: Key;
  host: string;
  resource?: string;
  blocked?: boolean;
  source?: ImageSource;
}>();
// 授权针对邮件实际归属的邮箱，与主视图的勾选数量无关。
function onlyAccount(key: string) {
  const email = initial.value?.accounts.find((a) => a.key === key)?.email;
  return email
    ? t("仅 ", "Only ") + email
    : t("仅收件邮箱", "Receiving account only");
}
const emit = defineEmits<{ changed: [] }>();
type Scope = "message" | "sender" | "domain";
const intent = ref<{ scope: Scope; block: boolean }>(),
  all = ref(false),
  pending = ref(false);
watch(
  () => [
    props.mail.id,
    props.mail.owner,
    props.host,
    props.resource,
    props.source,
  ],
  () => (intent.value = undefined),
);
const mayAllow = computed(
  () =>
    !props.blocked &&
    (!props.resource || props.resource === "image") &&
    props.host,
);
// 在用户确认前停留在当前来源。Esc 只收起意图，不触发全局关窗或切换原信。
const panel = ref<HTMLElement>();
const trigger = ref<HTMLButtonElement>();
function cancel() {
  if (pending.value) return;
  intent.value = undefined;
  trigger.value?.focus({ preventScroll: true });
}
function choose(scope: Scope, block = false) {
  intent.value = { scope, block };
  all.value = false;
  // 展开后只滚动最近的阅读区，避免键盘焦点落在可见区外。
  nextTick(() => {
    panel.value?.focus({ preventScroll: true });
    panel.value?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });
}
const label = (rule: SourceRule) =>
  rule.scope === "domain"
    ? t("精确域名", "Exact domain")
    : rule.scope.sender || t("此邮件", "This message");
const editing = computed(() =>
  props.source?.rules.some(
    (r) =>
      r.host === props.host &&
      (r.owner === null) === all.value &&
      (r.scope === "domain"
        ? "domain"
        : r.scope.sender
          ? "sender"
          : "message") === intent.value?.scope,
  ),
);
async function save(rule?: SourceRule, remove = false) {
  if (pending.value || props.source?.locked) return;
  pending.value = true;
  try {
    if (rule)
      await call("settings", { action: "content", value: rule, remove });
    else if (intent.value)
      await call("security", {
        action: "rule",
        id: props.mail.id,
        owner: props.mail.owner,
        host: props.host,
        ...intent.value,
        all: all.value,
        resource: props.resource,
      });
    intent.value = undefined;
    emit("changed");
  } finally {
    pending.value = false;
  }
}
</script>
<template>
  <ActionMenu :label="t('来源权限', 'Content permissions') + ' · ' + host">
    <template #trigger="{ show, open }"
      ><button
        class="outline"
        ref="trigger"
        data-permission
        :disabled="pending || source?.locked"
        :aria-expanded="open"
        aria-haspopup="menu"
        @click="show"
        @keydown.up.down.prevent="show"
      >
        {{ t("权限", "Permissions") }}<ChevronDown /></button
    ></template>
    <template v-if="mayAllow">
      <button role="menuitem" @click="choose('message')">
        <ShieldCheck />{{ t("允许此邮件", "Allow this message") }}
      </button>
      <button
        v-if="!source || source.sender"
        role="menuitem"
        @click="choose('sender')"
      >
        <ShieldCheck />{{ t("信任此发件人", "Trust this sender") }}
      </button>
      <button role="menuitem" @click="choose('domain')">
        <ShieldCheck />{{ t("信任此域名", "Trust this domain") }}
      </button>
      <hr />
    </template>
    <button role="menuitem" @click="choose('message', true)">
      <ShieldBan />{{
        t("阻止此邮件的此类内容", "Block this content in this message")
      }}
    </button>
    <button
      v-if="!source || source.sender"
      role="menuitem"
      @click="choose('sender', true)"
    >
      <ShieldBan />{{
        t("阻止此发件人的此类内容", "Block this content from sender")
      }}
    </button>
    <button v-if="host" role="menuitem" @click="choose('domain', true)">
      <ShieldBan />{{ t("始终阻止此域名", "Always block this domain") }}
    </button>
  </ActionMenu>
  <div v-for="rule in source?.rules" class="bar wrap rule-row">
    <small class="grow"
      >{{ rule.block ? t("阻止", "Block") : t("允许", "Allow") }} ·
      {{ label(rule) }} ·
      {{ rule.owner ? onlyAccount(rule.owner) : globalAccountsLabel() }}
      {{ !rule.host ? t(" · 全部来源", " · All sources") : "" }}
      {{ rule.paused ? t("已暂停", "Paused") : "" }}</small
    >
    <button :disabled="pending || source?.locked" @click="save(rule)">
      <Play v-if="rule.paused" /><Pause v-else />{{
        rule.paused ? t("恢复", "Resume") : t("暂停", "Pause")
      }}
    </button>
    <button :disabled="pending || source?.locked" @click="save(rule, true)">
      <Trash2 />{{ t("移除", "Remove") }}
    </button>
  </div>
  <div
    ref="panel"
    class="stack rule-row rule-intent"
    tabindex="-1"
    role="group"
    :aria-label="t('确认来源权限', 'Review permissions')"
    @keydown.esc.stop.prevent="cancel"
    v-if="intent"
  >
    <b
      >{{
        intent.block
          ? t("持续阻止", "Always block")
          : t("持续允许", "Always allow")
      }}
      · {{ host }} ·
      {{
        intent.scope === "sender"
          ? source?.sender || t("此发件人", "This sender")
          : intent.scope === "domain"
            ? t("精确域名", "Exact domain")
            : t("此邮件", "This message")
      }}</b
    >
    <small v-if="!intent.block">{{
      t(
        "自动加载可能向来源透露 IP 和阅读时间。仅对普通图片生效。",
        "Loading images may reveal your IP address and reading time. Ordinary images only.",
      )
    }}</small>
    <div class="bar wrap">
      <SegmentGroup
        class="bar wrap rule-scope"
        :aria-label="t('授权范围', 'Account scope')"
        v-if="intent.scope !== 'message'"
      >
        <button
          v-for="(title, i) in [onlyAccount(mail.owner), globalAccountsLabel()]"
          :title="title"
          :aria-pressed="all === !!i"
          :disabled="pending"
          :class="{ active: all === !!i }"
          @click="all = !!i"
        >
          <span class="ellipsis">{{ title }}</span>
        </button></SegmentGroup
      >
      <span class="grow" />
      <button :disabled="pending" @click="cancel">
        <X />{{ t("取消", "Cancel") }}
      </button>
      <button class="primary" :disabled="pending" @click="save()">
        <Save />{{
          editing ? t("更新规则", "Update rule") : t("保存规则", "Save rule")
        }}
      </button>
    </div>
  </div>
</template>
<style scoped>
.rule-row {
  flex: 1 0 100%;
  min-width: 0;
  overflow-wrap: anywhere;
}
.rule-intent {
  border-top: 1px solid var(--line);
  padding: 10px 0 2px;
  gap: 6px;
}
.rule-intent > small {
  line-height: 1.55;
  color: var(--sub);
}
.rule-intent:focus-visible {
  outline: none;
  box-shadow: inset 0 2px var(--accent);
}
.rule-row.bar {
  border-top: 1px solid var(--edge);
  padding-top: 6px;
}
.rule-row.bar button,
.rule-intent button {
  min-height: 30px;
  font-size: var(--caption);
}
.rule-row.bar small {
  min-width: 105px;
  color: var(--sub);
}
.rule-scope,
.rule-scope button {
  min-width: 0;
  max-width: 100%;
}
.rule-scope {
  padding: 2px;
  gap: 2px;
  background: var(--page);
  border: 1px solid var(--edge);
  border-radius: var(--radius-control);
}
</style>
