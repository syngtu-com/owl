<script setup lang="ts">
// 只显示按域权限与当前邮件的加载状态，解码数据仍由阅读器持有。@author Andersen
import {
  ChevronDown,
  ChevronUp,
  EyeOff,
  ShieldBan,
  CircleCheck,
  RotateCcw,
  Image as Picture,
} from "lucide-vue-next";
import { type ImageSource, type Key, msg } from "../../bridge";
import ImageRules from "./ImageRules.vue";
const props = defineProps<{
  row: Key;
  sources: ImageSource[];
  loadedHosts: Record<string, string[]>;
  failed: ReadonlyMap<string, string>;
  loading: boolean;
}>();
const expanded = defineModel<boolean>("expanded", { required: true });
const emit = defineEmits<{
  hide: [domain: string];
  load: [domain: string];
  changed: [];
}>();
// 宿主按正文中可见的槽位计数，同一图片在多个位置出现时也要逐一核对。
function partial(src: ImageSource) {
  const count = props.loadedHosts[src.host]?.length ?? 0;
  return count > 0 && count < src.count;
}
function status(src: ImageSource) {
  if (src.locked) return msg("ui.mail.blockedByPolicy");
  if (src.blocked) return msg("ui.mail.blocked");
  if (partial(src)) {
    const count = props.loadedHosts[src.host].length;
    return [
      msg("ui.mail.partialImages", { loaded: count, total: src.count }),
      props.failed.get(src.host),
    ]
      .filter(Boolean)
      .join(" · ");
  }
  if (props.loadedHosts[src.host]) return msg("ui.mail.loaded");
  if (props.failed.has(src.host))
    return [msg("ui.mail.loadingFailed"), props.failed.get(src.host)]
      .filter(Boolean)
      .join(" · ");
  if (src.approved) return msg("ui.mail.allowed");
  return msg("ui.mail.loadingMayRevealYourIpAddressAnd");
}
</script>
<template>
  <div
    class="stack remote-images"
    role="group"
    :aria-label="msg('ui.common.remoteImages')"
  >
    <div v-if="sources.length > 1" class="bar wrap source-row">
      <Picture /><small class="grow"
        >{{ msg("ui.common.remoteImages") }} · {{ sources.length }}
        {{ msg("ui.mail.sources") }}</small
      >
      <button
        class="outline"
        :aria-expanded="expanded"
        data-sources
        @click="expanded = !expanded"
      >
        {{
          expanded
            ? msg("ui.common.collapse")
            : msg("ui.mail.managePermissions")
        }}<ChevronUp v-if="expanded" /><ChevronDown v-else />
      </button>
    </div>
    <template v-if="sources.length === 1 || expanded">
      <div
        class="bar wrap source-row"
        v-for="src in sources"
        :key="src.host"
        :data-source="src.host"
      >
        <ShieldBan class="source-blocked" v-if="src.locked || src.blocked" />
        <CircleCheck
          class="source-trusted"
          v-else-if="
            !partial(src) &&
            (loadedHosts[src.host] || (src.approved && !failed.has(src.host)))
          "
        />
        <Picture v-else />
        <div class="grow">
          <b
            >{{ sources.length === 1 ? msg("ui.mail.remoteImages") : ""
            }}<bdi dir="ltr">{{ src.host }}</bdi></b
          >
          <small role="status">{{ status(src) }}</small>
        </div>
        <button v-if="loadedHosts[src.host]" @click="emit('hide', src.host)">
          <EyeOff />{{ msg("ui.mail.hideImages") }}
        </button>
        <button
          v-if="!loadedHosts[src.host] || partial(src)"
          class="primary"
          :disabled="loading || src.locked || src.blocked"
          @click="emit('load', src.host)"
        >
          <RotateCcw v-if="partial(src) || failed.has(src.host)" />
          {{
            partial(src) || failed.has(src.host)
              ? msg("ui.common.retry")
              : msg("ui.mail.loadImages")
          }}
        </button>
        <ImageRules
          :mail="row"
          :host="src.host"
          :source="src"
          @changed="emit('changed')"
        /></div
    ></template>
  </div>
</template>
<style scoped>
.remote-images {
  /* 多来源共用一张卡片和内缩分隔线，避免每个来源重复画边和占用正文空间。 */
  gap: 0;
  padding-inline: var(--space-md);
  background: var(--list);
  border: 1px solid var(--edge);
  border-radius: var(--radius-panel);
}
.remote-images .source-row {
  flex-shrink: 0;
  padding-block: var(--space-sm);
  gap: var(--space-sm);
  font-size: var(--caption);
}
.remote-images .source-row + .source-row {
  border-top: 1px solid var(--edge);
}
.remote-images .grow {
  flex: 1 1 140px;
  min-width: min(140px, 100%);
  overflow-wrap: anywhere;
}
.remote-images small {
  display: block;
}
.remote-images button {
  min-height: 30px;
}

.remote-images .source-row > svg {
  flex: none;
  color: var(--sub);
}
.remote-images .source-row > .grow {
  line-height: 1.5;
}
.remote-images .source-row > .grow b {
  font-size: 13px;
}
.remote-images .source-row > .grow small {
  font-size: 12px;
  color: var(--sub);
}
.remote-images .source-row > svg.source-blocked {
  color: var(--error);
}
.remote-images .source-row > svg.source-trusted {
  color: var(--accent);
}
.remote-images .source-row > small.grow {
  flex-basis: 90px;
  min-width: min(90px, 100%);
  color: var(--text);
  font-size: var(--body-size);
  font-weight: 550;
}
.remote-images button[aria-expanded="true"] {
  background: var(--selected);
  color: var(--accent);
}
</style>
