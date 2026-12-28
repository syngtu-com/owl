// 两个窗口共用的桌面输入规则。只作用于应用文档，不向邮件沙箱注入脚本。@author Andersen
import { call, warn } from "../bridge";
import { composingKey } from "../shared/composables/keyboard";

/// macOS 的 Control 保留给系统文本编辑，Windows 的徽标键留给系统。
function platformModifier(e: KeyboardEvent) {
  return navigator.platform.includes("Mac")
    ? e.metaKey && !e.ctrlKey
    : e.ctrlKey && !e.metaKey;
}

/// macOS 使用 Command，Windows 使用 Ctrl。保留 AltGr、系统命令和输入法组合键。
export function primaryKey(e: KeyboardEvent) {
  return !composingKey(e) && !e.shiftKey && !e.altKey && platformModifier(e);
}

/// 只让编辑区域接收文本操作，选中其他内容不能解锁浏览器后退或前进。
function textField(target: Element) {
  return (
    (target instanceof HTMLElement && target.isContentEditable) ||
    target.matches(
      "textarea,input:not([type]),input:is([type=text],[type=search],[type=email],[type=url],[type=number],[type=password],[type=tel])",
    )
  );
}

/// 鼠标右击须在选区内。键盘菜单没有指针坐标，按焦点所在节点判断。
function selectedText(target: Element, event: MouseEvent) {
  const selection = document.getSelection();
  if (
    !selection ||
    selection.isCollapsed ||
    !selection.containsNode(target, true)
  )
    return false;
  if (!event.clientX && !event.clientY) return true;
  return Array.from(selection.getRangeAt(0).getClientRects()).some(
    (rect) =>
      event.clientX >= rect.left &&
      event.clientX <= rect.right &&
      event.clientY >= rect.top &&
      event.clientY <= rect.bottom,
  );
}

/// 文档级刷新会丢失未提交的输入。即使弹窗阻止冒泡也要先禁用浏览器命令。
function browserKey(e: KeyboardEvent) {
  if (e.defaultPrevented) return;
  const key = e.key.toLowerCase();
  const mod = platformModifier(e) && !e.altKey;
  const functionKey =
    !e.altKey &&
    !e.metaKey &&
    (!e.ctrlKey || navigator.platform.startsWith("Win"));
  if ((functionKey && key === "f5") || (mod && key === "r")) {
    e.preventDefault();
    return;
  }
  if (composingKey(e)) return;
  if (
    (functionKey && key === "f7") ||
    (mod &&
      ["p", "o", "l", "=", "+", "-", "0", "u"].includes(key) &&
      !(
        key === "u" &&
        e.target instanceof HTMLElement &&
        e.target.isContentEditable
      )) ||
    (mod &&
      key === "f" &&
      (e.shiftKey ||
        !document.querySelector(".pref-finder input") ||
        document.querySelector("dialog[open]"))) ||
    (mod &&
      key === "s" &&
      (!primaryKey(e) ||
        !document.querySelector(".composer") ||
        document.querySelector("dialog[open]"))) ||
    (e.altKey &&
      !e.ctrlKey &&
      !e.metaKey &&
      ["arrowleft", "arrowright"].includes(key) &&
      e.target instanceof Element &&
      !textField(e.target))
  ) {
    e.preventDefault();
  }
  if (
    e.ctrlKey &&
    !e.metaKey &&
    !e.altKey &&
    !e.shiftKey &&
    (key === "w" || key === "q") &&
    navigator.platform.startsWith("Win")
  ) {
    e.preventDefault();
    if (e.repeat || document.querySelector("dialog[open]")) return;
    (key === "w"
      ? call("windowAction", { action: "close" })
      : call("quitApp")
    ).catch(warn);
  }
}

/// 允许组件先处理业务菜单和附件拖放。空白处不显示浏览器菜单，不允许文件覆盖整个窗口。
export function installDesktopInput() {
  window.addEventListener("keydown", browserKey, true);
  window.addEventListener("contextmenu", (event) => {
    if (
      !event.defaultPrevented &&
      event.target instanceof Element &&
      !textField(event.target) &&
      !selectedText(event.target, event)
    )
      event.preventDefault();
  });
  window.addEventListener("dragstart", (event) => {
    if (
      event.target instanceof HTMLImageElement &&
      !event.target.closest("[draggable=true]")
    )
      event.preventDefault();
  });
  for (const name of ["dragover", "drop"] as const)
    window.addEventListener(name, (event) => {
      if (event.defaultPrevented || !(event.target instanceof Element)) return;
      if (
        textField(event.target) &&
        !event.dataTransfer?.types.includes("Files")
      )
        return;
      event.preventDefault();
      if (event.dataTransfer && name === "dragover")
        event.dataTransfer.dropEffect = "none";
    });
  window.addEventListener(
    "wheel",
    (event) => {
      if (event.ctrlKey || event.metaKey) event.preventDefault();
    },
    { passive: false },
  );
}
