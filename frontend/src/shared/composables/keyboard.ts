// 桌面文档与组件共用按键判断。@author Andersen

/// 部分 WebKit 组字结束时先清除 isComposing，仍以 229 标记候选键。
export function composingKey(e: KeyboardEvent) {
  return e.isComposing || e.keyCode === 229;
}

/// 保留输入法、修饰键和子控件已处理的按键。方向键允许长按连续移动。
export function plainKey(e: KeyboardEvent) {
  return (
    !e.defaultPrevented &&
    !composingKey(e) &&
    !e.altKey &&
    !e.ctrlKey &&
    !e.metaKey &&
    !e.shiftKey
  );
}

/// 仅接管普通回车。长按阻止默认提交，不重复执行写入或跳转。
export function confirmEnter(e: KeyboardEvent) {
  if (e.key !== "Enter" || !plainKey(e)) return false;
  e.preventDefault();
  return !e.repeat;
}

/// Windows 菜单键与 Shift+F10 在两个引擎中统一使用焦点控件定位。
export function contextKey(e: KeyboardEvent) {
  if (
    e.defaultPrevented ||
    composingKey(e) ||
    e.altKey ||
    e.ctrlKey ||
    e.metaKey ||
    !(e.shiftKey ? e.key === "F10" : e.key === "ContextMenu")
  )
    return false;
  e.preventDefault();
  e.stopPropagation();
  return !e.repeat;
}
