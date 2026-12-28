<script setup lang="ts">
// 分栏尺寸均为 CSS 像素。指针取消恢复原值，只有完成调整时才要求宿主持久化。@author Andersen
import { composingKey } from "../composables/keyboard";
import { onBeforeUnmount, watch } from "vue";
import { trackResize } from "../utils/trackResize";
const props = defineProps<{
  label: string;
  modelValue: number;
  min: number;
  max: number;
  horizontal?: boolean;
  reverse?: boolean;
  fallback: number;
}>();
const emit = defineEmits<{
  "update:modelValue": [number];
  commit: [];
  reset: [];
}>();
let cancelResize: (() => void) | undefined;
function current() {
  return Math.max(
    props.min,
    Math.min(props.modelValue || props.fallback, props.max),
  );
}
function change(n: number) {
  emit(
    "update:modelValue",
    Math.round(Math.max(props.min, Math.min(n, props.max))),
  );
}
function axis(e: PointerEvent) {
  return props.horizontal ? e.clientY : e.clientX;
}
// 预览只更新本地尺寸，完成且确实移动后才落盘。
function begin(e: PointerEvent) {
  if (cancelResize) return;
  const start = axis(e);
  const size = current();
  const previous = props.modelValue;
  const move = (event: PointerEvent) =>
    change(size + (props.reverse ? -1 : 1) * (axis(event) - start));
  function cancel() {
    cancelResize = undefined;
    emit("update:modelValue", previous);
  }
  cancelResize = trackResize(e, {
    move,
    cancel,
    finish(event) {
      if (axis(event) === start) return cancel();
      move(event);
      cancelResize = undefined;
      emit("commit");
    },
  });
}
watch(
  () => props.horizontal,
  () => cancelResize?.(),
  { flush: "sync" },
);
onBeforeUnmount(() => cancelResize?.());
function key(e: KeyboardEvent) {
  if (e.metaKey || e.ctrlKey || e.altKey || cancelResize || composingKey(e))
    return;
  const arrows = props.horizontal
    ? ["ArrowUp", "ArrowDown"]
    : ["ArrowLeft", "ArrowRight"];
  if (!arrows.includes(e.key) && !["Home", "End", "Enter"].includes(e.key))
    return;
  e.preventDefault();
  e.stopPropagation();
  if (e.key === "Enter") {
    emit("reset");
    return;
  }
  const delta =
    (e.shiftKey ? 32 : 8) *
    (props.reverse ? -1 : 1) *
    (e.key === arrows[0] ? -1 : 1);
  change(
    e.key === "Home"
      ? props.min
      : e.key === "End"
        ? props.max
        : current() + delta,
  );
  emit("commit");
}
</script>
<template>
  <div
    tabindex="0"
    role="separator"
    :aria-label="label"
    :aria-orientation="horizontal ? 'horizontal' : 'vertical'"
    :aria-valuemin="min"
    :aria-valuemax="max"
    :aria-valuenow="current()"
    @keydown="key"
    @pointerdown="begin"
    @dblclick="$emit('reset')"
  ></div>
</template>
<style scoped>
div {
  touch-action: none;
}
div:focus-visible {
  background: var(--accent);
}
</style>
