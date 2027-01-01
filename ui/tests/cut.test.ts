import assert from "node:assert/strict";
import { test } from "node:test";
import { endAt, part, seconds, startAt } from "../src/lib/cut.ts";

test("what plays until someone chooses is what the site has", () => {
  // The same numbers as in the test in src/trips/mod.rs.
  assert.deepEqual(part(8000), { from: 0, to: 8000 });
  assert.deepEqual(part(15_000), { from: 0, to: 15_000 });
  assert.deepEqual(part(16_000), { from: 3200, to: 15_200 });
  assert.deepEqual(part(100_000), { from: 20_000, to: 32_000 });
  assert.deepEqual(part(0), { from: 0, to: 12_000 });
  assert.deepEqual(part(8000, { from: 1000, to: 3000 }), { from: 1000, to: 3000 });
});

test("the ends of a part push each other, and stay in the video", () => {
  const long = { from: 10_000, to: 50_000 };
  assert.deepEqual(startAt(20_000, long, 200_000), { from: 20_000, to: 50_000 });
  assert.deepEqual(startAt(49_900, long, 200_000), { from: 49_900, to: 50_900 });
  assert.deepEqual(startAt(200_000, long, 200_000), { from: 199_000, to: 200_000 });
  assert.deepEqual(endAt(90_000, long, 200_000), { from: 30_000, to: 90_000 });
  assert.deepEqual(endAt(5000, long, 200_000), { from: 4000, to: 5000 });
  assert.deepEqual(endAt(0, long, 200_000), { from: 0, to: 1000 });
  assert.deepEqual(startAt(300, { from: 0, to: 700 }, 700), { from: 0, to: 700 });
  assert.equal(seconds({ from: 0, to: 300 }), 1);
});
