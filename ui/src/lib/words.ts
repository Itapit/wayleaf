// Dates and numbers in words.
import type { Shape } from "./api";

const day = (iso: string) => new Date(`${iso.slice(0, 10)}T12:00:00`);

/** Page shapes, by name and in a few words. */
export const shapes: Record<Shape, [string, string]> = {
  story: ["Story", "Day after day, photos in collages"],
  strip: ["Filmstrip", "Each day runs sideways"],
  wall: ["Postcard wall", "Photos pinned up side by side"],
  atlas: ["Map", "A map that follows the days"],
};

export function dates(start: string, end: string): string {
  const [a, b] = [day(start), day(end)];
  const f = (d: Date, o: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat("en-GB", o).format(d);
  if (start.slice(0, 10) === end.slice(0, 10)) return f(a, { day: "numeric", month: "long", year: "numeric" });
  if (a.getFullYear() !== b.getFullYear())
    return `${f(a, { day: "numeric", month: "short", year: "numeric" })} to ${f(b, { day: "numeric", month: "short", year: "numeric" })}`;
  if (a.getMonth() === b.getMonth())
    return `${a.getDate()} to ${f(b, { day: "numeric", month: "long", year: "numeric" })}`;
  return `${f(a, { day: "numeric", month: "short" })} to ${f(b, { day: "numeric", month: "short", year: "numeric" })}`;
}

export const weekday = (iso: string) =>
  new Intl.DateTimeFormat("en-GB", { weekday: "long", day: "numeric", month: "long" }).format(day(iso));

export const clock = (iso: string | null) => (iso ? iso.slice(11, 16) : "");

export function count(n: number, one: string, many = `${one}s`): string {
  return `${n.toLocaleString("en-GB")} ${n === 1 ? one : many}`;
}

export const megabytes = (bytes: number) => {
  const mb = bytes / 1e6;
  return mb >= 1000 ? `${(mb / 1000).toFixed(1)} GB` : `${mb < 10 ? mb.toFixed(1) : Math.round(mb)} MB`;
};
