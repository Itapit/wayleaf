// Dates and numbers in words.

const day = (iso: string) => new Date(`${iso.slice(0, 10)}T12:00:00`);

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

const dayFull = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long", year: "numeric" });
const dayShort = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric" });
const monthFull = new Intl.DateTimeFormat("en-GB", { month: "long", year: "numeric" });
const monthShort = new Intl.DateTimeFormat("en-GB", { month: "short", year: "numeric" });

/** "2026-07" as "July 2026". Anything else has no date. */
export const monthName = (month: string, short = false) =>
  /^\d{4}-\d{2}/.test(month)
    ? (short ? monthShort : monthFull).format(day(`${month.slice(0, 7)}-01`))
    : "No date";

/** "2025-05-12" as "12 May 2025", "2025-05" as "May 2025", anything else as "No date". */
export const dateName = (key: string, short = false) =>
  /^\d{4}-\d{2}-\d{2}$/.test(key)
    ? (short ? dayShort : dayFull).format(day(key))
    : monthName(key, short);

/** A day as a heading: no year when it is this one. */
export function dayName(iso: string, today = new Date()): string {
  const at = day(iso);
  const year = at.getFullYear() === today.getFullYear() ? undefined : "numeric";
  return new Intl.DateTimeFormat("en-GB", { weekday: "short", day: "numeric", month: "short", year }).format(at);
}

/** "03-14" as "14 March". */
export const birthday = (monthDay: string) =>
  new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long" }).format(day(`2000-${monthDay}`));

export const clock = (iso: string | null) => (iso ? iso.slice(11, 16) : "");

export function count(n: number, one: string, many = `${one}s`): string {
  return `${n.toLocaleString("en-GB")} ${n === 1 ? one : many}`;
}

/** "12 photos", "1 video", or "14 photos and videos". */
export const amount = (photos: number, videos: number) =>
  photos && videos ? `${(photos + videos).toLocaleString("en-GB")} photos and videos` : videos ? count(videos, "video") : count(photos, "photo");

/** How long a video is, as players say it: "0:12", "1:02:03". */
export function length(seconds: number): string {
  const two = (n: number) => String(n).padStart(2, "0");
  const [h, m, s] = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, Math.floor(seconds) % 60];
  return h ? `${h}:${two(m)}:${two(s)}` : `${m}:${two(s)}`;
}

export const megabytes = (bytes: number) => {
  const mb = bytes / 1e6;
  return mb >= 1000 ? `${(mb / 1000).toFixed(1)} GB` : `${mb < 10 ? mb.toFixed(1) : Math.round(mb)} MB`;
};

export function looked(iso: string | null): string {
  if (!iso) return "Not checked yet";
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) return "Not checked yet";
  const mins = Math.round((Date.now() - at.getTime()) / 60_000);
  if (mins <= 1) return "Just now";
  if (mins < 60) return `${mins} minutes ago`;
  const now = new Date();
  if (at.toDateString() === now.toDateString()) {
    return `Today at ${new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" }).format(at)}`;
  }
  return new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long", year: "numeric" }).format(at);
}

/** A day and time in this computer's own time: "28 December 2026 at 10:01". */
export const moment = (local: string) =>
  `${new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long", year: "numeric" }).format(day(local))} at ${local.slice(11, 16)}`;

/**
 * The day to offer for photos without a date: where they are from one month's
 * folder, a trip day in that month or its first day.
 */
export function likelyDay(folders: (string | undefined)[], tripDays: string[]): string | null {
  const [month, ...others] = new Set(folders);
  if (!month || others.length) return null;
  return tripDays.find((d) => d.startsWith(month)) ?? `${month}-01`;
}
