import assert from "node:assert/strict";
import { test } from "node:test";
import { amount, dateName, length, likelyDay } from "../src/lib/words.ts";

test("the folder's month is offered first for photos without a date", () => {
  assert.equal(likelyDay(["2019-07", "2019-07"], []), "2019-07-01");
  assert.equal(likelyDay(["2019-07"], ["2019-06-30", "2019-07-04", "2019-07-05"]), "2019-07-04");
  // From two months, or some with no clue: nothing to go by.
  assert.equal(likelyDay(["2019-07", "2019-08"], []), null);
  assert.equal(likelyDay(["2019-07", undefined], []), null);
  assert.equal(likelyDay([], ["2019-07-04"]), null);
});

test("dateName formats days, months and missing dates", () => {
  assert.equal(dateName("2025-05-12"), "12 May 2025");
  assert.equal(dateName("2025-05-12", true), "12 May 2025");
  assert.equal(dateName("2026-12-28"), "28 December 2026");
  assert.equal(dateName("2026-12-28", true), "28 Dec 2026");
  assert.equal(dateName("2025-05"), "May 2025");
  assert.equal(dateName("2026-11", true), "Nov 2026");
  assert.equal(dateName("none"), "No date");
});

test("photos and videos are counted together", () => {
  assert.equal(amount(1, 0), "1 photo");
  assert.equal(amount(0, 0), "0 photos");
  assert.equal(amount(0, 2), "2 videos");
  assert.equal(amount(1200, 34), "1,234 photos and videos");
});

test("a video's length as players say it", () => {
  assert.equal(length(7), "0:07");
  assert.equal(length(754), "12:34");
  assert.equal(length(3723), "1:02:03");
});
