// Wayleaf writes captions and headlines while the person changes other things in the same trip.
import type { Day, Trip, TripPhoto } from "./api";

type Days = Pick<Day, "photos">[];
type Said = Pick<TripPhoto, "caption" | "caption_by">;

const byId = (days: Days) => new Map(days.flatMap((d) => d.photos).map((p) => [p.id, p] as const));
const same = (a: Said, b: Said) => a.caption === b.caption && (a.caption_by ?? null) === (b.caption_by ?? null);

/** Put the captions that changed from `base` to `now` into `mine`, except where `mine` has other words already. */
export function takeCaptions(base: Days, now: Days, mine: Days) {
  const [before, after] = [byId(base), byId(now)];
  for (const p of mine.flatMap((d) => d.photos)) {
    const [was, is] = [before.get(p.id), after.get(p.id)];
    if (was && is && !same(was, is) && same(was, p)) [p.caption, p.caption_by] = [is.caption, is.caption_by];
  }
}

type Told = { days: Day[] } & Pick<Trip, "twist">;

/** The same for everything Wayleaf writes: captions, the days' headlines, and the line about what kept turning up. */
export function takeWords(base: Told, now: Told, mine: Told) {
  takeCaptions(base.days, now.days, mine.days);
  if (now.twist !== base.twist && mine.twist === base.twist) mine.twist = now.twist;
  mine.days.forEach((day, i) => {
    const [was, is] = [base.days[i], now.days[i]];
    if (!was || !is || was.date !== day.date || is.date !== day.date) return;
    if (is.title !== was.title && day.title === was.title && !day.yours) [day.title, day.headline] = [is.title, is.headline];
  });
}
