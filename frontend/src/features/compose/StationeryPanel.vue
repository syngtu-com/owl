<script setup lang="ts">
// 签名和模板选择面板，内容读写及插入由当前草稿统一执行。@author Andersen
import { confirmEnter } from "../../shared/composables/keyboard";
import { computed } from "vue";
import { X, Trash2 } from "lucide-vue-next";
import { t, type Draft } from "../../bridge";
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
    t("会议邀请", "Meeting invitation"),
    t(
      "你好，\n\n邀请你参加本次会议。\n会议时间：\n会议地点：\n讨论事项：\n\n请确认是否方便参加，谢谢。",
      "Hello,\n\nTime:\nLocation:\nAgenda:\n\nPlease confirm your availability.",
    ),
  ],
  [
    t("进度更新", "Progress update"),
    t(
      "你好，\n\n本周进展\n\n待确认事项\n\n下一步计划\n",
      "Hello,\n\nProgress\n\nOpen questions\n\nNext steps",
    ),
  ],
  [
    t("邮件跟进", "Follow-up"),
    t(
      "你好，\n\n想跟进一下上次邮件中提到的事项。如有更新，烦请告知。\n\n谢谢！",
      "Hello,\n\nAny updates on my previous email?\n\nThank you!",
    ),
  ],
]);
</script>
<template>
  <div class="panel stack stationery">
    <div class="bar">
      <span class="grow ellipsis">{{
        signature
          ? (email ?? "") + t(" 的签名 · 插入到正文末尾", " · Append signature")
          : t(
              "本机模板 · 在光标处插入，仅填入空白主题",
              "Local templates · Insert at cursor and fill an empty subject",
            )
      }}</span>
      <button
        :disabled="busy"
        :title="t('关闭面板', 'Close panel')"
        @click="emit('close')"
      >
        <X />
      </button>
    </div>
    <div class="bar wrap" v-if="!signature">
      <small>{{ t("内置", "Built-in") }}</small>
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
      t(
        "先在正文中写好签名，选中后打开此面板保存。可以包含字体、链接和图片。",
        "Select a signature in the editor to save it, including styles, links and pictures.",
      )
    }}</small>
    <div class="stationery-items" v-if="library.length">
      <div class="bar" v-for="v in library" :key="v.id">
        <span class="grow ellipsis" :title="v.name">{{ v.name }}</span><button
          :disabled="busy"
          @click="emit('action', 'load', v.id)"
        >
          {{ t("插入", "Insert") }}
        </button>
        <button
          :disabled="busy"
          :title="t('删除', 'Remove') + ' ' + v.name"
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
            ? t('签名名称', 'Signature name')
            : t('模板名称', 'Template name')
        "
        :disabled="busy"
        v-model="name"
        @keydown.enter="
          confirmEnter($event) && name.trim() && emit('action', 'save')
        "
        :placeholder="
          signature
            ? t('签名名称', 'Signature name')
            : t('模板名称', 'Template name')
        "
      /><button
        class="primary"
        :title="
          !selection
            ? t('保存当前正文', 'Save body')
            : t('保存选中内容', 'Save selection')
        "
        :disabled="busy || !name.trim()"
        @click="emit('action', 'save')"
      >
        {{
          signature
            ? t("保存签名", "Save signature")
            : t("保存模板", "Save template")
        }}
      </button>
    </div>
  </div>
</template>
