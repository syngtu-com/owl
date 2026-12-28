<script setup lang="ts">
// 分段按钮的单次激活与焦点管理。选中值和离开确认由业务页持有。@author Andersen
import { composingKey } from "../composables/keyboard";
import { onBeforeUnmount, onMounted } from "vue";
import { moveFocus } from "../composables/focus";
defineProps<{ as?: "nav" | "div" }>();

let pressed: HTMLButtonElement | undefined;
let pointer: number | undefined;
let pending: number | undefined;
// 已取消或已补发的手势，拦截随后同一按钮上的鼠标点击。
let ignoreClick: HTMLButtonElement | undefined;
function resetPress() {
  window.clearTimeout(pending);
  pending = pointer = pressed = ignoreClick = undefined;
}
// 取消手势后浏览器仍可能合成 click。下一次真实按下会清除此标记。
function cancelPress() {
  if (pressed) ignoreClick = pressed;
  window.clearTimeout(pending);
  pending = pointer = pressed = undefined;
}
// 从图标移到同一按钮的文字仍算原地按压，移到相邻按钮即取消。
function leaveButton(event: MouseEvent) {
  if (
    pressed &&
    !(
      event.relatedTarget instanceof Node &&
      pressed.contains(event.relatedTarget)
    )
  )
    cancelPress();
}
onMounted(() => window.addEventListener("blur", cancelPress));
onBeforeUnmount(() => {
  window.removeEventListener("blur", cancelPress);
  resetPress();
});

// 长按确认键只激活一次，方向键仍可连续移动焦点。
function key(event: KeyboardEvent) {
  if (composingKey(event)) return;
  if (
    event.repeat &&
    (event.key === "Enter" || event.key === " ") &&
    event.target instanceof HTMLButtonElement &&
    event.target.matches("[aria-pressed]")
  ) {
    event.preventDefault();
    return;
  }
  moveFocus(event, "horizontal", ":scope > button[aria-pressed]:enabled");
}

// 指针按下只处理直属的可切换项，其他控件保留浏览器默认行为。
function focusButton(event: MouseEvent) {
  // 触控板轻点与鼠标都走主指针。触屏滚动保留平台原生的点击判定。
  if (event instanceof PointerEvent) {
    if (!event.isPrimary || event.pointerType !== "mouse") return;
    resetPress();
    pointer = event.pointerId;
  } else if (pointer === undefined) resetPress();
  if (
    event.defaultPrevented ||
    event.button !== 0 ||
    event.ctrlKey ||
    !(event.target instanceof Element)
  )
    return;
  const button = event.target.closest("button[aria-pressed]:enabled");
  if (
    !(button instanceof HTMLButtonElement) ||
    button.parentElement !== event.currentTarget
  )
    return;
  // WebKit 可能先聚焦可滚动父级。按下时固定焦点，不提前执行操作，拖出仍可取消。
  // 不取消 pointerdown，否则浏览器可能不再派发兼容鼠标事件。
  if (event.type === "mousedown") event.preventDefault();
  pressed = button;
  button.focus({ preventScroll: true });
}

// 只为同一按钮内完整的主键按放兜底。正常 click 先到时撤销补发。
function releaseButton(event: MouseEvent) {
  // 轻点有时只收到 pointerup。兼容 mouseup 再到时已清空 pressed，不重复激活。
  if (event instanceof PointerEvent && event.pointerId !== pointer) return;
  const button = pressed;
  pointer = pressed = undefined;
  if (
    !button ||
    event.button !== 0 ||
    event.ctrlKey ||
    event.defaultPrevented ||
    !(event.target instanceof Node) ||
    !button.contains(event.target) ||
    button.parentElement !== event.currentTarget ||
    button.matches(":disabled")
  )
    return;
  pending = window.setTimeout(() => {
    pending = undefined;
    if (
      !button.isConnected ||
      document.activeElement !== button ||
      button.matches(":disabled")
    )
      return;
    ignoreClick = button;
    button.click();
  }, 0);
}
function receiveClick(event: MouseEvent) {
  window.clearTimeout(pending);
  pending = pointer = pressed = undefined;
  // 仅拦截同一手势迟到的鼠标点击，键盘和辅助技术触发的点击仍可用。
  if (
    event.detail > 0 &&
    event.target instanceof Node &&
    ignoreClick?.contains(event.target)
  ) {
    ignoreClick = undefined;
    event.preventDefault();
    event.stopImmediatePropagation();
  }
}
</script>
<template>
  <component
    :is="as ?? 'div'"
    class="segment-group"
    :role="as === 'nav' ? undefined : 'group'"
    @pointerdown="focusButton"
    @pointerup="releaseButton"
    @mousedown="focusButton"
    @mouseup="releaseButton"
    @pointercancel="cancelPress"
    @dragstart="cancelPress"
    @mouseout="leaveButton"
    @click.capture="receiveClick"
    @keydown="key"
  >
    <slot />
  </component>
</template>

<style>
/* 切换时保持每项字宽和点击区域不变。键盘焦点与实际选中状态分别呈现。 */
main .segment-group > button[aria-pressed] svg {
  pointer-events: none;
}
main .segment-group > button[aria-pressed] {
  font-weight: 550;
  transform: none;
}
main .segment-group > button[aria-pressed="true"]:enabled {
  background: var(--selected);
  color: var(--accent);
}
main .segment-group > button[aria-pressed]:enabled:active {
  box-shadow: inset 0 0 0 1px var(--accent);
}
@media (forced-colors: active) {
  main .segment-group > button[aria-pressed="true"]:enabled {
    color: HighlightText;
    background: Highlight;
  }
}
</style>
