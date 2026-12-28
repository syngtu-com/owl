<script setup lang="ts">
// 静态说明不查询邮箱、不启动沙箱，不把空闲状态误报成故障。@author Andersen
import { computed, ref } from "vue";
import { Box, FileLock2, Timer, ShieldAlert } from "lucide-vue-next";
import DialogHeader from "../../shared/ui/DialogHeader.vue";
import { t } from "../../bridge";

const trigger = ref<HTMLButtonElement>();
const box = ref<HTMLDialogElement>();
const sections = computed(() => [
  {
    icon: FileLock2,
    title: t("隔离邮件和图片", "Isolated mail and images"),
    text: t(
      "Owl 在本机的受限进程中解析原信、提取附件、清洗 HTML 和转换图片。邮箱凭据留在主程序中。远程图片仍按你的授权加载。",
      "Restricted local processes parse messages, extract attachments, sanitize HTML and convert images. Account credentials stay in Owl. Remote images still require your permission.",
    ),
  },
  {
    icon: Timer,
    title: t("按需启动，空闲退出", "Starts on demand"),
    text: t(
      "连续收信或查看图片时，Owl 会短暂复用处理进程。空闲 5 秒后自动退出，下次需要时再启动。",
      "Owl briefly reuses workers while syncing mail or viewing images. Each exits after 5 seconds of inactivity and restarts when needed.",
    ),
  },
  {
    icon: ShieldAlert,
    title: t("启动失败时", "If startup fails"),
    text: t(
      "Owl 会暂停新的启动尝试，保留服务器上的原信。请稍后重新同步或加载图片。若仍失败，请查看活动记录。",
      "Owl pauses new launches and leaves originals on the server. Try syncing or loading the image again later. If the issue persists, check Activity.",
    ),
  },
]);
</script>
<template>
  <button
    ref="trigger"
    type="button"
    aria-haspopup="dialog"
    @click="box?.showModal()"
  >
    <Box aria-hidden="true" />{{ t("沙箱说明", "Sandbox") }}
  </button>
  <dialog
    ref="box"
    @close="trigger?.focus({ preventScroll: true })"
    aria-labelledby="sandbox-title"
    @keydown.esc.stop.prevent="box?.close()"
  >
    <DialogHeader
      title-id="sandbox-title"
      :icon="Box"
      focus-close
      @close="box?.close()"
    >
      {{ t("邮件沙箱", "Mail sandbox") }}
    </DialogHeader>
    <div
      class="scroll dialog-body"
      tabindex="0"
      aria-labelledby="sandbox-title"
      role="region"
    >
      <section v-for="item in sections" :key="item.title">
        <component :is="item.icon" aria-hidden="true" />
        <div>
          <strong>{{ item.title }}</strong>
          <p>{{ item.text }}</p>
        </div>
      </section>
      <p class="note">
        {{
          t(
            "关闭邮件安全检测不会关闭沙箱。使用其他应用打开附件时，Owl 的沙箱无法提供保护。",
            "The sandbox stays enabled even if mail checks are off. Attachments opened in other apps are outside Owl’s sandbox.",
          )
        }}
      </p>
    </div>
  </dialog>
</template>
<style scoped>
.dialog-body {
  user-select: text;
}
section:first-child {
  padding-top: var(--space-xs);
}
section {
  display: flex;
  align-items: flex-start;
  gap: var(--space-md);
  padding: var(--space-md) 2px;
}
section + section {
  border-top: 1px solid var(--line);
}
section svg {
  flex: none;
  margin-top: 2px;
  color: var(--accent);
}
p {
  margin: 4px 0 0;
  color: var(--sub);
  line-height: 1.55;
}
.note {
  background: var(--selected);
  border-radius: var(--radius-control);
  padding: var(--space-md);
  color: var(--text);
}
</style>
