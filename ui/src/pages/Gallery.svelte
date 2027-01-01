<script module lang="ts">
  import type { GalleryDay } from "../lib/api";
  type By = "days" | "months" | "years";
  // Kept while other pages are open, so coming back shows it at once.
  let chosenBy = $state<By>("days");
  const kept = new Map<string, GalleryDay[]>();
  let of = "";
</script>

<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import { ask, Refused, type Album, type Trip } from "../lib/api";
  import { changeAlbum, fillAlbum, hearts, loadHearts, setHearts } from "../lib/albums.svelte";
  import { app, libraryJob, link } from "../lib/app.svelte";
  import type { Group } from "../lib/rows";
  import { clips, known, learn, said } from "../lib/videos.svelte";
  import { amount, count, dateName, dates, dayName, length, monthName } from "../lib/words";
  import AddToAlbum from "../parts/AddToAlbum.svelte";
  import Dialog from "../parts/Dialog.svelte";
  import EditAlbum from "../parts/EditAlbum.svelte";
  import Icon from "../parts/Icon.svelte";
  import Months from "../parts/Months.svelte";
  import PhotoGrid, { startAt } from "../parts/PhotoGrid.svelte";
  import Viewer from "../parts/Viewer.svelte";
  import Working from "../parts/Working.svelte";

  /** All photos, or only the favourites, or those of the album with this number. */
  let { only = null }: { only?: "favourites" | number | null } = $props();
  // The page is made anew for another album.
  // svelte-ignore state_referenced_locally
  const set = only;
  const view = set === null ? "" : `${set} `;
  const here = set === null ? "/" : set === "favourites" ? "/favourites" : `/albums/${set}`;

  let days = $state.raw<GalleryDay[] | null>(kept.get(view) ?? null);
  let album = $state.raw<Album | null>(null);
  let gone = $state(false);
  const by = $derived(set === null ? chosenBy : "days");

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

  const chosen = new SvelteSet<number>();
  let choosing = $state(false);
  /** What goes in an album: the chosen ones, or the one that is open. */
  let adding = $state<number[] | null>(null);

  // Photo numbers mean nothing in another folder, or after a fresh start.
  $effect.pre(() => {
    const library = app.state?.library?.id ?? "";
    if (library === of) return;
    kept.clear();
    known(library);
    [days, of, adding] = [null, library, null];
    stop();
  });
  let had = "";
  let loads = 0;
  async function load() {
    const mine = ++loads;
    const which = set === null ? "" : set === "favourites" ? "?favourites=true" : `?album=${set}`;
    try {
      const [now, about] = await Promise.all([
        ask<GalleryDay[]>(`gallery${which}`),
        typeof set === "number" ? ask<Album>(`albums/${set}`) : null,
      ]);
      // An answer from before can come after a newer one.
      if (mine !== loads) return;
      album = about;
      gone = false;
      learn(now);
      const text = JSON.stringify(now);
      if (text !== had) days = now;
      had = text;
      kept.set(view, now);
    } catch (e) {
      if (mine !== loads) return;
      if (typeof set === "number" && e instanceof Refused && e.status === 404) gone = true;
      else app.say((e as Error).message, true);
    }
  }
  $effect(() => {
    void app.state;
    void load();
    void loadHearts();
  });
  // A photo that is open stays, also when it is no longer one of these.
  let late = false;
  $effect(() =>
    app.watch((e) => {
      if (e.type !== "albums") return;
      void loadHearts();
      if (set === null) return;
      if (at >= 0) late = true;
      else void load();
    }),
  );
  // The first time, photos come in while they are read.
  const reading = $derived(work?.kind === "scan" || work?.kind === "import");
  $effect(() => {
    if (!reading) return;
    const timer = setInterval(load, ids.length ? 8000 : 2000);
    return () => clearInterval(timer);
  });

  let small = $state(innerWidth <= 640);
  let bar = $state(64);
  let grid = $state<PhotoGrid>();
  let now = $state("");
  const day = (at: number) => byDay.find((g) => at < g.to)!;
  const named = (at: number) => {
    const { key } = day(at);
    const clip = clips.get(ids[at]!);
    const what = clip ? "Video" : "Photo";
    return (key === "none" ? `${what} without a date` : `${what} from ${dates(key, key)}`) + (clip?.seconds ? `, ${length(clip.seconds)}` : "");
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
    if (late) void load();
    late = false;
  }
  function went() {
    if (location.pathname !== here) return;
    const next = asked();
    if (Number.isNaN(next) && !Number.isNaN(opened)) shut();
    else opened = next;
  }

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

  const picked = () => ids.filter((id) => chosen.has(id));
  let editing = $state(false);

  const loved = $derived(chosen.size > 0 && [...chosen].every((id) => hearts.has(id)));
  async function heart() {
    const [photos, yes] = [picked(), !loved];
    if (!(await setHearts(photos, yes))) return;
    stop();
    app.say(yes ? `Added ${said(photos)} to favourites.` : `Took ${said(photos)} out of favourites.`);
  }
  async function cover() {
    if (!album || !(await changeAlbum(album.id, { cover: picked()[0]! }))) return;
    stop();
    app.say("That is the album's cover now.");
  }
  async function takeOut() {
    const photos = picked();
    if (!album || !(await fillAlbum(album.id, photos, false))) return;
    const { id } = album;
    stop();
    app.say(`Took ${said(photos)} out of the album.`, false, { label: "Undo", run: () => fillAlbum(id, photos, true) });
  }

  let making = $state<{ title: string; day: string; busy: boolean } | null>(null);
  const undated = $derived(making ? (days ?? []).find((d) => !d.day)?.ids.filter((id) => chosen.has(id)) ?? [] : []);
  async function make(e: Event) {
    e.preventDefault();
    if (!making || making.busy || !making.title.trim()) return;
    making.busy = true;
    const trip = await app.attempt(() =>
      ask<Trip>("trips", {
        title: making!.title.trim(),
        // As they lie here, without any that went away meanwhile.
        photo_ids: picked(),
        undated_day: (undated.length && making!.day) || null,
      }),
    );
    making.busy = false;
    if (!trip) return;
    void app.lists();
    app.go(`/trip/${trip.id}`);
  }

  function goTo(month: Group) {
    startAt("days", ids[month.from]!);
    chosenBy = "days";
  }
