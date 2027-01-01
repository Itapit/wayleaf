<script module lang="ts">
  /** Where each view of the photos was left: a photo, and how far past its row. */
  const left = new Map<string, { id: number; past: number }>();
  /** Open a view at a photo the next time it is shown. */
  export const startAt = (view: string, id: number) => left.set(view, { id, past: 0 });
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { hearts } from "../lib/albums.svelte";
  import { photo } from "../lib/app.svelte";
  import { markAt, place, rowAt, rowOf, type Group, type Mark } from "../lib/rows";
  import { clips } from "../lib/videos.svelte";
  import Clip from "./Clip.svelte";
  import Icon from "./Icon.svelte";
  import Rail from "./Rail.svelte";

  let {
    view,
    groups,
    ids,
    shapes,
    row,
    chosen,
    choosing,
    looking = false,
    marked = true,
    bar = 64,
    named,
    open,
    choose,
    now = $bindable(""),
  }: {
    /** What this is, to come back to the same place. */
    view: string;
    groups: Group[];
    ids: number[];
    shapes: number[];
    /** How high a row of photos should be. */
    row: number;
    chosen: ReadonlySet<number>;
    choosing: boolean;
    /** Only to look: nothing can be chosen. */
    looking?: boolean;
    /** A heart on the favourites. */
    marked?: boolean;
    /** Measured height of the sticky header above the grid. */
    bar?: number;
    /** What a photo is called, for those who don't see it. */
    named: (at: number) => string;
    open: (at: number) => void;
    /** From this photo up to, and without, that one. */
    choose: (from: number, to: number, yes: boolean) => void;
    /** The day or month at the top of the window, "2025-05-12", "2025-05" or "none". */
    now?: string;
  } = $props();

  let box: HTMLElement;
  let width = $state(0);
  let windowHeight = $state(innerHeight);
  /** How far the window is into the photos, in steps, so not every pixel draws. */
  let depth = $state(0);
  let exact = $state(0);
  /** Going by too fast to see: the pictures wait. */
  let rushing = $state(false);
  let slow = 0;

  const placed = $derived(
    width ? place(groups, shapes, { width, row, gap: 4, head: 42, between: 18, under: 18 }) : { rows: [], height: 0 },
  );
  const shown = $derived(
    placed.rows.length
      ? placed.rows.slice(rowAt(placed.rows, depth - 700), rowAt(placed.rows, depth + windowHeight + 900) + 1)
      : [],
  );
  const marks = $derived.by(() => {
    const out: Mark[] = [];
    for (const { top, heads } of placed.rows) {
      const key = heads[0]?.group.key;
      if (key && out.at(-1)?.key !== key) out.push({ key, top });
    }
    return out;
  });

  const start = () => box.getBoundingClientRect().top + scrollY - bar;
  /** The last mark that has reached the top; at the very end, the last one. */
  const current = $derived(markAt(marks, exact, windowHeight, placed.height));
  $effect(() => {
    now = marks[current]?.key ?? "";
  });

  function look() {
    const deep = scrollY - start();
    const moved = Math.abs(deep - exact);
    exact = deep;
    depth = Math.floor(deep / 100) * 100;
    if (moved > windowHeight * 1.5) {
      rushing = true;
      clearTimeout(slow);
      slow = window.setTimeout(() => (rushing = false), 120);
    }
  }

  /** Remember the place, by photo: rows change with the window and with new photos. */
  function scrolled() {
    // The page before this one was longer: that isn't the person scrolling.
    const first = placed.rows[rowAt(placed.rows, scrollY - start())];
    if (!first) return;
    look();
    if (exact < 40) left.delete(view);
    else left.set(view, { id: ids[first.tiles[0]!.at]!, past: exact - first.top });
  }

  $effect(() => {
    const { rows, height } = placed;
    untrack(() => {
      if (!rows.length) return;
      const was = left.get(view);
      const at = was ? ids.indexOf(was.id) : -1;
      const to = at < 0 ? undefined : rowOf(rows, at);
      // There is nowhere to scroll to before the page is that long.
      box.style.height = `${height}px`;
      if (was && to) scrollTo(0, start() + to.top + Math.min(was.past, to.photos + to.height));
      look();
    });
  });

  $effect(() => {
    // The browser would go to a height that now shows other photos.
    history.scrollRestoration = "manual";
    return () => {
      history.scrollRestoration = "auto";
      clearTimeout(slow);
    };
  });

  /** Bring a photo into the window, and put the keyboard on it. */
  export function show(at: number) {
    const to = rowOf(placed.rows, at);
    if (!to) return;
    const top = start() + to.top + to.photos;
    if (top < scrollY + 20 || top + to.height > scrollY + windowHeight - 80) scrollTo(0, top - (windowHeight - to.height) / 2);
    look();
    requestAnimationFrame(() => box.querySelector<HTMLElement>(`[data-at="${at}"]`)?.focus({ preventScroll: true }));
  }

  let last = -1;
  function pick(at: number, range: boolean) {
    const yes = !chosen.has(ids[at]!);
    if (range && last >= 0) choose(Math.min(at, last), Math.max(at, last) + 1, true);
    else choose(at, at + 1, yes);
    last = at;
  }
  $effect(() => {
    if (!choosing) last = -1;
  });

  function press(e: MouseEvent, at: number) {
    if (!looking && (choosing || e.shiftKey || e.ctrlKey || e.metaKey)) pick(at, e.shiftKey);
    else open(at);
  }

  function key(e: KeyboardEvent) {
    const from = Number((e.target as HTMLElement).dataset.at ?? NaN);
    if (Number.isNaN(from)) return;
    let to = from;
    if (e.key === "ArrowRight") to++;
    else if (e.key === "ArrowLeft") to--;
    else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      const here = rowOf(placed.rows, from)!;
      const other = placed.rows[placed.rows.indexOf(here) + (e.key === "ArrowDown" ? 1 : -1)];
      const x = here.tiles.find((t) => t.at === from)!.left;
      if (other) to = other.tiles.reduce((a, b) => (Math.abs(b.left - x) < Math.abs(a.left - x) ? b : a)).at;
    } else return;
    e.preventDefault();
    if (to !== from && to >= 0 && to < ids.length) show(to);
  }

  const has = (at: number) => chosen.has(ids[at]!);
  const whole = (g: Group) => {
    for (let at = g.from; at < g.to; at++) if (!has(at)) return false;
    return true;
  };
