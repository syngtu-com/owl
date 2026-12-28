<script setup lang="ts">
// 保留 select 作为表单值与读屏入口，键盘浏览不写回偏好，确认时才派发变更。@author Andersen
import { composingKey } from "../composables/keyboard";
import { onMounted, onBeforeUnmount, ref, shallowRef, nextTick } from "vue";
import { Check } from "lucide-vue-next";
import MailBadge from "../icons/MailBadge.vue";
import { initial } from "../../bridge";
import ProviderMark from "../icons/ProviderMark.vue";
import { menuPageSize, placeMenu, revealMenuItem } from "./menuScroll";
const attributes = ["aria-expanded", "aria-controls", "aria-activedescendant"];
let previous: (string | null)[] = [];
const target = shallowRef<HTMLSelectElement>(),
  panel = ref<HTMLElement>(),
  active = ref(-1);
const choices = shallowRef<HTMLOptionElement[]>([]);
// 以弹层定位时的视口坐标识别焦点滚动产生的迟到事件。
let origin: DOMRect | undefined;
// 仅在本次展开的主指针尚未松开时响应取消，不干扰键盘或后续触摸滚动。
let openingPointer: number | undefined;
let observer: MutationObserver | undefined,
  buffer = "",
  last = 0;
function close() {
  const el = target.value;
  if (!el) return;
  observer?.disconnect();
  origin = openingPointer = undefined;
  attributes.forEach((name, i) => {
    const original = previous[i];
    if (original === null) el.removeAttribute(name);
    else el.setAttribute(name, original);
  });
  previous = [];
  target.value = undefined;
  choices.value = [];
  active.value = -1;
  buffer = "";
}
function enabled(o: HTMLOptionElement) {
  return (
    !o.matches(":disabled") &&
    !o.hidden &&
    !o.closest("optgroup[disabled], optgroup[hidden]")
  );
}
function move(i: number, scroll = true) {
  active.value = i;
  if (i < 0) {
    target.value?.removeAttribute("aria-activedescendant");
    return;
  }
  target.value?.setAttribute("aria-activedescendant", "owl-choice-" + i);
  if (scroll)
    nextTick(() =>
      revealMenuItem(
        panel.value,
        panel.value?.querySelector<HTMLElement>("#owl-choice-" + i),
      ),
    );
}
function change(i: number) {
  const el = target.value,
    opt = choices.value[i];
  if (!el || !opt || !enabled(opt)) return;
  close();
  if (
    !el.isConnected ||
    el.matches(":disabled") ||
    el.options[i] !== opt ||
    el.selectedIndex === i
  )
    return;
  el.selectedIndex = i;
  el.dispatchEvent(new Event("input", { bubbles: true }));
  el.dispatchEvent(new Event("change", { bubbles: true }));
}
function outside(e: Event) {
  if (e.target !== target.value && !panel.value?.contains(e.target as Node))
    close();
}
// 菜单内、相邻栏或展开前就已完成的滚动均不应取消这次选择。
function scroll(event: Event) {
  const el = target.value;
  if (!el || !origin || panel.value?.contains(event.target as Node)) return;
  const rect = el.getBoundingClientRect();
  if (!el.isConnected || rect.top !== origin.top || rect.left !== origin.left)
    close();
}
function open(el: HTMLSelectElement) {
  close();
  document.dispatchEvent(new CustomEvent("owl-menu-opening", { detail: el }));
  el.focus({ preventScroll: true });
  previous = attributes.map((name) => el.getAttribute(name));
  target.value = el;
  choices.value = Array.from(el.options);
  el.setAttribute("aria-expanded", "true");
  el.setAttribute("aria-controls", "owl-choices");
  // 占位选项可能被禁用，活动项只能指向真实可操作的选项。
  const selected = choices.value.findIndex((o) => o.selected && enabled(o));
  move(selected < 0 ? choices.value.findIndex(enabled) : selected, false);
  observer = new MutationObserver((records) => {
    if (target.value !== el) return;
    // 动态切换邮箱、模型或权限时，不允许按旧序号提交变更。
    if (
      records.some((record) => {
        if (!el.contains(record.target)) return false;
        // Vue 刷新表单时会把未改变的 option.value 再写一遍。保留此时已展开的选择器。
        if (
          record.type === "attributes" &&
          record.attributeName === "value" &&
          record.target instanceof HTMLOptionElement
        )
          return record.target.getAttribute("value") !== record.oldValue;
        return true;
      }) ||
      !el.isConnected ||
      el.matches(":disabled") ||
      el.getClientRects().length === 0
    )
      close();
  });
  observer.observe(document.body, { childList: true, subtree: true });
  observer.observe(el, {
    attributes: true,
    attributeOldValue: true,
    subtree: true,
    characterData: true,
    attributeFilter: ["disabled", "hidden", "selected", "label", "value"],
  });
  nextTick(() => {
    const menu = panel.value;
    if (!menu || target.value !== el) return;
    origin = el.getBoundingClientRect();
    placeMenu(menu, origin, 325);
    const item = menu.querySelector<HTMLElement>(".current");
    if (item) menu.scrollTop = item.offsetTop - menu.clientHeight / 2;
  });
}
function single(e: Event) {
  const el = e.target;
  return el instanceof HTMLSelectElement &&
    !el.multiple &&
    el.size <= 1 &&
    !el.matches(":disabled")
    ? el
    : null;
}
function pointer(e: MouseEvent) {
  const el = single(e);
  if (e instanceof PointerEvent && e.type === "pointerdown" && !e.isPrimary)
    return;
  if (!el || e.button !== 0) {
    if (e.type === "pointerdown") outside(e);
    return;
  }
  e.preventDefault();
  if (e.type === "pointerdown" || (e.type === "click" && e.detail === 0)) {
    if (target.value === el) close();
    else {
      open(el);
      if (e.type === "pointerdown" && e instanceof PointerEvent)
        openingPointer = e.pointerId;
    }
  }
}
// 系统接管拖动手势时收起刚展开的选项，不写回表单。
function endPointer(e: PointerEvent) {
  if (openingPointer !== e.pointerId) return;
  openingPointer = undefined;
  if (e.type === "pointercancel") close();
}
function keyboard(e: KeyboardEvent) {
  const el = single(e);
  // 保留系统与输入法的快捷键，尤其 Windows 的 Alt+F4。
  if (!el || composingKey(e) || e.ctrlKey || e.metaKey || e.defaultPrevented)
    return;
  if (e.altKey && e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  if (target.value === el && e.altKey && e.key === "ArrowUp") {
    e.preventDefault();
    e.stopImmediatePropagation();
    close();
    return;
  }

  const k = e.key;
  if (k === "Tab") {
    close();
    return;
  }
  if (k === "Escape" && el !== target.value) return;
  if (
    ![
      "Enter",
      " ",
      "Escape",
      "ArrowUp",
      "ArrowDown",
      "Home",
      "End",
      "PageUp",
      "PageDown",
      "F4",
    ].includes(k) &&
    k.length !== 1
  )
    return;
  e.preventDefault();
  e.stopImmediatePropagation();
  if (e.repeat && ["Enter", " ", "F4"].includes(k)) return;
  if (el !== target.value) {
    open(el);
    if (["Enter", " ", "ArrowUp", "ArrowDown", "F4"].includes(k)) return;
  }
  if (k === "Escape" || k === "F4") return close();
  if (k === "Enter" || k === " ") return change(active.value);
  const ids = choices.value
    .map((_, i) => i)
    .filter((i) => enabled(choices.value[i]));
  if (!ids.length) return;
  const pos = ids.indexOf(active.value);
  if (k.length === 1) {
    const now = Date.now();
    const letter = k.toLowerCase();
    // 连续按同一首字母轮换同名开头的选项，多字母则逐步收窄。
    const cycle = now - last < 700 && buffer === letter;
    buffer = (now - last < 700 && !cycle ? buffer : "") + letter;
    last = now;
    const order = cycle
      ? [...ids.slice(pos + 1), ...ids.slice(0, pos + 1)]
      : ids;
    const match = order.find((i) =>
      choices.value[i].label.trimStart().toLowerCase().startsWith(buffer),
    );
    if (match !== undefined) move(match);
  } else {
    const size =
      k === "PageUp" || k === "PageDown"
        ? menuPageSize(
            panel.value,
            panel.value?.querySelector<HTMLElement>(".current"),
          )
        : 1;
    move(
      ids[
        k === "Home"
          ? 0
          : k === "End"
            ? ids.length - 1
            : Math.max(
                0,
                Math.min(
                  ids.length - 1,
                  pos +
                    ({
                      ArrowUp: -1,
                      ArrowDown: 1,
                      PageUp: -size,
                      PageDown: size,
                    }[k] ?? 0),
                ),
              )
      ],
    );
  }
}
const events = ["pointerdown", "mousedown", "click"] as const;
onMounted(() => {
  for (const name of events) document.addEventListener(name, pointer, true);
  document.addEventListener("pointerup", endPointer, true);
  document.addEventListener("pointercancel", endPointer, true);
  document.addEventListener("keydown", keyboard, true);
  document.addEventListener("focusin", outside, true);
  document.addEventListener("scroll", scroll, true);
  window.addEventListener("blur", close);
  window.addEventListener("resize", close);
});
onBeforeUnmount(() => {
  close();
  for (const name of events) document.removeEventListener(name, pointer, true);
  document.removeEventListener("pointerup", endPointer, true);
  document.removeEventListener("pointercancel", endPointer, true);
  document.removeEventListener("keydown", keyboard, true);
  document.removeEventListener("focusin", outside, true);
  document.removeEventListener("scroll", scroll, true);
  window.removeEventListener("blur", close);
  window.removeEventListener("resize", close);
});
</script>
<template>
  <Teleport v-if="target" :to="target.closest('dialog') || 'main'">
    <div
      id="owl-choices"
      ref="panel"
      class="context choice-layer"
      role="listbox"
      :class="{
        providers: target.hasAttribute('data-providers'),
        models: target.hasAttribute('data-assistant-model'),
      }"
      :aria-label="
        target.getAttribute('aria-label') ||
        target.labels?.[0]?.firstChild?.textContent ||
        undefined
      "
      @pointerdown.prevent
      @mousedown.prevent
      @click.stop
      @contextmenu.prevent.stop
    >
      <template v-for="(o, i) in choices" :key="i">
        <small
          v-if="
            !o.closest('optgroup[hidden]') &&
            o.parentElement?.tagName === 'OPTGROUP' &&
            o.parentElement !== choices[i - 1]?.parentElement
          "
          >{{ o.parentElement.getAttribute("label") }}</small
        >
        <div
          v-if="!o.hidden && !o.closest('optgroup[hidden]')"
          :id="'owl-choice-' + i"
          role="option"
          :aria-disabled="!enabled(o)"
          :aria-selected="o.selected"
          :data-level="o.dataset.level"
          :class="{ current: i === active }"
          @pointermove="enabled(o) && move(i, false)"
          @click="change(i)"
        >
          <ProviderMark
            v-if="o.dataset.providerIcon"
            :provider="o.dataset.providerIcon"
          /><MailBadge
            v-else-if="o.dataset.mailbox"
            :account="
              initial?.accounts.find((a) => a.key === o.dataset.mailbox)
            "
            :size="16"
          />
          <MailBadge
            v-else-if="o.dataset.service"
            :account="{ email: '', provider: o.dataset.service }"
            :size="16"
          />
          <MailBadge
            v-else-if="o.dataset.glyph"
            :account="{
              email: o.dataset.initial || '',
              provider: 'custom',
              icon: { glyph: o.dataset.glyph, tone: o.dataset.tone || 'gray' },
            }"
            :size="16"
          />
          <span
            v-else-if="o.dataset.q"
            :data-q="o.dataset.q"
            class="priority"
          />
          <span class="grow">{{ o.label }}</span><Check
            v-if="o.selected"
          /></div
      ></template></div
  ></Teleport>
