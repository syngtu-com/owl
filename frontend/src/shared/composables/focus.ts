// @author Andersen
import { plainKey } from "./keyboard";
// 方向键只移动焦点，回车或空格再选择，避免误触发未保存确认框。
export function moveFocus(
  event: KeyboardEvent,
  axis: "horizontal" | "vertical",
  selector = "button:enabled",
) {
  if (!plainKey(event)) return;
  const dir =
    axis === "vertical"
      ? ["ArrowUp", "ArrowDown"]
      : ["ArrowLeft", "ArrowRight"];
  if (!dir.includes(event.key) && event.key !== "Home" && event.key !== "End")
    return;
  const root = event.currentTarget as HTMLElement;
  const items = Array.from(root.querySelectorAll<HTMLButtonElement>(selector));
  const i = items.indexOf(event.target as HTMLButtonElement);
  if (i < 0) return;
  event.preventDefault();
  event.stopPropagation();
  const next =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? items.length - 1
        : (i + (event.key === dir[0] ? -1 : 1) + items.length) % items.length;
  items[next].focus();
}
