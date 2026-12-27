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

export const clock = (iso: string | null) => (iso ? iso.slice(11, 16) : "");

export function count(n: number, one: string, many = `${one}s`): string {
  return `${n.toLocaleString("en-GB")} ${n === 1 ? one : many}`;
}

export const megabytes = (bytes: number) => `${(bytes / 1e6).toFixed(bytes < 1e7 ? 1 : 0)} MB`;
