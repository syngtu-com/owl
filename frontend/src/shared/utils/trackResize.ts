import { composingKey } from "../composables/keyboard";
// 分栏和图片手柄共用指针生命周期。失焦、取消或捕获丢失时仅还原预览。@author Andersen
type ResizeHandlers = {
  move: (event: PointerEvent) => void;
  finish: (event: PointerEvent) => void;
  cancel: () => void;
};

// 一次手势只接收同一个主指针，返回卸载或布局变化时的取消函数。
export function trackResize(start: PointerEvent, handlers: ResizeHandlers) {
  const target = start.currentTarget;
  if (
    !(target instanceof HTMLElement) ||
    start.button !== 0 ||
    !start.isPrimary ||
    (start.ctrlKey && navigator.platform.includes("Mac"))
  )
    return;
  const id = start.pointerId;
  // WebKit 在手势被系统中断后可能已经释放了指针。
  try {
    target.setPointerCapture(id);
  } catch {
    return;
  }
  start.preventDefault();
  const scope = new AbortController();
  const { signal } = scope;
  function stop(event?: PointerEvent) {
    if (signal.aborted || (event && event.pointerId !== id)) return;
    scope.abort();
    if (target instanceof HTMLElement && target.hasPointerCapture(id))
      target.releasePointerCapture(id);
    if (event?.type === "pointerup" && event.button === 0)
      handlers.finish(event);
    else handlers.cancel();
  }
  const cancel = () => stop();
  target.addEventListener(
    "pointermove",
    (event) => {
      if (event.pointerId === id) handlers.move(event);
    },
    { signal },
  );
  for (const type of [
    "pointerup",
    "pointercancel",
    "lostpointercapture",
  ] as const)
    target.addEventListener(type, stop, { signal });
  window.addEventListener("blur", cancel, { signal });
  window.addEventListener(
    "keydown",
    (event) => {
      if (event.key !== "Escape" || composingKey(event)) return;
      // 一次 Esc 只取消拖动，不关闭正在编辑的草稿。
      event.preventDefault();
      event.stopPropagation();
      cancel();
    },
    { capture: true, signal },
  );
  return cancel;
}
