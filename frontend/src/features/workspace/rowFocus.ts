// 在同组主操作间移动焦点，跳过行尾的删除、编辑等次要操作。@author Andersen
import { plainKey } from "../../shared/composables/keyboard";
export function focusRow(
  event: KeyboardEvent,
  container: HTMLElement | undefined,
  selector: string,
  search?: HTMLInputElement,
) {
  if (!container || !plainKey(event)) return;
  if (!["ArrowUp", "ArrowDown", "Home", "End"].includes(event.key)) return;
  const current = event.currentTarget as HTMLElement;
  const rows = Array.from(
    container.querySelectorAll<HTMLButtonElement>(selector),
  );
  const i = rows.indexOf(current as HTMLButtonElement);
  if (current === search && event.key !== "ArrowDown") return;
  if (current !== search && i < 0) return;
  const n =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? rows.length - 1
        : i + (event.key === "ArrowDown" ? 1 : -1);
  const next = n < 0 ? search : rows[n];
  event.preventDefault();
  event.stopPropagation();
  if (!next) return;
  next.focus({ preventScroll: true });
  next.scrollIntoView({ block: "nearest", inline: "nearest" });
}
