// @author Andersen
import { composingKey } from "../composables/keyboard";
import { placeMenu, revealMenuItem } from "./menuScroll";
const positions = new WeakMap<HTMLDetailsElement, DOMRect>();
// 只折叠浮动菜单。正文详情和用户展开的设置项保持原状。
function closeMenus(except?: EventTarget | null) {
  for (const item of document.querySelectorAll<HTMLDetailsElement>(
    "details.relative[open]",
  )) {
    if (except instanceof Node && item.contains(except)) continue;
    item.open = false;
  }
}
// 外观、作用邮箱和链接菜单既可点选也可键盘浏览，保留多选菜单展开状态。
document.addEventListener(
  "toggle",
  (e) => {
    const menu = e.target;
    if (
      !(menu instanceof HTMLDetailsElement) ||
      !menu.matches("details.relative")
    )
      return;
    if (!menu.open) {
      positions.delete(menu);
      if (
        menu
          .querySelector(":scope > .popover")
          ?.contains(document.activeElement)
      )
        menu.querySelector("summary")?.focus({ preventScroll: true });
      return;
    }
    closeMenus(menu);
    const box = menu.querySelector<HTMLElement>(":scope > .popover");
    if (!box) return;
    const b = menu.getBoundingClientRect();
    positions.set(menu, b);
    Object.assign(box.style, {
      position: "fixed",
      overscrollBehavior: "contain",
      scrollPaddingBlock: "4px",
      right: "auto",
      bottom: "auto",
    });
    placeMenu(box, b, 360, "end");
    if (!box.contains(document.activeElement)) box.scrollTop = 0;
    else if (document.activeElement instanceof HTMLElement)
      revealMenuItem(box, document.activeElement);
  },
  true,
);
// WebKit 单击按钮时可能先把焦点交给可聚焦的滚动父级，触发 focusin 提前
// 卸载菜单，随后 click 落在下方页面。只处理菜单中的主键按钮，保留原生 click。
document.addEventListener("mousedown", (event) => {
  if (
    event.button !== 0 ||
    event.defaultPrevented ||
    !(event.target instanceof Element)
  )
    return;
  const button = event.target.closest<HTMLButtonElement>(
    "details.relative[open] > .popover button:enabled, .action-menu button:enabled, .mailbox-switch .popover button:enabled",
  );
  if (!button) return;
  event.preventDefault();
  button.focus({ preventScroll: true });
});
window.addEventListener("blur", () => closeMenus());
document.addEventListener("owl-menu-opening", (e) =>
  closeMenus((e as CustomEvent).detail),
);
window.addEventListener("resize", () => closeMenus());
// 列表异步定位、相邻栏滚动和菜单自身滚动都不应打断当前选择。
document.addEventListener(
  "scroll",
  (event) => {
    for (const menu of document.querySelectorAll<HTMLDetailsElement>(
      "details.relative[open]",
    )) {
      const origin = positions.get(menu);
      if (!origin || menu.contains(event.target as Node)) continue;
      const current = menu.getBoundingClientRect();
      if (current.top !== origin.top || current.right !== origin.right)
        menu.open = false;
    }
  },
  true,
);
document.addEventListener("focusin", (e) => closeMenus(e.target), true);
document.addEventListener(
  "keydown",
  (e) => {
    if (
      e.defaultPrevented ||
      composingKey(e) ||
      e.ctrlKey ||
      e.altKey ||
      e.metaKey ||
      e.shiftKey ||
      !(e.target instanceof HTMLElement) ||
      !e.target.matches("summary,button") ||
      !["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)
    )
      return;
    const menu = e.target.closest<HTMLDetailsElement>("details.relative");
    if (!menu) return;
    const candidates = Array.from(
      menu.querySelectorAll<HTMLButtonElement>(".popover button:enabled"),
    );
    if (!candidates.length) return;
    e.preventDefault();
    e.stopPropagation();
    menu.open = true;
    const buttons = candidates.filter(
      (button) =>
        button.getClientRects().length &&
        !button.closest('[inert],[aria-disabled="true"]'),
    );
    if (!buttons.length) return;
    const n = buttons.indexOf(e.target as HTMLButtonElement);
    buttons[
      e.key === "Home"
        ? 0
        : e.key === "End"
          ? buttons.length - 1
          : n < 0
            ? e.key === "ArrowDown"
              ? 0
              : buttons.length - 1
            : (n + buttons.length + (e.key === "ArrowDown" ? 1 : -1)) %
              buttons.length
    ]?.focus({ preventScroll: true });
    const active = document.activeElement;
    if (active instanceof HTMLButtonElement && menu.contains(active))
      requestAnimationFrame(() => {
        if (menu.open && document.activeElement === active)
          revealMenuItem(active.closest<HTMLElement>(".popover"), active);
      });
  },
  true,
);
document.addEventListener("pointerdown", (e) => closeMenus(e.target), true);
document.addEventListener(
  "keydown",
  (e) => {
    if (
      e.key !== "Escape" ||
      composingKey(e) ||
      document.querySelector(
        'select[aria-expanded="true"], .action-menu[role="menu"]',
      )
    )
      return;
    const menu = document.querySelector<HTMLDetailsElement>(
      "details.relative[open]",
    );
    if (
      menu &&
      (!document.querySelector("dialog[open]") || menu.closest("dialog[open]"))
    ) {
      e.stopPropagation();
      e.preventDefault();
      closeMenus();
      menu.querySelector("summary")?.focus({ preventScroll: true });
    }
  },
  true,
);
