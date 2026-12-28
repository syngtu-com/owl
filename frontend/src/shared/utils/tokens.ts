// Token 用量只在展示时缩写，不参与计费、限额检查或数据保存。@author Andersen
// 固定十进制单位 K、M、B、T，避免中文环境切换为万和亿。
const compact = new Intl.NumberFormat("en-US", {
  notation: "compact",
  maximumFractionDigits: 2,
});
// 悬停和辅助技术保留完整计数，按每三位分组。
const exact = new Intl.NumberFormat("en-US");

// 小于一千时直接显示原数，其他情况让格式化器处理舍入后的单位进位。
export function tokenAmount(count: number) {
  return {
    text: compact.format(count),
    exact: count >= 1000 ? exact.format(count) : undefined,
  };
}
