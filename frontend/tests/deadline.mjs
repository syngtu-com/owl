// 用固定日期和时区验证待办编辑，避免读取真实邮箱及操作系统通知。@author Andersen
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  localTime,
  quickDeadline,
  readDeadline,
} from "../src/features/tasks/deadline.ts";
process.env.TZ = "America/New_York";

test("只编辑待办标题时保留时间戳，避免重复通知", () => {
  const previous = Date.parse("2026-11-01T01:30:39-05:00") / 1000;
  assert.equal(localTime(previous), "2026-11-01T01:30");
  assert.equal(readDeadline(localTime(previous), previous), previous);
  assert.equal(readDeadline("", previous), null);
  assert.equal(
    readDeadline("2026-11-01T03:00", previous),
    Date.parse("2026-11-01T03:00-05:00") / 1000,
  );
});
test("拒绝不存在的本地日期和夏令时跳进时刻", () => {
  assert.equal(readDeadline("2026-02-29T12:00", null), undefined);
  assert.equal(readDeadline("2026-03-08T02:30", null), undefined);
});
test("快捷设置按日历或时长分别处理夏令时回拨", () => {
  const before = Date.parse("2026-11-01T01:30:00-04:00");
  const next = quickDeadline(1, before);
  assert.equal(next, before / 1000 + 3600);
  assert.equal(readDeadline(localTime(next), next), next);
  assert.equal(localTime(quickDeadline(2, before)), "2026-11-01T18:00");
  assert.equal(localTime(quickDeadline(3, before)), "2026-11-02T18:00");
  assert.equal(quickDeadline(0, before), null);
});
