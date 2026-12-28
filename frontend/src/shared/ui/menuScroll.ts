// 菜单可能位于滚动设置页或模态框内，只滚动菜单，保持触发位置稳定。@author Andersen
export function revealMenuItem(
  menu: HTMLElement | null | undefined,
  item: HTMLElement | null | undefined,
) {
  if (!menu || !item || !menu.contains(item)) return;
  const top = menu.getBoundingClientRect().top + menu.clientTop;
  const bottom = top + menu.clientHeight;
  const bounds = item.getBoundingClientRect();
  if (bounds.top < top + 4) menu.scrollTop -= top + 4 - bounds.top;
  else if (bounds.bottom > bottom - 4)
    menu.scrollTop += bounds.bottom - bottom + 4;
}

export function menuPageSize(menu?: HTMLElement, item?: HTMLElement | null) {
  if (!menu || !item?.offsetHeight) return 1;
  return Math.max(1, Math.floor(menu.clientHeight / item.offsetHeight) - 1);
}

// 优先向下展开。两边都放不下时使用空间更多的一侧，只滚动菜单内部。
export function placeMenu(
  menu: HTMLElement,
  anchor: DOMRect,
  limit: number,
  align: "start" | "end" = "start",
) {
  const inset = 6,
    gap = 4;
  const above = anchor.top - inset - gap;
  const below = innerHeight - anchor.bottom - inset - gap;
  const natural = Math.min(limit, menu.scrollHeight + 2 * menu.clientTop);
  const up = below < natural && above > below;
  menu.style.maxHeight =
    Math.max(36, Math.min(limit, up ? above : below)) + "px";
  const width = menu.offsetWidth,
    height = menu.offsetHeight;
  const left = align === "end" ? anchor.right - width : anchor.left;
  const top = up ? anchor.top - height - gap : anchor.bottom + gap;
  menu.style.left =
    Math.max(inset, Math.min(left, innerWidth - width - inset)) + "px";
  menu.style.top =
    Math.max(inset, Math.min(top, innerHeight - height - inset)) + "px";
}
