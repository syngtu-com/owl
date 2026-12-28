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
import { t, type ImageSource, type Key } from "../../bridge";
import ImageRules from "./ImageRules.vue";
defineProps<{
  row: Key;
  sources: ImageSource[];
  loadedHosts: Record<string, string[]>;
  failed: ReadonlySet<string>;
  loading: boolean;
}>();
const expanded = defineModel<boolean>("expanded", { required: true });
const emit = defineEmits<{
  hide: [domain: string];
  load: [domain: string];
  changed: [];
}>();
</script>
<template>
  <div
    class="stack remote-images"
    role="group"
    :aria-label="t('远程图片', 'Remote images')"
  >
    <div v-if="sources.length > 1" class="bar wrap source-row">
      <Picture /><small class="grow"
        >{{ t("远程图片", "Remote images") }} · {{ sources.length }}
        {{ t("个来源", "sources") }}</small
      >
      <button
        class="outline"
        :aria-expanded="expanded"
        data-sources
        @click="expanded = !expanded"
      >
        {{
          expanded
            ? t("收起", "Collapse")
            : t("管理权限", "Manage permissions")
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
            loadedHosts[src.host] || (src.approved && !failed.has(src.host))
          "
        />
        <Picture v-else />
        <div class="grow">
          <b
            >{{
              sources.length === 1 ? t("远程图片 · ", "Remote images · ") : ""
            }}<bdi dir="ltr">{{ src.host }}</bdi></b
          >
          <small>{{
            src.locked
              ? t("组织策略禁止加载", "Blocked by policy")
              : src.blocked
                ? t("已阻止", "Blocked")
                : loadedHosts[src.host]
                  ? t("已加载", "Loaded")
                  : failed.has(src.host)
                    ? t("加载失败", "Loading failed")
                    : src.approved
                      ? t("已允许", "Allowed")
                      : t(
                          "仅本次加载，可能向图片来源透露 IP 和阅读时间。",
                          "Loading may reveal your IP address and reading time.",
                        )
          }}</small>
        </div>
        <button v-if="loadedHosts[src.host]" @click="emit('hide', src.host)">
          <EyeOff />{{ t("隐藏图片", "Hide images") }}
        </button>
        <button
          v-else
          class="primary"
          :disabled="loading || src.locked || src.blocked"
          @click="emit('load', src.host)"
        >
          <RotateCcw v-if="failed.has(src.host)" />
          {{
            failed.has(src.host)
              ? t("重试", "Retry")
              : t("加载图片", "Load images")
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
