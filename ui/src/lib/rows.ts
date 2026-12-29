// Where every photo of the gallery goes. All of them are placed at once, so
// the page has its full height and only what is on screen has to be drawn.

/** A stretch of photos under one heading: a day, or a month. */
export interface Group {
  key: string;
  label: string;
  /** Its photos: from this one up to, and without, that one. */
  from: number;
  to: number;
}

export interface Tile {
  /** Which photo, counted from the newest. */
  at: number;
  left: number;
  width: number;
}

export interface Head {
  group: Group;
  left: number;
  width: number;
}

export interface Row {
  top: number;
  /** Where the photos start, under the headings. */
  photos: number;
  height: number;
  heads: Head[];
  tiles: Tile[];
}

export interface Look {
  /** The page's width, and how high a row should be. */
  width: number;
  row: number;
  gap: number;
  /** Room for a heading. */
  head: number;
  /** Room between days that share a row, and under each row of days. */
  between: number;
  under: number;
}

/** A panorama or a long screenshot is cut to this, in the gallery only. */
const shaped = (shape: number) => Math.min(2.4, Math.max(0.55, shape / 100));

export function place(groups: Group[], shapes: ArrayLike<number>, look: Look): { rows: Row[]; height: number } {
  const { width, row, gap, head, between, under } = look;
  const rows: Row[] = [];
  let top = 0;

  /** Small days that share a row. */
  let shared: { group: Group; width: number }[] = [];
  let used = 0;
  const flush = () => {
    if (!shared.length) return;
    // Only photos grow, not the room between them.
    const fixed = shared.reduce((n, s) => n + (s.group.to - s.group.from - 1) * gap, (shared.length - 1) * between);
    const pictures = shared.reduce((n, s) => n + sum(s.group), 0) * row;
    const grow = Math.max(1, Math.min(1.25, (width - fixed) / pictures));
    const heads: Head[] = [];
    const tiles: Tile[] = [];
    let left = 0;
    for (const { group, width: least } of shared) {
      const start = left;
      for (let at = group.from; at < group.to; at++) {
        const w = shaped(shapes[at]!) * row * grow;
        tiles.push({ at, left, width: w });
        left += w + gap;
      }
      left = Math.max(left - gap, start + least);
      heads.push({ group, left: start, width: left - start });
      left += between;
    }
    rows.push({ top, photos: head, height: row * grow, heads, tiles });
    top += head + row * grow + under;
    shared = [];
    used = 0;
  };
  const sum = (group: Group) => {
    let n = 0;
    for (let at = group.from; at < group.to; at++) n += shaped(shapes[at]!);
    return n;
  };

  /** The month of a day key ("2026-07-31" -> "2026-07"), or null for months/no-date. */
  const dayMonth = (key: string) => (/^\d{4}-\d{2}-\d{2}$/.test(key) ? key.slice(0, 7) : null);

  /** A heading needs some room, also over one upright photo. */
  const least = Math.min(width, 116);
  for (const group of groups) {
    const count = group.to - group.from;
    if (!count) continue;
    const natural = count > 40 ? Infinity : sum(group) * row + (count - 1) * gap;
    const wide = Math.max(least, natural);
    if (wide <= width) {
      if (shared.length && (used + between + wide > width || dayMonth(shared[0]!.group.key) !== dayMonth(group.key))) flush();
      used += (shared.length ? between : 0) + wide;
      shared.push({ group, width: natural < least ? least : 0 });
      continue;
    }
    flush();
    let line: number[] = [];
    let across = 0;
    let first = true;
    const end = (last: boolean) => {
      const room = width - (line.length - 1) * gap;
      const height = last ? Math.min(row, room / across) : room / across;
      const tiles: Tile[] = [];
      let left = 0;
      for (const at of line) {
        const w = shaped(shapes[at]!) * height;
        tiles.push({ at, left, width: w });
        left += w + gap;
      }
      const photos = first ? head : 0;
      rows.push({ top, photos, height, heads: first ? [{ group, left: 0, width }] : [], tiles });
      top += photos + height + (last ? under : gap);
      first = false;
      line = [];
      across = 0;
    };
    for (let at = group.from; at < group.to; at++) {
      line.push(at);
      across += shaped(shapes[at]!);
      if (at === group.to - 1) end(across * row + (line.length - 1) * gap < width);
      else if (across * row + (line.length - 1) * gap >= width) end(false);
    }
    // A full last row ends the day too.
    const last = rows.at(-1)!;
    top = last.top + last.photos + last.height + under;
  }
  flush();
  return { rows, height: top };
}

/** The first row that reaches below this height. */
export function rowAt(rows: Row[], height: number): number {
  let [low, high] = [0, rows.length];
  while (low < high) {
    const middle = (low + high) >> 1;
    const row = rows[middle]!;
    if (row.top + row.photos + row.height < height) low = middle + 1;
    else high = middle;
  }
  return Math.min(low, Math.max(0, rows.length - 1));
}

/** The row that shows a photo. Photos and rows are in the same order. */
export function rowOf(rows: Row[], at: number): Row | undefined {
  let [low, high] = [0, rows.length];
  while (low < high) {
    const middle = (low + high) >> 1;
    if (rows[middle]!.tiles.at(-1)!.at < at) low = middle + 1;
    else high = middle;
  }
  return rows[low];
}

export interface Mark {
  key: string;
  top: number;
}

/** The last mark at or above this scroll depth (or the last one at the very bottom). */
export function markAt(marks: Mark[], depth: number, windowHeight: number, height: number): number {
  if (marks.length <= 1) return 0;
  if (depth + windowHeight >= height) return marks.length - 1;
  const target = depth + 20;
  let [low, high] = [0, marks.length];
  while (low < high) {
    const middle = (low + high) >> 1;
    if (marks[middle]!.top <= target) low = middle + 1;
    else high = middle;
  }
  return Math.max(0, low - 1);
}
