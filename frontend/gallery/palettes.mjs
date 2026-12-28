// 组件预览和浏览器测试使用 Rust 内置色板。@author Andersen
import { readFile } from "node:fs/promises";
// 浏览器替身只读取生产色板，颜色契约由固定值断言独立验证。
const source = await readFile(
  new URL("../../crates/owl-app/src/palette.rs", import.meta.url),
  "utf8",
);
export const palettes = {};
for (const [, name, body] of source.matchAll(
  /pub const (\w+): Palette = Palette \{([^}]+)\}/g,
)) {
  const base = body.match(/\.\.(\w+)/)?.[1].toLowerCase();
  const roles = {
    ...(palettes[base] ?? {}),
    dark: base ? palettes[base].dark : body.includes("dark: true"),
  };
  for (const [, key, value] of body.matchAll(/(\w+): 0x([0-9a-f]+)/g))
    roles[key] = "#" + value;
  palettes[name.toLowerCase()] = roles;
}
