<script module lang="ts">
  import type { GalleryDay } from "../lib/api";
  type By = "days" | "months" | "years";
  // Kept while other pages are open, so coming back shows it at once.
  let by = $state<By>("days");
  let days = $state.raw<GalleryDay[] | null>(null);
  let of = "";
</script>

<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import { ask, type Trip } from "../lib/api";
  import { app, libraryJob, link } from "../lib/app.svelte";
  import type { Group } from "../lib/rows";
  import { count, dates, dayName, monthName } from "../lib/words";
  import Dialog from "../parts/Dialog.svelte";
  import Icon from "../parts/Icon.svelte";
  import Months from "../parts/Months.svelte";
  import PhotoGrid, { startAt } from "../parts/PhotoGrid.svelte";
  import Viewer from "../parts/Viewer.svelte";
  import Working from "../parts/Working.svelte";

  const work = $derived(libraryJob());
  const ids = $derived((days ?? []).flatMap((d) => d.ids));
  const shapes = $derived((days ?? []).flatMap((d) => d.shapes));
  const byDay = $derived.by(() => {
    let from = 0;
    return (days ?? []).map((d): Group => ({
      key: d.day ?? "none",
      label: d.day ? dayName(d.day) : "No date",
      from,
      to: (from += d.ids.length),
    }));
  });
  const byMonth = $derived.by(() => {
    const out: Group[] = [];
    for (const d of byDay) {
      const key = d.key.slice(0, 7);
      const last = out.at(-1);
      if (last?.key === key) last.to = d.to;
      else out.push({ key, label: monthName(key), from: d.from, to: d.to });
    }
    return out;
  });

  // Photo numbers mean nothing in another folder.
  $effect.pre(() => {
    const library = app.state?.library?.id ?? "";
    if (library !== of) [days, of] = [null, library];
  });
  let had = "";
  let loads = 0;
  async function load() {
    const mine = ++loads;
    const now = await app.attempt(() => ask<GalleryDay[]>("gallery"));
    // An answer from before can come after a newer one.
    if (!now || mine !== loads) return;
    const text = JSON.stringify(now);
    if (text !== had) days = now;
    had = text;
  }
  $effect(() => {
    void app.state;
    void load();
  });
  // The first time, photos come in while they are read.
  const reading = $derived(work?.kind === "scan" || work?.kind === "import");
  $effect(() => {
    if (!reading) return;
    const timer = setInterval(load, ids.length ? 8000 : 2000);
    return () => clearInterval(timer);
  });

  let small = $state(innerWidth <= 640);
  let grid = $state<PhotoGrid>();
  let now = $state("");
  const day = (at: number) => byDay.find((g) => at < g.to)!;
  const named = (at: number) => {
    const { key } = day(at);
    return key === "none" ? "Photo without a date" : `Photo from ${dates(key, key)}`;
  };

  // The photo that is open is in the address, so Back closes it.
  const asked = () => Number(location.hash.match(/^#photo-(\d+)$/)?.[1] ?? NaN);
  let opened = $state(asked());
  let pushed = false;
  const at = $derived(Number.isNaN(opened) ? -1 : ids.indexOf(opened));
  function open(index: number) {
    history.pushState(null, "", `#photo-${ids[index]}`);
    pushed = true;
    opened = ids[index]!;
  }
  function move(index: number) {
    history.replaceState(null, "", `#photo-${ids[index]}`);
    opened = ids[index]!;
  }
  function close() {
    if (pushed) history.back();
    else {
      history.replaceState(null, "", location.pathname);
      shut();
    }
  }
  /** Back among the others, at the one that was open. */
  function shut() {
    const last = at;
    pushed = false;
    opened = NaN;
    if (last >= 0) grid?.show(last);
  }
  function went() {
    if (location.pathname !== "/") return;
    const next = asked();
    if (Number.isNaN(next) && !Number.isNaN(opened)) shut();
    else opened = next;
  }

  const chosen = new SvelteSet<number>();
  let choosing = $state(false);
  function choose(from: number, to: number, yes: boolean) {
    for (let i = from; i < to; i++) {
      if (yes) chosen.add(ids[i]!);
      else chosen.delete(ids[i]!);
    }
    choosing = true;
  }
  function stop() {
    chosen.clear();
    choosing = false;
  }

  let making = $state<{ title: string; day: string; busy: boolean } | null>(null);
  const undated = $derived(making ? (days ?? []).find((d) => !d.day)?.ids.filter((id) => chosen.has(id)).length ?? 0 : 0);
  async function make(e: Event) {
    e.preventDefault();
    if (!making || making.busy || !making.title.trim()) return;
    making.busy = true;
    const trip = await app.attempt(() =>
      ask<Trip>("trips", {
        title: making!.title.trim(),
        // As they lie here, without any that went away meanwhile.
        photo_ids: ids.filter((id) => chosen.has(id)),
        undated_day: (undated && making!.day) || null,
      }),
    );
    making.busy = false;
    if (!trip) return;
    void app.lists();
    app.go(`/trip/${trip.id}`);
  }

  function goTo(month: Group) {
    startAt("days", ids[month.from]!);
    by = "days";
  }
</script>

<svelte:window onpopstate={went} onresize={() => (small = innerWidth <= 640)} onkeydown={(e) => e.key === "Escape" && choosing && !making && at < 0 && stop()} />
<svelte:head><title>Photos | Wayleaf</title></svelte:head>

<header class={{ choosing }}>
  {#if choosing}
    <button class="round" aria-label="Stop choosing" title="Stop choosing" onclick={stop}><Icon name="close" /></button>
    <span class="many" role="status">{chosen.size.toLocaleString("en-GB")} chosen</span>
    <span class="space"></span>
    <button class="button main" disabled={!chosen.size} onclick={() => (making = { title: "", day: "", busy: false })}><Icon name="route" size={18} />Make a trip</button>
  {:else}
    <h1><span class="hidden">Photos, </span>{by === "years" || !now ? "Photos" : monthName(now, small)}</h1>
    <span class="space"></span>
    {#if ids.length}
      <div class="by" role="group" aria-label="Show by">
        {#each ["days", "months", "years"] as const as each (each)}
          <button aria-pressed={by === each} onclick={() => (by = each)}>{each[0]!.toUpperCase() + each.slice(1)}</button>
        {/each}
      </div>
      <a class="count quiet" href="/photos" title={app.state?.library?.root} {@attach link}>{count(app.state?.library?.photos ?? 0, "photo")}</a>
      {#if by !== "years"}
        <button class="round" aria-label="Choose photos" title="Choose photos" onclick={() => (choosing = true)}><Icon name="check" /></button>
      {/if}
    {/if}
    <button class="round" aria-label="Look for new photos" title="Look for new photos" disabled={!!work} onclick={() => app.attempt(() => ask("library/scan", {}))}><Icon name="refresh" /></button>
  {/if}
</header>

<main class={{ rail: by !== "years" }}>
  {#if work}<div class="work"><Working job={work} /></div>{/if}
  {#if days && !ids.length && !work}
    <div class="none">
      <p>No photos in this folder yet.</p>
      <a class="button" href="/folder" {@attach link}><Icon name="folder" size={18} />Choose another folder</a>
    </div>
  {:else if ids.length && by === "years"}
    <Months months={byMonth} {ids} open={goTo} />
  {:else if ids.length}
    {#key by}
      <PhotoGrid bind:this={grid} bind:now view={by} groups={by === "days" ? byDay : byMonth} {ids} {shapes}
        row={by === "days" ? (small ? 118 : 205) : small ? 74 : 112} {chosen} {choosing} {named} {open} {choose} />
    {/key}
  {/if}
</main>

{#if at >= 0}<Viewer {ids} {at} {move} {close} />{/if}

{#if making}
  <Dialog title="Make a trip" close={() => (making = null)}>
    <form id="make-trip" onsubmit={make}>
      <label>
        <span class="label">Trip name</span>
        <!-- svelte-ignore a11y_autofocus -->
        <input class="field" dir="auto" maxlength="120" autofocus placeholder="Summer in the Galilee" bind:value={making.title} />
      </label>
      {#if undated}
        <label>
          <span class="label">Day for the {count(undated, "photo")} without a date</span>
          <input class="field" type="date" required bind:value={making.day} />
        </label>
      {/if}
      <p class="quiet">With {count(chosen.size, "photo")}. The photos stay where they are.</p>
    </form>
    {#snippet foot()}
      <button class="button" onclick={() => (making = null)}>Cancel</button>
      <button class="button main" type="submit" form="make-trip" disabled={making!.busy || !making!.title.trim()}>{making!.busy ? "Making it" : "Make trip"}</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  header {
    position: sticky;
    z-index: 20;
    top: 0;
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 4rem;
    padding: 0.5rem 1.25rem 0.5rem 0.75rem;
    background: var(--page);
  }
  header.choosing {
    background: var(--leaf-soft);
  }
  h1 {
    font-size: 1.35rem;
    white-space: nowrap;
  }
  .many {
    font-weight: 500;
  }
  .space {
    flex: 1;
  }
  .by {
    display: flex;
    padding: 3px;
    border-radius: 999px;
    background: var(--panel);
  }
  .by button {
    min-height: 2.2rem;
    padding: 0 1rem;
    border: 1px solid transparent;
    border-radius: 999px;
    background: none;
    color: var(--quiet);
    font-weight: 500;
  }
  .by [aria-pressed="true"] {
    border-color: var(--line);
    background: var(--raised);
    color: var(--ink);
  }
  .count {
    padding: 0.5rem 0.6rem;
    border-radius: 999px;
    text-decoration: none;
    white-space: nowrap;
  }
  .count:hover {
    background: var(--panel);
  }
  main {
    padding: 0 1.25rem 3rem 0.75rem;
  }
  main.rail {
    padding-right: 4rem;
  }
  .work {
    max-width: 44rem;
    margin-bottom: 0.75rem;
  }
  .none {
    display: grid;
    justify-items: start;
    gap: 1rem;
    padding: 2rem 0;
  }
  form {
    display: grid;
    gap: 1rem;
  }
  @media (max-width: 40rem) {
    header {
      gap: 0.15rem;
      min-height: 3.5rem;
      padding: 0.35rem 0.4rem 0.35rem 0.9rem;
    }
    h1 {
      font-size: 1.1rem;
    }
    .by button {
      min-height: 2.1rem;
      padding: 0 0.6rem;
      font-size: 0.875rem;
    }
    .count {
      display: none;
    }
    main,
    main.rail {
      padding: 0 0.5rem 2rem;
    }
  }
</style>
