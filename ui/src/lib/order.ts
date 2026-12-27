// Moving photos about. Kept apart from the page so it can be tested.
import type { Crop, Day } from "./api";

export interface Spot {
  day: number;
  /** The photo goes in front of the one here now. */
  index: number;
}

/** Move a photo to another place, in its day or another. */
export function move(days: Day[], from: Spot, to: Spot): Spot {
  const [photo] = days[from.day]!.photos.splice(from.index, 1);
  if (!photo) return from;
  // Taking it out moved everything after it up by one.
  const index = to.day === from.day && to.index > from.index ? to.index - 1 : to.index;
  const target = days[to.day]!.photos;
  const at = Math.max(0, Math.min(index, target.length));
  target.splice(at, 0, photo);
  return { day: to.day, index: at };
}

export function find(days: Day[], id: number): Spot | null {
  for (let day = 0; day < days.length; day++) {
    const index = days[day]!.photos.findIndex((p) => p.id === id);
    if (index >= 0) return { day, index };
  }
  return null;
}

/** Change a crop by dragging one of its corners or the whole of it. */
export function drag(crop: Crop, part: string, dx: number, dy: number, least = 0.1): Crop {
  let { x, y, w, h } = crop;
  if (part === "all") {
    x = Math.min(Math.max(0, x + dx), 1 - w);
    y = Math.min(Math.max(0, y + dy), 1 - h);
    return { x, y, w, h };
  }
  let [right, bottom] = [x + w, y + h];
  if (part.includes("w")) x = Math.min(Math.max(0, x + dx), right - least);
  if (part.includes("e")) right = Math.max(Math.min(1, right + dx), x + least);
  if (part.includes("n")) y = Math.min(Math.max(0, y + dy), bottom - least);
  if (part.includes("s")) bottom = Math.max(Math.min(1, bottom + dy), y + least);
  return { x, y, w: right - x, h: bottom - y };
}

/** The biggest part of a photo with a given shape, around the middle of `crop`. */
export function shape(crop: Crop, photoAspect: number, aspect: number): Crop {
  const ratio = aspect / photoAspect;
  const w = ratio >= 1 ? 1 : ratio;
  const h = ratio >= 1 ? 1 / ratio : 1;
  const [cx, cy] = [crop.x + crop.w / 2, crop.y + crop.h / 2];
  return { x: Math.min(Math.max(0, cx - w / 2), 1 - w), y: Math.min(Math.max(0, cy - h / 2), 1 - h), w, h };
}
