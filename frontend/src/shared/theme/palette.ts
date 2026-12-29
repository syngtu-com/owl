// @author Andersen
// 所有外观均取自 Rust 共享语义色，不在页面内推导另一套深浅色。
import { initial, msg } from "../../app/state";
import { computed, ref } from "vue";
import type { Roles, Palette } from "../../platform/contracts";
export const skins = computed(() => ({
  system: msg("ui.shared.system"),
  snow: msg("ui.shared.snow"),
  night: msg("ui.shared.night"),
  violet: msg("ui.shared.violet"),
  ocean: msg("ui.shared.ocean"),
  amber: msg("ui.shared.amber"),
  custom: msg("ui.shared.custom"),
}));
// 系统主题只选择对应色板。预览和实际界面使用同一套 Rust 结果。
const media = matchMedia("(prefers-color-scheme:dark)");
const system = ref(media.matches);
media.addEventListener("change", (e) => (system.value = e.matches));
export function resolve(skin: string): Roles {
  const colors = initial.value!.palettes;
  const selected = skin === "system" ? (system.value ? "night" : "snow") : skin;
  return colors[selected] ?? colors.night!;
}
export function palette(skin: string): Palette {
  const { side, list, page, accent } = resolve(skin);
  return { side, list, page, accent };
}
export function editableColors(): Palette {
  const a = initial.value!.appearance;
  if (!a.custom) return palette(a.skin);
  return Object.fromEntries(
    Object.entries(a.custom).map(([k, n]) => [
      k,
      "#" + (n >>> 8).toString(16).padStart(6, "0"),
    ]),
  ) as Palette;
}
export const theme = computed(() => {
  if (!initial.value) return {};
  return themeStyle(resolve(initial.value.appearance.skin));
});
export function themeStyle(p: Roles) {
  const style: Record<string, string> = {
    colorScheme: p.dark ? "dark" : "light",
  };
  for (const [name, value] of Object.entries(p)) {
    if (typeof value === "string") style["--" + name] = value;
  }
  for (const key of ["side", "list", "page"])
    style["--" + key + "Ink"] = p.text;
  style["--accentInk"] = p.on_accent;
  return style;
}
