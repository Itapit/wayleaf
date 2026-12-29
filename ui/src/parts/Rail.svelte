<script lang="ts">
  // The years beside the photos: press or drag to go to a day or month.
  import { markAt, type Mark } from "../lib/rows";
  import { dateName } from "../lib/words";

  let {
    marks,
    at,
    top = 80,
    height,
    windowHeight,
    depth,
    go,
  }: { marks: Mark[]; at: number; top?: number; height: number; windowHeight: number; depth: number; go: (top: number) => void } = $props();

  let track = $state<HTMLElement>();
  let long = $state(0);
  let pointer = $state<number | null>(null);
  let dragging = $state(false);
  let moving = $state(false);
  let still = 0;

  const byDay = $derived(marks.some((m) => /^\d{4}-\d{2}-\d{2}$/.test(m.key)));
  const most = $derived(Math.max(1, height - windowHeight * 0.6));
  const share = (top: number) => Math.min(1, Math.max(0, top / most));
  const years = $derived.by(() => {
    const out: { year: string; y: number }[] = [];
    let before = "";
    for (const { key, top } of marks) {
      const year = key.slice(0, 4);
      const y = share(top) * long;
      if (year !== before && /^\d/.test(year) && (!out.length || y - out.at(-1)!.y >= 24)) out.push({ year, y });
      before = year;
    }
    return out;
  });
  /** A dot for each mark, where they aren't too close. */
  const dots = $derived.by(() => {
    const out: number[] = [];
    for (const { top } of marks) {
      const y = share(top) * long;
      if (y - (out.at(-1) ?? -9) >= 9 && years.every((s) => Math.abs(s.y - y) > 13)) out.push(y);
    }
    return out;
  });
  const target = $derived(pointer === null || !long ? null : (pointer / long) * most);
  const under = $derived(target === null ? null : (marks[markAt(marks, target, windowHeight, height)] ?? null));
  const bubbleTop = $derived(pointer === null ? 0 : long >= 36 ? Math.min(long - 18, Math.max(18, pointer)) : pointer);

  $effect(() => {
    void depth;
    moving = true;
    clearTimeout(still);
    still = window.setTimeout(() => (moving = false), 1200);
    return () => clearTimeout(still);
  });

  const where = (e: PointerEvent) => Math.min(long, Math.max(0, e.clientY - track!.getBoundingClientRect().top));
  function down(e: PointerEvent) {
    if (e.button || !long) return;
    track!.setPointerCapture(e.pointerId);
    dragging = true;
    pointer = where(e);
    go((pointer / long) * most);
  }
  function move(e: PointerEvent) {
    if (!long || (!dragging && e.pointerType !== "mouse")) return;
    pointer = where(e);
    if (dragging) go((pointer / long) * most);
  }
  function up() {
    dragging = false;
    pointer = null;
  }
  function key(e: KeyboardEvent) {
    const year = (i: number) => marks[i]?.key.slice(0, 4);
    let to = at;
    if (e.key === "ArrowDown" || e.key === "ArrowRight") to++;
    else if (e.key === "ArrowUp" || e.key === "ArrowLeft") to--;
    else if (e.key === "PageDown") while (to < marks.length && year(to) === year(at)) to++;
    else if (e.key === "PageUp") to = marks.findIndex((_, i) => year(i) === year(Math.max(0, marks.findIndex((__, j) => year(j) === year(at)) - 1)));
    else if (e.key === "Home") to = 0;
    else if (e.key === "End") to = marks.length - 1;
    else return;
    e.preventDefault();
    go(marks[Math.min(marks.length - 1, Math.max(0, to))]!.top);
  }
</script>

{#if marks.length > 1 && height > windowHeight * 1.5}
  <div class={["rail", { live: moving || dragging, dragging }]} style:top="{top}px" bind:this={track} bind:clientHeight={long} role="slider" tabindex="0" aria-orientation="vertical"
    aria-label={byDay ? "Go to a day" : "Go to a month"} aria-valuemin={0} aria-valuemax={marks.length - 1} aria-valuenow={at} aria-valuetext={dateName(marks[at]?.key ?? "")}
    onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} onpointerleave={() => !dragging && (pointer = null)} onkeydown={key}>
    {#each years as { year, y } (year)}<span class="year" style:top="{y}px">{year}</span>{/each}
    {#each dots as y (y)}<span class="dot" style:top="{y}px"></span>{/each}
    <span class="here" style:top="{share(depth) * long}px"></span>
    {#if under}<span class="bubble" style:top="{bubbleTop}px">{dateName(under.key)}</span>{/if}
  </div>
{/if}

<style>
  .rail {
    position: fixed;
    z-index: 15;
    top: 5rem;
    right: 0;
    bottom: 1.25rem;
    width: 3.75rem;
    cursor: pointer;
    touch-action: none;
    user-select: none;
  }
  .rail:focus-visible {
    outline-offset: -3px;
  }
  .year {
    position: absolute;
    right: 0.75rem;
    color: var(--quiet);
    font-size: 0.8125rem;
    transform: translateY(-50%);
  }
  .dot {
    position: absolute;
    right: 1.4rem;
    width: 4px;
    height: 4px;
    border-radius: 50%;
    background: var(--line);
    transform: translateY(-50%);
  }
  .here {
    position: absolute;
    right: 0;
    width: 0.6rem;
    height: 3px;
    border-radius: 3px 0 0 3px;
    background: var(--leaf);
    transform: translateY(-50%);
  }
  .bubble {
    position: absolute;
    right: 100%;
    padding: 0.35rem 0.8rem;
    border-radius: 999px;
    background: var(--ink);
    color: var(--page);
    font-size: 0.9rem;
    white-space: nowrap;
    transform: translateY(-50%);
    pointer-events: none;
  }
  /* On a phone the photos have the whole width; a handle comes while they move. */
  @media (max-width: 40rem) {
    .rail {
      bottom: calc(1rem + var(--foot, 0px));
      width: 2.75rem;
      opacity: 0;
      pointer-events: none;
      transition: opacity 0.2s;
    }
    .rail.live {
      opacity: 1;
    }
    .year,
    .dot {
      display: none;
    }
    .dragging .year {
      display: block;
      padding: 0.1rem 0.5rem;
      border-radius: 999px;
      background: var(--page);
      box-shadow: var(--shade);
    }
    .here {
      right: -0.4rem;
      width: 2.6rem;
      height: 3rem;
      border-radius: 999px 0 0 999px;
      background: var(--ink) url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='20' height='20' viewBox='0 0 24 24' fill='none' stroke='white' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M8 9.500l4-4 4 4M8 14.500l4 4 4-4'/%3E%3C/svg%3E") no-repeat 0.6rem center;
      box-shadow: var(--shade);
    }
    .live .here {
      pointer-events: auto;
    }
    .bubble {
      right: calc(100% + 1rem);
    }
  }
</style>