</script>

<svelte:window onscroll={scrolled} bind:innerHeight={windowHeight} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class={["photos", { choosing }]} bind:this={box} bind:clientWidth={width} style:height="{placed.height}px" onkeydown={key}>
  {#each shown as r (r.tiles[0]!.at)}
    {#each r.heads as { group, left, width } (group.key)}
      <div class="head" style:top="{r.top}px" style:left="{left}px" style:max-width="{width}px">
        <h2>{group.label}</h2>
        {#if !looking && (group.to - group.from > 1 || choosing)}
          <button class={["tick", { on: choosing && whole(group) }]} role="checkbox" aria-checked={choosing && whole(group)} aria-label="Choose all from {group.label}"
            onclick={() => choose(group.from, group.to, !whole(group))}><Icon name="check" size={14} /></button>
        {/if}
      </div>
    {/each}
    {#each r.tiles as t (t.at)}
      <div class={["tile", { on: has(t.at) }]} style:top="{r.top + r.photos}px" style:left="{t.left}px" style:width="{t.width}px" style:height="{r.height}px">
        <button class="photo" data-at={t.at} aria-label={named(t.at)} aria-pressed={choosing ? has(t.at) : undefined} onclick={(e) => press(e, t.at)}
          oncontextmenu={(e) => { if (!looking && (e as unknown as PointerEvent).pointerType === "touch") { e.preventDefault(); if (!has(t.at)) pick(t.at, false); } }}>
          {#if clips.has(ids[t.at]!)}<Clip id={ids[t.at]!} wait={rushing} />{:else if !rushing}<img src={photo(ids[t.at]!)} alt="" draggable="false" decoding="async" />{/if}
          {#if marked && hearts.has(ids[t.at]!)}<span class="heart"><Icon name="heart" size={18} filled /></span>{/if}
        </button>
        {#if !looking}
          <button class={["tick", { on: has(t.at) }]} tabindex="-1" role="checkbox" aria-checked={has(t.at)} aria-label="Choose {named(t.at)}" onclick={(e) => pick(t.at, e.shiftKey)}>
            <Icon name="check" size={14} />
          </button>
        {/if}
      </div>
    {/each}
  {/each}
</div>
<Rail {marks} at={current} top={bar + 12} height={placed.height} {windowHeight} depth={exact} go={(top) => scrollTo(0, start() + top)} />

<style>
  .photos {
    position: relative;
    overflow: clip;
    overflow-clip-margin: 6px;
  }
  .head {
    position: absolute;
    display: flex;
    align-items: center;
    gap: 0.5rem;
    height: 42px;
  }
  h2 {
    overflow: hidden;
    font-size: 0.975rem;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tile {
    position: absolute;
    background: var(--panel);
  }
  .photo {
    position: relative;
    display: block;
    width: 100%;
    height: 100%;
    padding: 0;
    overflow: hidden;
    border: 0;
    background: none;
    -webkit-touch-callout: none;
  }
  .photo:focus-visible {
    outline-offset: 1px;
    border-radius: 0;
  }
  .photo :global(img) {
    width: 100%;
    height: 100%;
    object-fit: cover;
    transition: transform 0.12s;
  }
  .tick {
    display: grid;
    flex: none;
    place-items: center;
    width: 1.5rem;
    height: 1.5rem;
    padding: 0;
    border: 2px solid var(--quiet);
    border-radius: 50%;
    background: var(--page);
    color: transparent;
    opacity: 0;
  }
  .tile .tick {
    position: absolute;
    top: 0.45rem;
    left: 0.45rem;
    border-color: #fff;
    background: rgb(20 30 25 / 0.35);
    box-shadow: 0 0 3px rgb(0 0 0 / 0.45);
  }
  .tick.on,
  .tile .tick.on {
    border-color: var(--leaf);
    background: var(--leaf);
    color: var(--on-leaf);
  }
  .choosing .tick,
  .head:hover .tick,
  .tile:hover .tick,
  .tick:focus-visible {
    opacity: 1;
  }
  .heart {
    position: absolute;
    bottom: 0.4rem;
    left: 0.45rem;
    color: #fff;
    filter: drop-shadow(0 0 2px rgb(0 0 0 / 0.6));
    line-height: 0;
  }
  .tile.on {
    background: var(--leaf-soft);
  }
  .tile.on :global(img) {
    transform: scale(0.88);
  }
  /* A finger has no hover: hold a photo to start choosing. */
  @media (hover: none) {
    .photos:not(.choosing) .tick {
      display: none;
    }
  }
</style>
