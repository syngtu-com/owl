<script setup lang="ts">
// 主窗口与独立助手使用同一个标题栏。只有空白和品牌区可以拖动。@author Andersen
import { computed, onMounted, onBeforeUnmount, ref, watch } from "vue";
import { call, initial, warn, msg } from "../bridge";
defineProps<{ detached?: boolean }>();
const windows = computed(
  () =>
    initial.value?.platform?.startsWith("windows") ??
    navigator.platform.startsWith("Win"),
);
const mac = computed(() => initial.value?.platform?.startsWith("macos"));
const maximized = ref(false);
let revision = 0;
/// 同步原生最大化状态，支持系统快捷键和拖动还原。
async function refresh() {
  if (!windows.value) return;
  const n = ++revision;
  const state = await call<boolean>("windowAction", { action: "state" });
  if (n === revision) maximized.value = state;
}
function resized() {
  refresh().catch(warn);
}
/// 操作只发往当前窗口，关闭由宿主处理未保存草稿及托盘偏好。
async function act(action: "minimize" | "toggle" | "close") {
  await call("windowAction", { action });
  if (action === "toggle") await refresh();
}
/// 排除所有控件及其子元素，避免 Windows 拖动循环吞掉点击事件。
function draggable(e: MouseEvent) {
  return (
    e.target instanceof Element &&
    !e.target.closest(
      "button,details,summary,input,textarea,select,a,label,[contenteditable],[role=button],.search,.caption",
    )
  );
}
let down: { x: number; y: number } | undefined;
function release() {
  down = undefined;
}
function pressed(e: MouseEvent) {
  release();
  if (e.defaultPrevented || (mac.value && e.ctrlKey) || !draggable(e)) return;
  if (mac.value) return call("dragTitle").catch(warn);
  if (windows.value) down = { x: e.clientX, y: e.clientY };
}
/// 移动超过三像素后再进入原生移动循环，使普通点击和双击都能送达。
function moved(e: MouseEvent) {
  if (!down) return;
  if (e.buttons !== 1) return release();
  const dx = e.clientX - down.x;
  const dy = e.clientY - down.y;
  if (Math.hypot(dx, dy) < 3) return;
  release();
  // WebView2 可能合并移动事件。将进入系统拖动前累积的位移交给当前窗口。
  call("windowAction", {
    action: "drag",
    dx: Math.round(dx * devicePixelRatio),
    dy: Math.round(dy * devicePixelRatio),
  }).catch(warn);
}
watch(windows, resized);
onMounted(() => {
  resized();
  window.addEventListener("resize", resized);
  window.addEventListener("mousemove", moved);
  window.addEventListener("mouseup", release, true);
  window.addEventListener("pointercancel", release, true);
  window.addEventListener("blur", release);
});
onBeforeUnmount(() => {
  window.removeEventListener("resize", resized);
  window.removeEventListener("mousemove", moved);
  window.removeEventListener("mouseup", release, true);
  window.removeEventListener("pointercancel", release, true);
  window.removeEventListener("blur", release);
});
</script>
<template>
  <header
    class="bar top"
    :class="{ overlay: mac, windows }"
    @mousedown.left="pressed"
    @dblclick.left="windows && draggable($event) && act('toggle')"
  >
    <img src="../../../assets/owl.png" class="brand" alt="" draggable="false" />
    <strong class="ellipsis"
      >{{ initial?.name || "Owl"
      }}{{ detached ? " · " + msg("assistant.title") : "" }}</strong
    >
    <slot />
    <div
      v-if="windows"
      role="group"
      :aria-label="msg('ui.layouts.windowControls')"
      class="caption"
      @mousedown.stop
      @dblclick.stop
    >
      <button
        data-caption="minimize"
        :title="msg('ui.layouts.minimize')"
        :aria-label="msg('ui.layouts.minimize')"
        @click="act('minimize')"
      >
        <svg aria-hidden="true" viewBox="0 0 12 12"><path d="M1 6.5h10" /></svg>
      </button>
      <button
        data-caption="toggle"
        :title="
          maximized ? msg('ui.layouts.restore') : msg('ui.layouts.maximize')
        "
        :aria-label="
          maximized ? msg('ui.layouts.restore') : msg('ui.layouts.maximize')
        "
        @click="act('toggle')"
      >
        <svg aria-hidden="true" viewBox="0 0 12 12">
          <path v-if="maximized" d="M3.5 3.5v-2h7v7h-2 M1.5 3.5h7v7h-7Z" />
          <path v-else d="M1.5 1.5h9v9h-9Z" />
        </svg>
      </button>
      <button
        data-caption="close"
        :title="msg('ui.layouts.closeWindow')"
        :aria-label="msg('ui.layouts.closeWindow')"
        @click="act('close')"
      >
        <svg aria-hidden="true" viewBox="0 0 12 12">
          <path d="M1.5 1.5l9 9m0-9l-9 9" />
        </svg>
      </button>
    </div>
  </header>
</template>
<style scoped>
.windows {
  padding-right: 0;
  height: 50px;
}
.caption {
  display: flex;
  align-self: stretch;
  margin-left: 8px;
  flex: none;
}
.caption button {
  border: 0;
  border-radius: 0;
  padding: 0;
  width: 36px;
  cursor: default;
}
.caption svg {
  width: 12px;
  height: 12px;
  stroke: currentColor;
  stroke-width: 1;
  fill: none;
  pointer-events: none;
}
.caption button:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: -3px;
}
.caption button[data-caption="close"]:hover {
  background: #c42b1c;
  color: white;
}
@media (max-width: 1000px) {
  .windows :deep(.search) {
    width: 32%;
    left: 45%;
  }
  .windows strong {
    max-width: 104px;
    font-size: 14px;
  }
  .caption {
    margin-left: 3px;
  }
  .caption button {
    width: 33px;
  }
}
</style>
