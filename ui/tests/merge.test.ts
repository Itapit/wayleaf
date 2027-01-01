import assert from "node:assert/strict";
import { test } from "node:test";
import type { Day } from "../src/lib/api.ts";
import { takeCaptions, takeWords } from "../src/lib/merge.ts";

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

test("headlines and the line about it come in, unless the person wrote there", () => {
  const day = (date: string, title: string, yours = false, headline = false) => ({ date, title, yours, headline, text: "", photos: [] });
  const base = { twist: undefined, days: [day("1", "Chania"), day("2", "Chania"), day("3", "Kissamos")] };
  const now = { twist: "The cats had other plans", days: [day("1", "Shells in every pocket", false, true), day("2", "A slow lunch", false, true), day("3", "Kissamos")] };
  const mine = { twist: undefined as string | undefined, days: [day("1", "Chania"), day("2", "Mum's birthday", true), day("3", "Kissamos")] };
  takeWords(base, now, mine);
  assert.deepEqual(mine.days.map((d) => [d.title, d.headline]), [["Shells in every pocket", true], ["Mum's birthday", false], ["Kissamos", false]]);
  assert.equal(mine.twist, "The cats had other plans");
  takeWords({ ...base, twist: "Old" }, { ...now, twist: "New" }, Object.assign(mine, { twist: "Ours" }));
  assert.equal(mine.twist, "Ours");
});
