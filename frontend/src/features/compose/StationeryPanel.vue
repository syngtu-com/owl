<script setup lang="ts">
// 签名和模板选择面板，内容读写及插入由当前草稿统一执行。@author Andersen
import { confirmEnter } from "../../shared/composables/keyboard";
import { computed } from "vue";
import { X, Trash2 } from "lucide-vue-next";
import { type Draft, msg } from "../../bridge";
defineProps<{
  email?: string;
  selection: boolean;
  library: { name: string; id: number }[];
  signature: boolean;
  busy: boolean;
}>();
const name = defineModel<string>("name", { required: true });
const emit = defineEmits<{
  close: [];
  insert: [preset: Pick<Draft, "subject" | "body">];
  action: [verb: "save" | "load" | "remove", id?: number];
}>();
const presets = computed(() => [
  [
    msg("ui.compose.meetingInvitation"),
    msg("ui.compose.helloTimeLocationAgendaPleaseConfirmYour"),
  ],
  [
    msg("ui.compose.progressUpdate"),
    msg("ui.compose.helloProgressOpenQuestionsNextSteps"),
  ],
  [
    msg("ui.compose.followUp"),
    msg("ui.compose.helloAnyUpdatesOnMyPreviousEmail"),
  ],
]);
</script>
<template>
  <div class="panel stack stationery">
    <div class="bar">
      <span class="grow ellipsis">{{
        signature
          ? (email ?? "") + msg("ui.compose.appendSignature")
          : msg("ui.compose.localTemplatesInsertAtCursorAndFill")
      }}</span>
      <button
        :disabled="busy"
        :title="msg('ui.compose.closePanel')"
        @click="emit('close')"
      >
        <X />
      </button>
    </div>
    <div class="bar wrap" v-if="!signature">
      <small>{{ msg("ui.compose.builtIn") }}</small>
      <button
        class="outline"
        v-for="[subject, body] in presets"
        :key="subject"
        :disabled="busy"
        @click="emit('insert', { subject, body })"
      >
        {{ subject }}
      </button>
    </div>
    <small v-else-if="!library.length">{{
      msg("ui.compose.selectASignatureInTheEditorTo")
    }}</small>
    <div class="stationery-items" v-if="library.length">
      <div class="bar" v-for="v in library" :key="v.id">
        <span class="grow ellipsis" :title="v.name">{{ v.name }}</span><button
          :disabled="busy"
          @click="emit('action', 'load', v.id)"
        >
          {{ msg("ui.compose.insert") }}
        </button>
        <button
          :disabled="busy"
          :title="msg('ui.compose.remove') + ' ' + v.name"
          @click="emit('action', 'remove', v.id)"
        >
          <Trash2 />
        </button>
      </div>
    </div>
    <div class="bar">
      <input
        class="grow"
        maxlength="80"
        :aria-label="
          signature
            ? msg('ui.compose.signatureName')
            : msg('ui.compose.templateName')
        "
        :disabled="busy"
        v-model="name"
        @keydown.enter="
          confirmEnter($event) && name.trim() && emit('action', 'save')
        "
        :placeholder="
          signature
            ? msg('ui.compose.signatureName')
            : msg('ui.compose.templateName')
        "
      /><button
        class="primary"
        :title="
          !selection
            ? msg('ui.compose.saveBody')
            : msg('ui.compose.saveSelection')
        "
        :disabled="busy || !name.trim()"
        @click="emit('action', 'save')"
      >
        {{
          signature
            ? msg("ui.compose.saveSignature")
            : msg("ui.compose.saveTemplate")
        }}
      </button>
    </div>
  </div>
</template>
