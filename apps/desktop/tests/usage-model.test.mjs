import assert from "node:assert/strict";
import { test } from "node:test";
import {
  alertText,
  compact,
  heights,
  offsetNow,
  paceText,
  tokenCount,
  windowName,
} from "../src/usage-model.ts";
import {
  formatTokens,
  formatCost,
  formatShare,
  providerDetail,
} from "../src/usage-model.ts";

test("formats usage report values", () => {
  assert.equal(formatTokens(1_400_000_000), "1.40B");
  assert.equal(formatTokens(379_000_000), "379M");
  assert.equal(formatTokens(32_200), "32.2K");
  assert.equal(formatTokens(812), "812");
  assert.equal(formatCost(194.21), "$194.21");
  assert.equal(formatCost(1234.5), "$1,234.50");
  assert.equal(formatShare(0.471), "47.1%");
});

test("formats counts, windows and alerts", () => {
  assert.equal(compact(1500), "1.5K");
  assert.equal(compact(2_500_000), "2.5M");
  assert.equal(compact(12), "12");
  assert.equal(windowName(300), "5-hour");
  assert.equal(windowName(10080), "Weekly");
  assert.equal(paceText("ahead"), "using faster than the window passes");
  assert.equal(
    alertText({ kind: "cost_spike", today: 9, baseline: 2 }),
    "Today's $9.00 is over twice the 7-day average of $2.00",
  );
  assert.equal(
    alertText({ kind: "limit", provider: "codex", window_minutes: 300, used_percent: 88.4 }),
    "codex 5-hour limit is at 88%",
  );
});

test("sums tokens and scales bars", () => {
  assert.equal(
    tokenCount({ input: 1, output: 2, cache_read: 3, cache_5m: 4, cache_1h: 5, reasoning: 9 }),
    15,
  );
  assert.deepEqual(heights([0, 5, 10]), [0, 50, 100]);
  assert.deepEqual(heights([0, 0]), [0, 0]);
});

test("offset is seconds east of UTC", () => {
  const date = { getTimezoneOffset: () => -330 };
  assert.equal(offsetNow(date), 19800);
});

test("provider line says Unpriced once and never shows $0.00 for it", () => {
  const none = { total: 1000, cost: 0, unpriced: 1000, share: 0.25 };
  assert.equal(providerDetail(none, true, 5), "25.0% of tokens · no published price");
  assert.equal(providerDetail(none, false, 5), "25.0% of tokens · Unpriced");
  const part = { total: 2000, cost: 2.5, unpriced: 500, share: 0.75 };
  assert.equal(providerDetail(part, true, 5), "50.0% of cost · 2.00K · partly unpriced");
  const full = { total: 2000, cost: 2.5, unpriced: 0, share: 0.75 };
  assert.equal(providerDetail(full, true, 5), "50.0% of cost · 2.00K");
  const free = { total: 2000, cost: 0, unpriced: 0, share: 0.1 };
  assert.equal(providerDetail(free, false, 5), "10.0% of tokens · $0.00");
  assert.equal(providerDetail(free, true, 0), "10.0% of tokens · 2.00K");
});
