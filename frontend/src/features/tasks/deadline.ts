// 待办编辑器按本地分钟展示，存储与提醒均按 Unix 秒计算。@author Andersen
export function localTime(seconds: number) {
  const d = new Date(seconds * 1000);
  return new Date(+d - d.getTimezoneOffset() * 60000)
    .toISOString()
    .slice(0, 16);
}

// 未改日期时保留原始秒及夏令时回拨时的时区偏移，避免重置已发提醒。
export function readDeadline(value: string, previous: number | null) {
  if (!value) return null;
  if (previous != null && localTime(previous) === value) return previous;
  const seconds = Math.floor(new Date(value).getTime() / 1000);
  // 非法日期及因夏令时跳进而不存在的本地时间不可静默顺延。
  if (!Number.isFinite(seconds) || localTime(seconds) !== value.slice(0, 16))
    return undefined;
  return seconds;
}

// “一小时后”按实际时长计算，“今天 / 明天”按本地日历计算。
export function quickDeadline(mode: number, now = Date.now()) {
  if (mode === 0) return null;
  if (mode === 1) return Math.floor(now / 60000) * 60 + 3600;
  const next = new Date(now);
  if (mode === 3) next.setDate(next.getDate() + 1);
  next.setHours(18, 0, 0, 0);
  return next.getTime() / 1000;
}
