<script setup lang="ts">
// 阅读与草稿复用附件卡片。点击交由父级处理，组件不能直接读取文件。@author Andersen
import {
  FileSpreadsheet,
  FileAudio,
  FileArchive,
  FileImage,
  FileVideo,
  File,
  FileText,
  Download,
  X,
  ShieldAlert,
} from "lucide-vue-next";
import { computed } from "vue";
import { size, msg } from "../../bridge";
const props = defineProps<{
  // 只展示文件名，长名称截断后可通过提示查看。
  name: string;
  // 宿主按字节数提供大小，空文件也显示。
  bytes: number;
  // 仅写信草稿提供移除操作。
  removable?: boolean;
  // 安全策略或文件类型禁止导出时仍显示名称和大小。
  blocked?: boolean;
}>();
// 扩展名只决定图标。是否可以导出由宿主校验，悬停和辅助阅读保留操作名。
const icon = computed(() => {
  const ext = /\.([a-z0-9]+)$/i.exec(props.name)?.[1].toLowerCase();
  switch (ext) {
    case "csv":
    case "tsv":
    case "xls":
    case "xlsx":
    case "ods":
      return FileSpreadsheet;
    case "png":
    case "webp":
    case "jpg":
    case "jpeg":
    case "gif":
    case "heic":
      return FileImage;
    case "zip":
    case "7z":
    case "tar":
    case "gz":
    case "rar":
      return FileArchive;
    case "mp3":
    case "wav":
    case "m4a":
    case "flac":
      return FileAudio;
    case "mp4":
    case "mov":
    case "mkv":
    case "webm":
      return FileVideo;
    case "pdf":
    case "doc":
    case "docx":
    case "txt":
    case "md":
    case "rtf":
      return FileText;
    default:
      return File;
  }
});
const action = computed(
  () =>
    (props.blocked
      ? msg("ui.mail.attachmentExportBlocked")
      : props.removable
        ? msg("ui.mail.removeAttachment")
        : msg("ui.mail.saveAttachment")) +
    " " +
    props.name,
);
</script>
<template>
  <button
    type="button"
    class="attachment-card"
    :disabled="blocked"
    :title="action"
    :aria-label="action + ' · ' + size(bytes)"
  >
    <component :is="icon" aria-hidden="true" />
    <span class="grow">
      <span class="ellipsis" dir="auto">{{ name }}</span>
      <small
        >{{ size(bytes)
        }}<span v-if="blocked" class="blocked-label">
          · {{ msg("ui.mail.exportBlocked") }}</span
        ></small
      >
    </span>
    <ShieldAlert v-if="blocked" /><X v-else-if="removable" /><Download v-else />
  </button>
</template>
<style scoped>
button.attachment-card {
  width: 215px;
  max-width: 100%;
  height: auto;
  padding: 10px;
  gap: 10px;
  background: var(--hover);
  border: 1px solid var(--edge);
  border-radius: var(--radius-control);
  text-align: left;
  font-size: 12.5px;
}
button.attachment-card:enabled:hover {
  background: var(--selected);
}
.attachment-card svg:first-child {
  width: 22px;
  height: 22px;
}
.attachment-card svg:last-child {
  color: var(--sub);
  width: 15px;
  height: 15px;
}
.attachment-card .ellipsis {
  display: block;
}
.attachment-card small {
  display: block;
  color: var(--dim);
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}
button.attachment-card:disabled:has(.blocked-label) svg:last-child,
.attachment-card .blocked-label {
  color: var(--error);
}
.attachment-card small {
  white-space: normal;
}
button.attachment-card:disabled {
  opacity: 1;
  background: var(--list);
  color: var(--sub);
}
button.attachment-card:focus-visible {
  border-color: var(--accent);
}
button.attachment-card:enabled:is(:hover, :focus-visible) svg:last-child {
  color: var(--accent);
}
</style>
