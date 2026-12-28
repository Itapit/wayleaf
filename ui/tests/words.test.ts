import assert from "node:assert/strict";
import { test } from "node:test";
import { likelyDay } from "../src/lib/words.ts";

test("the folder's month is offered first for photos without a date", () => {
  assert.equal(likelyDay(["2019-07", "2019-07"], []), "2019-07-01");
  assert.equal(likelyDay(["2019-07"], ["2019-06-30", "2019-07-04", "2019-07-05"]), "2019-07-04");
  // From two months, or some with no clue: nothing to go by.
  assert.equal(likelyDay(["2019-07", "2019-08"], []), null);
  assert.equal(likelyDay(["2019-07", undefined], []), null);
  assert.equal(likelyDay([], ["2019-07-04"]), null);
});
