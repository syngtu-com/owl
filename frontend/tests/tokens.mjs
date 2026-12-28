// Token 缩写覆盖小数、跨单位舍入和原始精度。@author Andersen
import { test } from "node:test";
import assert from "node:assert/strict";
import { tokenAmount } from "../src/shared/utils/tokens.ts";

test("用量按十进制缩写，保留精确整数供核对", () => {
  for (const [count, text, exact] of [
    [0, "0", undefined],
    [999, "999", undefined],
    [1000, "1K", "1,000"],
    [252926, "252.93K", "252,926"],
    [999999, "1M", "999,999"],
    [1000000, "1M", "1,000,000"],
    [12345678, "12.35M", "12,345,678"],
    [2500000000, "2.5B", "2,500,000,000"],
    [1000000000000, "1T", "1,000,000,000,000"],
  ]) {
    assert.deepEqual(tokenAmount(count), { text, exact });
  }
});
