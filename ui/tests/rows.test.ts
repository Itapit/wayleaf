import assert from "node:assert/strict";
import { test } from "node:test";
import { markAt, place, rowAt, rowOf, type Group, type Mark } from "../src/lib/rows.ts";

const look = { width: 1000, row: 200, gap: 4, head: 40, between: 20, under: 24 };
const days = (...counts: number[]) => {
  let from = 0;
  return counts.map((n, i): Group => ({ key: `${i}`, label: `${i}`, from, to: (from += n) }));
};
const shapes = (n: number) => Array.from({ length: n }, (_, i) => [150, 75, 100, 178, 1000, 10][i % 6]!);

test("every photo has one place, in order, and stays inside the page", () => {
  const groups = days(1, 2, 0, 50, 1, 1, 7, 300, 3);
  const { rows, height } = place(groups, shapes(365), look);
  assert.deepEqual(rows.flatMap((r) => r.tiles.map((t) => t.at)), Array.from({ length: 365 }, (_, i) => i));
  assert.equal(rows.flatMap((r) => r.heads).length, 8, "an empty day has no heading");
  let below = 0;
  for (const row of rows) {
    assert.ok(row.top >= below - 0.01, "rows don't cover each other");
    below = row.top + row.photos + row.height;
    for (const [i, tile] of row.tiles.entries()) {
      assert.ok(tile.left + tile.width <= look.width + 0.01);
      const next = row.tiles[i + 1];
      if (next) assert.ok(next.left >= tile.left + tile.width + look.gap - 0.01);
    }
  }
  assert.ok(height >= below);
});

test("small days share a row, and full rows fill the page", () => {
  const { rows } = place(days(1, 1, 30), Array(32).fill(150), look);
  assert.equal(rows[0]!.heads.length, 2);
  const full = rows[1]!.tiles.at(-1)!;
  assert.ok(Math.abs(full.left + full.width - look.width) < 0.01);

  const byMonth: Group[] = [
    { key: "2026-09-20", label: "20 Sep", from: 0, to: 1 },
    { key: "2026-07-31", label: "31 Jul", from: 1, to: 2 },
    { key: "2026-07-29", label: "29 Jul", from: 2, to: 3 },
    { key: "none", label: "No date", from: 3, to: 4 },
  ];
  const split = place(byMonth, [150, 150, 150, 150], look).rows;
  assert.equal(split.length, 3);
  assert.deepEqual(split.map((r) => r.heads.map((h) => h.group.key)), [
    ["2026-09-20"],
    ["2026-07-31", "2026-07-29"],
    ["none"],
  ]);
});

test("finds rows by height and by photo", () => {
  const { rows } = place(days(5, 80, 5), shapes(90), look);
  for (const at of [0, 4, 5, 60, 89]) assert.ok(rowOf(rows, at)!.tiles.some((t) => t.at === at));
  for (const [i, row] of rows.entries()) assert.equal(rowAt(rows, row.top + row.photos + 1), i);
  assert.equal(rowAt(rows, 1e9), rows.length - 1);
});

test("finds the active day mark across scroll depths and clamps ends", () => {
  assert.equal(markAt([], 0, 700, 1000), 0);
  assert.equal(markAt([{ key: "2025-05-12", top: 0 }], 500, 700, 1000), 0);

  let from = 0;
  const may = Array.from({ length: 25 }, (_, i): Group => ({
    key: `2025-05-${String(25 - i).padStart(2, "0")}`,
    label: `Day ${25 - i}`,
    from,
    to: (from += 80),
  }));
  const { rows, height } = place(may, shapes(2000), look);
  const marks: Mark[] = [];
  for (const { top, heads } of rows) {
    const key = heads[0]?.group.key;
    if (key && marks.at(-1)?.key !== key) marks.push({ key, top });
  }
  assert.equal(marks.length, 25);
  for (let i = 1; i < marks.length; i++) assert.ok(marks[i]!.top > marks[i - 1]!.top);
  assert.equal(markAt(marks, 0, 700, height), 0);
  assert.equal(markAt(marks, marks[10]!.top - 21, 700, height), 9);
  assert.equal(markAt(marks, marks[10]!.top - 20, 700, height), 10);
  assert.equal(markAt(marks, marks[10]!.top, 700, height), 10);
  assert.equal(markAt(marks, height - 700, 700, height), 24);
  assert.equal(markAt(marks, height, 700, height), 24);
});

test("25,000 photos are placed in a moment", () => {
  const groups = days(...Array.from({ length: 2500 }, (_, i) => (i * 7) % 20));
  const all = groups.at(-1)!.to;
  const began = performance.now();
  place(groups, shapes(all), look);
  assert.ok(performance.now() - began < 200);
});
