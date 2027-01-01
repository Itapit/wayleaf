// The part of a video that a site plays. The same as `Cut` in src/trips/mod.rs.
import type { Cut } from "./api";

export const LONGEST = 60_000;
export const SHORTEST = 1000;
const USUAL = 12_000;

/** What is played until someone chooses, of a video this long (0 when nobody knows). */
export function part(of: number, chosen?: Cut): Cut {
  if (chosen) return { from: chosen.from, to: of ? Math.min(chosen.to, of) : chosen.to };
  if (of > 0 && of <= USUAL * 1.25) return { from: 0, to: of };
  const from = Math.min(Math.trunc(of / 5), Math.max(0, of - USUAL));
  return { from, to: from + USUAL };
}

/** Another start: the end comes along when it has to. */
export function startAt(from: number, { to }: Cut, of: number): Cut {
  from = Math.round(Math.max(0, Math.min(from, of - SHORTEST)));
  return { from, to: Math.round(Math.min(of, Math.max(from + SHORTEST, Math.min(to, from + LONGEST)))) };
}

/** Another end: the start comes along when it has to. */
export function endAt(to: number, { from }: Cut, of: number): Cut {
  to = Math.round(Math.min(of, Math.max(to, Math.min(SHORTEST, of))));
  return { from: Math.round(Math.max(0, to - LONGEST, Math.min(from, to - SHORTEST))), to };
}

/** For a label: never "0:00". */
export const seconds = ({ from, to }: Cut) => Math.max(1, Math.round((to - from) / 1000));
