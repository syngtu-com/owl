<script setup lang="ts">
// 只回传已过滤的链接索引，禁止使用邮件原文中的地址直接跳转。@author Andersen
import {
  BookOpen,
  ChevronDown,
  ZoomIn,
  ZoomOut,
  RotateCcw,
  Check,
  ExternalLink,
} from "lucide-vue-next";
import {
  readingSize,
  save,
  translationFirst,
  warn,
  type Reading,
  msg,
} from "../../bridge";
import ActionMenu from "../../shared/ui/ActionMenu.vue";
defineProps<{ mail: Pick<Reading, "html" | "links">; blocked: boolean }>();
const plain = defineModel<boolean>("plain", { required: true });
const emit = defineEmits<{ open: [index: number] }>();
// 所有邮箱共用，切换顺序不改动已保存的译文或原信。
function setOrder(first: boolean) {
  if (first !== translationFirst.value)
    save("translationFirst", first).catch(warn);
}
</script>
<template>
  <div class="bar wrap reading-options">
    <ActionMenu :label="msg('ui.mail.readingOptions')">
      <template #trigger="{ show, open }"
        ><button
          aria-haspopup="menu"
          :title="
            (plain || blocked || !mail.html
              ? msg('ui.mail.plainText')
              : msg('ui.mail.originalLayout')) +
            ' · ' +
            readingSize +
            '%'
          "
          :aria-expanded="open"
          @click="show"
          @keydown.up.down.prevent="show"
        >
          <BookOpen /><span>{{ msg("ui.mail.readingOptions") }}</span
          ><span class="reading-size" v-if="readingSize !== 100"
            >{{ readingSize }}%</span
          ><ChevronDown /></button
      ></template>
      <button
        role="menuitem"
        v-if="!blocked && mail.html"
        @click="plain = false"
      >
        <span class="grow">{{ msg("ui.mail.originalLayout") }}</span><Check
          v-if="!plain"
        />
      </button>
      <button
        role="menuitem"
        :disabled="blocked || !mail.html"
        @click="plain = true"
      >
        <span class="grow">{{ msg("ui.mail.plainText") }}</span><Check
          v-if="plain || blocked || !mail.html"
        />
      </button>
      <hr />
      <div role="group" :aria-label="msg('ui.mail.bilingualOrder')">
        <small class="order-heading" aria-hidden="true">{{
          msg("ui.mail.bilingualOrder")
        }}</small>
        <button
          v-for="first in [false, true]"
          :key="String(first)"
          role="menuitemradio"
          :aria-checked="translationFirst === first"
          @click="setOrder(first)"
        >
          <span class="grow">{{
            first
              ? msg("ui.mail.translationFirst")
              : msg("ui.mail.originalFirst")
          }}</span>
          <Check v-if="translationFirst === first" aria-hidden="true" />
        </button>
      </div>
      <hr />
      <button
        role="menuitem"
        :disabled="readingSize >= 180"
        @click="readingSize += 10"
      >
        <ZoomIn />{{ msg("ui.mail.zoomIn2") }}
      </button>
      <button
        role="menuitem"
        :disabled="readingSize <= 70"
        @click="readingSize -= 10"
      >
        <ZoomOut />{{ msg("ui.mail.zoomOut2") }}
      </button>
      <button
        role="menuitem"
        :disabled="readingSize === 100"
        @click="readingSize = 100"
      >
        <RotateCcw />{{ msg("ui.mail.resetSize") }} · {{ readingSize }}%
      </button>
    </ActionMenu>
    <details v-if="!blocked && mail.links.length" class="relative reader-links">
      <summary>
        <ExternalLink /> {{ msg("ui.mail.links") }} · {{ mail.links.length }}
      </summary>
      <section class="popover links">
        <div v-for="(l, i) in mail.links" :key="l.id" class="link-row">
          <div class="bar wrap">
            <b class="grow"
              >{{ i + 1 }} ·
              <bdi dir="ltr">{{
                l.label || l.host || msg("ui.mail.link")
              }}</bdi></b
            >
            <span v-if="l.blocked" class="danger">{{
              msg("ui.mail.reviewOnly")
            }}</span>
            <button v-else @click="emit('open', l.id)">
              <ExternalLink />{{
                l.label
                  ? msg("ui.mail.verifyOriginalLink")
                  : msg("ui.mail.openInBrowser")
              }}
            </button>
          </div>
          <small v-if="l.address" dir="ltr">{{ l.address }}</small>
        </div>
      </section>
    </details>
  </div>
</template>
<style scoped>
.order-heading {
  display: block;
  padding: 3px 8px;
  color: var(--sub);
  font-size: var(--caption);
}
.reader-links .links {
  width: min(416px, 95vw);
}
.reading-size {
  color: var(--accent);
  font-variant-numeric: tabular-nums;
}
.reader-links .link-row + .link-row {
  border-top: 1px solid var(--line);
}
.reader-links .link-row button {
  width: auto;
  padding: 3px 5px;
}
.reader-links .link-row small {
  display: block;
  word-break: break-all;
  user-select: text;
}

.reader-links .link-row b {
  min-width: 120px;
  overflow-wrap: anywhere;
}
.reader-links .link-row small {
  line-height: 1.5;
  font-size: 12px;
  color: var(--sub);
}
.reading-options {
  gap: 6px;
  color: var(--sub);
}
.reading-options > button,
.reading-options > details > summary {
  min-height: 32px;
  padding: 4px 7px;
  gap: 4px;
  font-size: var(--caption);
}
.reading-options > button:hover,
.reading-options > button[aria-expanded="true"],
.reading-options > details[open] > summary {
  background: var(--hover);
  color: var(--text);
}
.reading-options > details > summary::before {
  display: none;
}
.reading-options .reader-links .link-row {
  padding: 9px;
}
.reading-options .reader-links .link-row button {
  color: var(--accent);
}
</style>