</script>

<svelte:window onpopstate={went} onresize={() => (small = innerWidth <= 640)} onkeydown={(e) => e.key === "Escape" && choosing && !making && !adding && at < 0 && stop()} />
<svelte:head><title>{set === null ? "Photos" : set === "favourites" ? "Favourites" : (album?.name ?? "Album")} | Wayleaf</title></svelte:head>

{#snippet act(icon: "heart" | "album" | "photo" | "minus" | "route", label: string, run: () => void, off = false)}
  <button class={["button act", { main: icon === "route" }]} aria-label={label} title={label} disabled={!chosen.size || off} onclick={run}><Icon name={icon} size={18} /><span>{label}</span></button>
{/snippet}

<header bind:clientHeight={bar} class={{ choosing }}>
  {#if choosing}
    <button class="round" aria-label="Stop choosing" title="Stop choosing" onclick={stop}><Icon name="close" /></button>
    <span class="many" role="status">{chosen.size.toLocaleString("en-GB")} chosen</span>
    <span class="space"></span>
    <div class="acts">
      {@render act("heart", loved ? "Not favourites" : "Favourite", heart)}
      {@render act("album", "Add to album", () => (adding = picked()))}
      {#if album}
        {@render act("photo", "Use as cover", cover, chosen.size !== 1 || clips.has(picked()[0]!))}
        {@render act("minus", "Take out", takeOut)}
      {/if}
      {@render act("route", "Make a trip", () => (making = { title: "", day: "", busy: false }), !chosen.size)}
    </div>
  {:else if set !== null}
    <a class="round" href="/albums" aria-label="All albums" title="All albums" {@attach link}><Icon name="left" /></a>
    <h1 class="name"><bdi>{set === "favourites" ? "Favourites" : gone ? "Album" : (album?.name ?? "")}</bdi></h1>
    {#if ids.length}<span class="count quiet">{said(ids)}</span>{/if}
    <span class="space"></span>
    {#if ids.length && !app.view}<button class="round" aria-label="Choose photos" title="Choose photos" onclick={() => (choosing = true)}><Icon name="check" /></button>{/if}
    {#if album && !gone && !app.view}<button class="round" aria-label="Edit album" title="Edit album" onclick={() => (editing = true)}><Icon name="pencil" /></button>{/if}
  {:else}
    <h1>{#if by === "years" || !now}Photos{:else}<span class="hidden">Photos,</span> {dateName(now, small)}{/if}</h1>
    <span class="space"></span>
    {#if ids.length}
      <div class="by" role="group" aria-label="Show by">
        {#each ["days", "months", "years"] as const as each (each)}
          <button aria-pressed={by === each} onclick={() => (chosenBy = each)}>{each[0]!.toUpperCase() + each.slice(1)}</button>
        {/each}
      </div>
      {#if app.view}
        <span class="count quiet">{amount(app.state?.library?.photos ?? 0, app.state?.library?.videos ?? 0)}</span>
      {:else}
        <a class="count quiet" href="/photos" title={app.state?.library?.root} {@attach link}>{amount(app.state?.library?.photos ?? 0, app.state?.library?.videos ?? 0)}</a>
      {/if}
      {#if by !== "years" && !app.view}
        <button class="round" aria-label="Choose photos" title="Choose photos" onclick={() => (choosing = true)}><Icon name="check" /></button>
      {/if}
    {/if}
    {#if !app.view}<button class="round" aria-label="Look for new photos" title="Look for new photos" disabled={!!work} onclick={() => app.attempt(() => ask("library/scan", {}))}><Icon name="refresh" /></button>{/if}
  {/if}
</header>

<main class={{ rail: by !== "years" }}>
  {#if work}<div class="work"><Working job={work} /></div>{/if}
  {#if gone}
    <div class="none">
      <p>That album isn't there any more.</p>
      <a class="button" href="/albums" {@attach link}>All albums</a>
    </div>
  {:else if days && !ids.length && set !== null}
    <div class="none">
      <p>{set === "favourites" ? (app.view ? "No favourites yet." : "No favourites yet. Open a photo and press its heart.") : app.view ? "No photos in it yet." : "No photos in it yet. Choose some, then press Add to album."}</p>
      <a class="button" href="/" {@attach link}><Icon name="photo" size={18} />Go to your photos</a>
    </div>
  {:else if days && !ids.length && !work}
    <div class="none">
      <p>No photos in this folder yet.</p>
      {#if !app.view}<a class="button" href="/folder" {@attach link}><Icon name="folder" size={18} />Choose another folder</a>{/if}
    </div>
  {:else if ids.length && by === "years"}
    <Months months={byMonth} {ids} open={goTo} />
  {:else if ids.length}
    {#key by}
      <PhotoGrid bind:this={grid} bind:now view={view + by} groups={by === "days" ? byDay : byMonth} {ids} {shapes}
        row={by === "days" ? (small ? 118 : 205) : small ? 74 : 112} {chosen} {choosing} looking={app.view} marked={set !== "favourites"} bar={bar || 64} {named} {open} {choose} />
    {/key}
  {/if}
</main>

{#if at >= 0}<Viewer {ids} {at} {move} {close} add={(id) => (adding = [id])} />{/if}
{#if adding}<AddToAlbum photos={adding} close={() => (adding = null)} done={stop} over={at >= 0} />{/if}
{#if editing && album}<EditAlbum {album} close={() => (editing = false)} renamed={(to) => (album = to)} />{/if}

{#if making}
  <Dialog title="Make a trip" close={() => (making = null)}>
    <form id="make-trip" onsubmit={make}>
      <label>
        <span class="label">Trip name</span>
        <!-- svelte-ignore a11y_autofocus -->
        <input class="field" dir="auto" maxlength="120" autofocus placeholder="Summer in the Galilee" bind:value={making.title} />
      </label>
      {#if undated.length}
        <label>
          <span class="label">Day for the {said(undated)} without a date</span>
          <input class="field" type="date" required bind:value={making.day} />
        </label>
      {/if}
      <p class="quiet">With {said(picked())}. Your files stay where they are.</p>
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
    min-width: 0;
    overflow: hidden;
    font-size: 1.35rem;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  h1.name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .many {
    white-space: nowrap;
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
  .acts {
    display: flex;
    gap: 0.5rem;
  }
  @media (min-width: 40.01rem) and (max-width: 76rem) {
    .act {
      width: 2.6rem;
      padding: 0;
    }
    .act span {
      display: none;
    }
  }
  @media (max-width: 40rem) {
    /* In reach of the thumb, in place of the way around the app. */
    header.choosing {
      z-index: 26;
    }
    .acts {
      position: fixed;
      inset: auto 0 0;
      display: grid;
      grid-auto-columns: 1fr;
      grid-auto-flow: column;
      gap: 0;
      height: var(--nav);
      padding: 0 0.25rem env(safe-area-inset-bottom, 0px);
      border-top: 1px solid var(--line);
      background: var(--page);
    }
    .act.act {
      flex-direction: column;
      gap: 0.2rem;
      padding: 0;
      border: 0;
      border-radius: 0;
      background: none;
      color: var(--ink);
      font-size: 0.75rem;
      line-height: 1.1;
      white-space: normal;
    }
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
  @media (max-width: 30rem) {
    header:not(.choosing) {
      flex-wrap: wrap;
      row-gap: 0.35rem;
      padding: 0.4rem 0.4rem 0.5rem 0.9rem;
    }
    .by {
      order: 1;
      width: 100%;
    }
    .by button {
      flex: 1;
    }
  }
</style>
