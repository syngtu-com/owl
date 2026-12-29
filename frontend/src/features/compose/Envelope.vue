<script setup lang="ts">
// 发信地址、抄送和主题。保存队列只由写信界面持有。@author Andersen
import { computed, ref, nextTick, onMounted } from "vue";
import {
  Pin,
  Plus,
  X,
  UserRound,
  AtSign,
  Copy,
  Heading,
} from "lucide-vue-next";
import { type Account, msg } from "../../bridge";
import MailBadge from "../../shared/icons/MailBadge.vue";

const props = defineProps<{
  sender?: Account;
  senders: Account[];
  busy: boolean;
  disabled: boolean;
}>();
const owner = defineModel<string | undefined>("owner", { required: true });
// 保持原有可见邮箱范围和手动选择语义，不把切换发件人当成更新偏好。
const preferred = defineModel<string>("preferred", { required: true });
const canPin = computed(
  () =>
    props.sender?.visible && props.senders.filter((a) => a.visible).length > 1,
);
const pinned = computed(() => !!owner.value && preferred.value === owner.value);
const pinHint = computed(() =>
  pinned.value
    ? msg("ui.compose.clearTheNewMessageDefaultForThis")
    : msg("ui.compose.useThisAddressForNewMessagesIn"),
);
const to = defineModel<string>("to", { required: true });
const cc = defineModel<string>("cc", { required: true });
const subject = defineModel<string>("subject", { required: true });
const showCc = ref(!!cc.value);
const ccField = ref<HTMLInputElement>();
const recipient = ref<HTMLInputElement>();
onMounted(() => {
  if (!to.value) recipient.value?.focus({ preventScroll: true });
});
function hideCc() {
  if (cc.value) return;
  showCc.value = false;
  recipient.value?.focus({ preventScroll: true });
}
</script>
<template>
  <fieldset
    class="envelope"
    :disabled="disabled"
    :aria-label="msg('ui.compose.messageDetails')"
  >
    <div>
      <label for="from"
        ><UserRound aria-hidden="true" />{{ msg("ui.compose.from") }}</label
      >
      <div class="bar sender">
        <MailBadge :account="sender" />
        <!-- 仅在原发件人仍然有效时省去单项菜单，绝不自动替换失效草稿的发件人。 -->
        <output
          v-if="sender && senders.length === 1"
          id="from"
          class="only-sender"
          dir="ltr"
          :title="sender.email"
          >{{ sender.email }}</output
        >
        <select
          v-else
          id="from"
          v-model="owner"
          :disabled="busy || !senders.length"
        >
          <option v-if="!sender" :value="owner" disabled>
            {{ msg("ui.compose.chooseASender") }}
          </option>
          <option
            v-for="a in senders"
            :key="a.key"
            :data-mailbox="a.key"
            :value="a.key"
          >
            {{ a.email }}
          </option>
        </select>
      </div>
      <button
        v-if="canPin && owner"
        type="button"
        class="pin-sender"
        :class="{ active: pinned }"
        :aria-pressed="pinned"
        :disabled="busy"
        :title="pinHint"
        :aria-label="pinHint"
        @click="preferred = pinned ? '' : owner"
      >
        <Pin aria-hidden="true" />{{
          pinned ? msg("ui.compose.clearDefault") : msg("ui.compose.setDefault")
        }}
      </button>
    </div>
    <div>
      <label for="to"
        ><AtSign aria-hidden="true" />{{ msg("ui.common.to") }}</label
      ><input
        ref="recipient"
        id="to"
        inputmode="email"
        spellcheck="false"
        autocapitalize="off"
        v-model="to"
        :placeholder="msg('ui.compose.separateAddressesWithCommas')"
        autocomplete="off"
      /><button
        v-if="!showCc"
        @click="
          showCc = true;
          nextTick(() => ccField?.focus());
        "
      >
        <Plus />{{ msg("ui.common.cc") }}
      </button>
    </div>
    <div v-if="showCc">
      <label for="cc"
        ><Copy aria-hidden="true" />{{ msg("ui.common.cc") }}</label
      ><input
        ref="ccField"
        id="cc"
        inputmode="email"
        spellcheck="false"
        autocapitalize="off"
        autocomplete="off"
        v-model="cc"
        :placeholder="msg('ui.compose.separateAddressesWithCommas')"
      /><button v-if="!cc" :title="msg('ui.compose.hideCc')" @click="hideCc()">
        <X />
      </button>
    </div>
    <div>
      <label for="subject"
        ><Heading aria-hidden="true" />{{ msg("ui.compose.subject") }}</label
      ><input
        id="subject"
        dir="auto"
        v-model="subject"
        :placeholder="msg('ui.compose.subject2')"
      />
    </div>
  </fieldset>
</template>
