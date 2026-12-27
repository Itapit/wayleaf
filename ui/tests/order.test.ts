import assert from "node:assert/strict";
import { test } from "node:test";
import type { Day } from "../src/lib/api.ts";
import { drag, find, move, shape } from "../src/lib/order.ts";

const days = (...ids: number[][]) => ids.map((day) => ({ photos: day.map((id) => ({ id })) })) as unknown as Day[];
const ids = (d: Day[]) => d.map((day) => day.photos.map((p) => p.id));

test("a photo moves within its day", () => {
  const d = days([1, 2, 3, 4]);
  assert.deepEqual(move(d, { day: 0, index: 0 }, { day: 0, index: 3 }), { day: 0, index: 2 });
  assert.deepEqual(ids(d), [[2, 3, 1, 4]]);
  move(d, { day: 0, index: 3 }, { day: 0, index: 0 });
  assert.deepEqual(ids(d), [[4, 2, 3, 1]]);
  move(d, { day: 0, index: 1 }, { day: 0, index: 1 });
  assert.deepEqual(ids(d), [[4, 2, 3, 1]]);
});

test("a photo moves to another day, even an empty one", () => {
  const d = days([1, 2], []);
  move(d, { day: 0, index: 1 }, { day: 1, index: 5 });
  assert.deepEqual(ids(d), [[1], [2]]);
  assert.deepEqual(find(d, 2), { day: 1, index: 0 });
  assert.equal(find(d, 9), null);
});

test("a crop never leaves the photo or turns inside out", () => {
  const half = { x: 0.25, y: 0.25, w: 0.5, h: 0.5 };
  assert.deepEqual(drag(half, "all", 9, -9), { x: 0.5, y: 0, w: 0.5, h: 0.5 });
  assert.deepEqual(drag(half, "se", 9, 9), { x: 0.25, y: 0.25, w: 0.75, h: 0.75 });
  const small = drag(half, "nw", 9, 9);
  assert.ok(Math.abs(small.w - 0.1) < 1e-9 && Math.abs(small.h - 0.1) < 1e-9);
});

test("a square from a wide photo is as high as the photo", () => {
  assert.deepEqual(shape({ x: 0, y: 0, w: 1, h: 1 }, 2, 1), { x: 0.25, y: 0, w: 0.5, h: 1 });
  assert.deepEqual(shape({ x: 0, y: 0, w: 0.2, h: 1 }, 2, 1), { x: 0, y: 0, w: 0.5, h: 1 });
});
