// 语义色只引用当前主题，星标黄色与普通警示色的用途保持分开。@author Andersen
const palette = {
  accent: "var(--accent)",
  info: "var(--info, var(--accent))",
  success: "var(--success, var(--accent))",
  warning: "var(--warning, var(--star))",
  star: "var(--star)",
  error: "var(--error)",
  sub: "var(--sub)",
  dim: "var(--dim)",
} as const;
export type StatusTone = keyof typeof palette;

// 供状态图标和标签共用，未知状态继承文本色。
export function statusColor(tone?: StatusTone) {
  return tone ? palette[tone] : undefined;
}
