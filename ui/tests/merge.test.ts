import assert from "node:assert/strict";
import { test } from "node:test";
import type { Day } from "../src/lib/api.ts";
import { takeCaptions } from "../src/lib/merge.ts";

type By = "you" | "local" | null;
const days = (...photos: [number, string, By][]) => [{ photos: photos.map(([id, caption, caption_by]) => ({ id, caption, caption_by })) }] as unknown as Day[];
const said = (d: Day[]) => d.flatMap((day) => day.photos.map((p) => [p.id, p.caption, p.caption_by]));

test("captions written meanwhile come in, and words typed meanwhile stay", () => {
  const base = days([1, "", null], [2, "", null], [3, "Old", "local"], [4, "Old", "local"]);
  const now = days([1, "Boats", "local"], [2, "Waves", "local"], [3, "New", "local"], [4, "New", "local"]);
  const mine = days([2, "Our first swim", "you"], [1, "", null], [3, "Old", "local"], [4, "", "you"], [5, "", null]);
  takeCaptions(base, now, mine);
  assert.deepEqual(said(mine), [
    [2, "Our first swim", "you"],
    [1, "Boats", "local"],
    [3, "New", "local"],
    // Taken away by the person.
    [4, "", "you"],
    // Added by the person, and not known to the app yet.
    [5, "", null],
  ]);
});