</template>
<style>
.context.choice-layer {
  width: max-content;
  min-width: min(168px, 90vw);
  max-width: min(420px, 95vw);
  max-height: 325px;
  overflow: auto;
  overscroll-behavior: contain;
  border: 1px solid var(--line);
  background: var(--page);
  color: var(--pageInk);
  z-index: 100;
  padding: var(--space-xs);
  user-select: none;
  scroll-padding-block: 4px;
}
.context.choice-layer.models {
  width: min(260px, 95vw);
}
.models [role="option"]:last-child:not(:only-child) {
  border-top: 1px solid var(--line);
  margin-top: 3px;
}
.context.choice-layer.providers {
  width: min(217px, 95vw);
}
.choice-layer [role="option"] {
  display: flex;
  align-items: center;
  min-height: 28px;
  margin-bottom: 1px;
  gap: 7px;
  padding: 4px 8px;
  border-radius: 7px;
  font-size: 13px;
  line-height: 17px;
  overflow-wrap: anywhere;
}
.choice-layer [role="option"] > .grow {
  min-width: 0;
}
.choice-layer .current {
  background: var(--selected);
}
.choice-layer [aria-disabled="true"] {
  opacity: 0.5;
}
.choice-layer svg:last-child {
  width: 12px;
  height: 12px;
}
.choice-layer .provider-mark,
.choice-layer svg:first-child {
  width: 16px;
  height: 16px;
}
.choice-layer small {
  display: block;
  color: var(--sub);
}
main select:not([multiple]):not([size]) {
  appearance: none;
  background-image:
    linear-gradient(
      45deg,
      transparent 43%,
      currentColor 44%,
      currentColor 58%,
      transparent 59%
    ),
    linear-gradient(
      -45deg,
      transparent 43%,
      currentColor 44%,
      currentColor 58%,
      transparent 59%
    );
  background-position:
    right 13px center,
    right 9px center;
  background-size: 5px 5px;
  background-repeat: no-repeat;
  padding-right: 26px;
  text-overflow: ellipsis;
}
main select[aria-expanded="true"]:not([multiple]) {
  background-color: var(--hover);
  outline: none;
  color: var(--pageInk);
  border-color: var(--outline);
}
main .model-provider select[data-providers] {
  background-color: color-mix(
    in srgb,
    var(--active, var(--field)) 78%,
    var(--field)
  );
  color: var(--pageInk);
}
main .model-provider select[data-providers][aria-expanded="true"] {
  background-color: color-mix(
    in srgb,
    var(--active, var(--field)) 56%,
    var(--outline)
  );
}
</style>
