<script setup lang="ts">
// 菜单挂在主题根节点，避开表格、滚动区与沙箱正文的裁剪。@author Andersen
import { composingKey } from "../composables/keyboard";
import { ref, nextTick, onBeforeUnmount } from "vue";
import { menuPageSize, placeMenu, revealMenuItem } from "./menuScroll";
const props = defineProps<{ label: string }>();
const emit = defineEmits<{ closed: [] }>();
const visible = ref(false),
  panel = ref<HTMLElement>(),
  host = ref<HTMLElement | string>("main");
let resize: ResizeObserver | undefined;
let anchor: HTMLElement | undefined;
let origin: DOMRect | undefined;
// 普通按钮按边缘定位，右键菜单以指针为锚点。
async function show(event: MouseEvent | KeyboardEvent, point = false) {
  if (visible.value && !point) {
    close();
    return;
  }
  anchor = event.currentTarget as HTMLElement;
  // 原生模态框之外的内容不可交互，菜单须留在对应的焦点范围内。
  host.value = anchor.closest<HTMLDialogElement>("dialog[open]") ?? "main";
  visible.value = true;
  const box = anchor.getBoundingClientRect();
  origin = box;
  document.dispatchEvent(
    new CustomEvent("owl-menu-opening", { detail: anchor }),
  );
  await nextTick();
  const el = panel.value;
  if (!el || !visible.value) return;
  // 键盘菜单键触发的 contextmenu 可能没有指针坐标。
  const pointer =
    point && "clientX" in event && (event.clientX || event.clientY)
      ? event
      : undefined;
  const anchorBox = pointer
    ? new DOMRect(pointer.clientX, pointer.clientY, 0, 0)
    : box;
  const place = (menu: HTMLElement) => placeMenu(menu, anchorBox, 320);
  place(el);
  resize?.disconnect();
  resize = new ResizeObserver(() => place(el));
  resize.observe(el);
  const buttons = items();
  const first =
    event instanceof KeyboardEvent && event.key === "ArrowUp"
      ? buttons.at(-1)
      : buttons[0];
  (first ?? el).focus({ preventScroll: true });
  revealMenuItem(el, first);
  document.addEventListener("pointerdown", outside, true);
  document.addEventListener("focusin", outside, true);
  document.addEventListener("scroll", scroll, true);
  document.addEventListener("owl-menu-opening", other);
  window.addEventListener("resize", dismiss);
  window.addEventListener("blur", dismiss);
}
function items() {
  return Array.from(
    panel.value?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ??
      [],
  ).filter(
    (item) =>
      item.getClientRects().length &&
      !item.closest('[inert],[aria-disabled="true"]'),
  );
}
function other(e: Event) {
  if ((e as CustomEvent).detail !== anchor) close(false);
}
function outside(e: Event) {
  const n = e.target as Node;
  if (!panel.value?.contains(n) && !anchor?.contains(n)) close(false);
}
function scroll(e: Event) {
  if (panel.value?.contains(e.target as Node)) return;
  // 虚拟列表 Home/End 后延迟分发的滚动事件可能晚于 Shift+F10。
  // 只在锚点实际移动或离开文档时关闭，菜单自身和邻栏滚动不抢焦点。
  const now = anchor?.isConnected ? anchor.getBoundingClientRect() : undefined;
  if (!now || now.top !== origin?.top || now.left !== origin.left) close(false);
}
function dismiss() {
  close(false);
}
function close(restore = true) {
  if (visible.value) emit("closed");
  resize?.disconnect();
  visible.value = false;
  document.removeEventListener("pointerdown", outside, true);
  document.removeEventListener("focusin", outside, true);
  document.removeEventListener("scroll", scroll, true);
  document.removeEventListener("owl-menu-opening", other);
  window.removeEventListener("resize", dismiss);
  window.removeEventListener("blur", dismiss);
  if (restore && anchor?.isConnected) anchor.focus({ preventScroll: true });
  anchor = undefined;
  origin = undefined;
}
function key(e: KeyboardEvent) {
  if (
    composingKey(e) ||
    e.ctrlKey ||
    e.metaKey ||
    e.altKey ||
    e.defaultPrevented
  )
    return;
  // 打开菜单的回车键尚未松开时，自动重复不能执行已聚焦的第一条命令。
  if (e.repeat && (e.key === "Enter" || e.key === " ")) {
    e.preventDefault();
    return;
  }
  const list = items(),
    n = list.indexOf(document.activeElement as HTMLButtonElement);
  if (e.key === "Escape" || e.key === "Tab") {
    if (e.key === "Escape") e.preventDefault();
    close();
    return;
  }
  if (!list.length) return;
  let index: number;
  switch (e.key) {
    case "Home":
      index = 0;
      break;
    case "End":
      index = list.length - 1;
      break;
    case "ArrowDown":
      index = (n + 1) % list.length;
      break;
    case "ArrowUp":
      index = n <= 0 ? list.length - 1 : n - 1;
      break;
    case "PageDown":
      index = Math.min(list.length - 1, n + menuPageSize(panel.value, list[n]));
      break;
    case "PageUp":
      index = Math.max(0, n - menuPageSize(panel.value, list[n]));
      break;
    default:
      return;
  }
  e.preventDefault();
  list[index].focus({ preventScroll: true });
  revealMenuItem(panel.value, list[index]);
}
function rememberOpener(e: MouseEvent) {
  // 如果操作随后打开模态框，关闭时应返回原按钮，而非即将卸载的菜单项。
  if (anchor?.isConnected && (e.target as Element).closest("button:enabled"))
    anchor.focus({ preventScroll: true });
}
function selected(e: MouseEvent) {
  if ((e.target as Element).closest("button")) close();
}
onBeforeUnmount(dismiss);
defineExpose({ show, close });
</script>
<template>
  <slot name="trigger" :show="show" :open="visible" />
  <Teleport v-if="visible" :to="host"
    ><div
      ref="panel"
      role="menu"
      tabindex="-1"
      :aria-label="props.label"
      class="context stack action-menu"
      @keydown.stop="key"
      @click.capture="rememberOpener"
      @click.stop="selected"
      @contextmenu.prevent.stop
    >
      <slot /></div
  ></Teleport>
</template>
<style>
.context.action-menu {
  width: max-content;
  max-width: min(320px, calc(100vw - 12px));
  min-width: 168px;
  max-height: min(320px, calc(100vh - 12px));
  overflow: auto;
  overscroll-behavior: contain;
  scroll-padding-block: 5px;
  background: var(--page);
  border-color: var(--line);
  z-index: 80;
  gap: 1px;
  padding: var(--space-xs);
  user-select: none;
}
.context.action-menu button {
  flex-shrink: 0;
  width: 100%;
  font-size: 13px;
  min-height: 28px;
  justify-content: flex-start;
  text-align: left;
  gap: 7px;
  padding: 4px 9px;
  overflow-wrap: anywhere;
  white-space: normal;
}
.context.action-menu button:focus-visible {
  outline: 1px solid var(--accent);
  outline-offset: -1px;
  background: var(--hover);
}
.context.action-menu hr {
  border: none;
  border-top: 1px solid var(--line);
  margin: 4px 5px;
}
.context.action-menu svg {
  width: 15px;
  height: 15px;
  flex: none;
}
</style>
