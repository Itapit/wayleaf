<script lang="ts">
  import { ask, type Built, type Trip } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import { Editing } from "../lib/editing.svelte";
  import { drag } from "../lib/dragging.svelte";
  import type { Picked } from "../lib/site";
  import { meet } from "../lib/videos.svelte";
  import { count } from "../lib/words";
  import { tick } from "svelte";
  import AddPhotos from "../parts/AddPhotos.svelte";
  import Dialog from "../parts/Dialog.svelte";
  import Icon from "../parts/Icon.svelte";
  import PhotoPanel from "../parts/PhotoPanel.svelte";
  import Picker from "../parts/Picker.svelte";
  import SiteView from "../parts/SiteView.svelte";
  import StoryPanel from "../parts/StoryPanel.svelte";
  import TripPanel from "../parts/TripPanel.svelte";
  import Working from "../parts/Working.svelte";

  let { id }: { id: string } = $props();
  let editing = $state.raw<Editing | null>(null);
  let missing = $state("");
  let selected = $state<number | null>(null);
  let picking = $state<number | "trip" | null>(null);
  let adding = $state<File[] | null>(null);
  let dropping = $state(false);
  let dating = $state<{ start: string; end: string } | null>(null);
  let panel = $state(false);
  let tab = $state<"story" | "route">("story");
  let side = $state<HTMLElement>();
  let site = $state<SiteView>();
  let full = $state(false);

  /** The site as last made. */
  let built = $state.raw<Built | null>(null);
  let asking = $state(false);
  /** The address of the site that is on show, once it has loaded. */
  let arrived = $state("");
  const address = $derived(built ? `/site/${id}/site/index.html?${encodeURIComponent(built.at)}` : "");
  /** Making it failed or was stopped at this state of the trip: not tried again by itself. */
  let halted = $state<number | null>(null);

  $effect(() => {
    const wanted = id;
    const left = new AbortController();
    ask<Trip>(`trips/${wanted}`).then(
      (trip) => {
        built = trip.built;
        editing = new Editing(trip);
      },
      (e: Error) => (missing = e.message),
    );
    const stop = app.watch((event) => {
      if (event.type === "trip" && event.id === wanted && editing?.saving === "saved")
        ask<Trip>(`trips/${wanted}`, undefined, undefined, left.signal).then((trip) => editing?.replace(trip), () => {});
      if (event.type === "job" && event.job.kind === "build" && event.job.trip === wanted) {
        if (event.job.state === "done") built = event.job.result;
        else if (event.job.state !== "running") halted = editing?.trip.rev ?? null;
      }
    });
    return () => {
      stop();
      left.abort();
      void editing?.save();
    };
  });
  const trip = $derived(editing?.trip);
  const photos = $derived(trip?.days.flatMap((d) => d.photos) ?? []);
  $effect(() => meet(photos.filter((p) => p.video !== undefined).map((p) => p.id)));
  /** Wayleaf is making the trip, and makes the site again when its captions are in. */
  const byItself = $derived(app.inLine(id));
  const importing = $derived(app.jobs.find((j) => j.kind === "import" && j.trip === id && j.state === "running"));
  const making = $derived(app.running("build", id));
  /** Another folder is open, or the photos were moved: the site as it is beats one without photos. */
  const away = $derived(photos.length > 0 && photos.every((p) => p.missing));
  const outdated = $derived(!!trip && built?.rev !== trip.rev);

  // The site follows the trip by itself.
  $effect(() => {
    if (!editing || editing.saving !== "saved" || making || asking) return;
    if (!outdated || away || !editing.trip.days.length || halted === editing.trip.rev) return;
    // Many changes in a row: one new site after them is enough.
    if (built && (importing || (byItself && editing.own <= built.rev))) return;
    // Making another one takes away files that this one may still be loading.
    if (built && arrived !== address) return;
    void make();
  });
  async function make() {
    halted = null;
    asking = true;
    if (!(await app.attempt(() => ask(`trips/${id}/site`, {})))) halted = editing?.trip.rev ?? null;
    asking = false;
  }
  let looked = false;
  function remake(how: "gone" | "old") {
    // Once is enough: if it's still not there, making it again won't help.
    if (looked) return;
    looked = true;
    built = how === "gone" ? null : { ...built!, rev: -1 };
  }

  const said = { saved: "Saved", waiting: "Saving", saving: "Saving", failed: "Not saved", behind: "Changed elsewhere" };

  let scrolled = 0;
  async function show(photo: number | null) {
    if (selected === null) scrolled = side?.scrollTop ?? 0;
    selected = photo;
    await tick();
    // Back to the same place in the list, after a photo.
    side?.scrollTo(0, photo === null ? scrolled : 0);
  }
  function select(photo: number | null) {
    void show(photo);
    if (photo !== null) site?.reveal(photo);
  }
  function close() {
    panel = false;
    if (selected !== null) void show(null);
  }
  async function pick(what: Picked) {
    if ("cover" in what) {
      const cover = photos.find((p) => p.id === trip?.cover) ?? photos.find((p) => p.video === undefined) ?? photos[0];
      if (!cover) return;
      what = { photo: cover.id, caption: false };
    }
    if ("photo" in what) {
      // Taken out a moment ago: the site just doesn't know yet.
      if (!editing?.used.has(what.photo)) return;
      panel = true;
      await show(what.photo);
      if (what.caption) side?.querySelector("textarea")?.focus();
      return;
    }
    panel = true;
    tab = "panel" in what ? what.panel : "story";
    await show(null);
    if ("panel" in what) return side?.scrollTo(0, 0);
    const field = side?.querySelector<HTMLElement>(`[data-word="${what.word}"]`);
    field?.scrollIntoView({ block: "center" });
    field?.focus({ preventScroll: true });
  }

  function key(e: KeyboardEvent) {
    const typing = (e.target as HTMLElement).matches?.("input, textarea, select");
    if (e.key === "Escape" && !full && !document.querySelector("dialog[open]")) close();
    if (typing || !(e.ctrlKey || e.metaKey) || !editing) return;
    if (e.key === "z" && !e.shiftKey) { e.preventDefault(); editing.undo(); }
    if (e.key === "y" || (e.key === "z" && e.shiftKey) || e.key === "Z") { e.preventDefault(); editing.redo(); }
  }
  function files(e: DragEvent) {
    if (!e.dataTransfer?.types.includes("Files") || adding !== null) return;
    e.preventDefault();
    dropping = true;
  }
  function drop(e: DragEvent) {
    e.preventDefault();
    dropping = false;
    const dropped = [...(e.dataTransfer?.files ?? [])];
    if (dropped.length) adding = dropped;
  }
  async function setDates() {
    const to = dating!;
    const ok = await editing!.act((rev) => ask<Trip>(`trips/${id}/dates`, { rev, ...to }));
    if (ok) dating = null;
  }
  const lost = $derived(
    dating && trip ? trip.days.filter((d) => d.date < dating!.start || d.date > dating!.end).reduce((n, d) => n + d.photos.length, 0) : 0,
  );
</script>

<svelte:window onkeydown={key} onbeforeunload={(e) => { if (editing && !["saved", "behind"].includes(editing.saving)) { void editing.save(); e.preventDefault(); } }} />
<svelte:head><title>{trip ? `${trip.title} | Wayleaf` : "Wayleaf"}</title></svelte:head>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="trip" ondragenter={files} ondragover={files}>
  <header>
    <a class="button bare back-link" href="/trips" aria-label="Trips" {@attach link}><Icon name="back" size={18} /><span>Trips</span></a>
    {#if editing && trip}
      <h1 dir="auto">{trip.title || "Trip"}</h1>
      <span class={["said", editing.saving]} role="status">{said[editing.saving]}</span>
      <span class="space"></span>
      <button class="round" aria-label="Undo" title="Undo" disabled={!editing.undoable} onclick={() => editing?.undo()}><Icon name="undo" /></button>
      <button class="round" aria-label="Redo" title="Redo" disabled={!editing.redoable} onclick={() => editing?.redo()}><Icon name="redo" /></button>
      <button class="button edit" aria-expanded={panel} onclick={() => (panel = true)}><Icon name="sliders" size={18} />Edit</button>
      <button class="button main" aria-label="Full screen" title="Full screen" disabled={!built} onclick={() => site?.enter()}><Icon name="expand" size={18} /><span class="wide">Full screen</span></button>
    {/if}
  </header>

  {#if missing}
    <p class="lost">{missing}. <a href="/trips" {@attach link}>All trips</a></p>
  {:else if editing && trip}
    <div class="page">
      <main class={{ still: drag.id !== null }}>
        {#if built}
          <SiteView bind:this={site} bind:full src={address} title={trip.title} {selected} {pick} {key} lost={remake} arrived={(src) => (arrived = src)} files={() => adding === null && (dropping = true)} />
        {:else if !trip.days.length}
          <div class="middle">
            <Icon name="photo" size={32} />
            <h2>Start adding photos</h2>
            <p class="quiet">Or drop new ones here.</p>
            <div class="starter">
              <button class="button main" onclick={() => (picking = "trip")}><Icon name="photo" size={18} />Choose from your photos</button>
              <button class="button" disabled={!!importing} onclick={() => (adding = [])}><Icon name="plus" size={18} />Add photos</button>
            </div>
          </div>
        {:else if making || asking || (halted !== trip.rev && !away)}
          <div class="middle">
            <h2>Making the site</h2>
            <p class="quiet">It opens here when it's ready.</p>
            {#if making}<div class="working"><Working job={making} /></div>{/if}
          </div>
        {:else}
          <div class="middle">
            <h2>The site isn't made yet</h2>
            {#if away}
              <p class="quiet">Its photos aren't in your photo folder now.</p>
            {:else}
              <button class="button main" onclick={make}>Make the site</button>
            {/if}
          </div>
        {/if}

        {#if importing}
          <div class="chip"><Working job={importing} /></div>
        {:else if built && away}
          <p class="chip">Its photos aren't in your photo folder now, so the site stays as it is.</p>
        {:else if built && making}
          <p class="chip soon" role="status">Updating the site</p>
        {:else if built && outdated && halted === trip.rev}
          <p class="chip">The site doesn't have your last changes. <button class="button" onclick={make}>Update it</button></p>
        {/if}
      </main>

      {#if panel}
        <button type="button" class="scrim" aria-label="Close panel" onclick={close}></button>
      {/if}
      <aside class={{ open: panel }} aria-label={selected !== null ? "Photo" : "Edit the trip"} bind:this={side} data-scrolls>
        {#if selected !== null}
          <PhotoPanel {editing} {built} id={selected} {select} {close} />
        {:else}
          <div class="bar">
            <div class="tabs" role="tablist">
              <button role="tab" aria-selected={tab === "story"} onclick={() => (tab = "story")}>Story</button>
              <button role="tab" aria-selected={tab === "route"} onclick={() => (tab = "route")}>Route and tickets</button>
            </div>
            <button class="round shut" aria-label="Close" onclick={close}><Icon name="close" /></button>
          </div>
          {#if tab === "story"}
            <StoryPanel
              {editing}
              importing={!!importing}
              bytes={built?.bytes ?? null}
              {select}
              choose={(day) => (picking = day)}
              add={() => (adding = [])}
              redate={() => (dating = { start: trip.start, end: trip.end })}
            />
          {:else}
            <TripPanel {editing} />
          {/if}
        {/if}
      </aside>
    </div>
  {/if}
</div>

{#if editing && trip}
  {#if dropping}
    <div class="veil" aria-hidden="true" ondragover={(e) => e.preventDefault()} ondragleave={() => (dropping = false)} ondrop={drop}>
      <div class="drop">
        <Icon name="photo" size={32} />
        <strong>Drop photos to add to this trip</strong>
      </div>
    </div>
  {/if}

  {#if picking !== null}<Picker {editing} day={picking === "trip" ? null : picking} close={() => (picking = null)} />{/if}
  {#if adding !== null}
    <AddPhotos
      tripId={trip.id}
      defaultDay={trip.days[0]?.date ?? ""}
      initialFiles={adding}
      close={() => (adding = null)}
    />
  {/if}
  {#if dating}
    <Dialog title="Dates" close={() => (dating = null)}>
      <div class="dates">
        <label><span class="label">First day</span><input class="field" type="date" bind:value={dating.start} max={dating.end} /></label>
        <label><span class="label">Last day</span><input class="field" type="date" bind:value={dating.end} min={dating.start} /></label>
      </div>
      <p class={["quiet", { warn: lost }]}>
        {#if lost}{count(lost, "chosen photo")} and the words of the days left out will go.{:else}New days get their best photos chosen for them.{/if}
      </p>
      {#snippet foot()}
        <button class="button" onclick={() => (dating = null)}>Cancel</button>
        <button class="button main" disabled={!dating?.start || !dating?.end || dating.start > dating.end} onclick={setDates}>Change dates</button>
      {/snippet}
    </Dialog>
  {/if}
{/if}

<style>
  .trip {
    display: flex;
    flex-direction: column;
    height: calc(100dvh - var(--foot, 0px));
  }
  header {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    min-height: 3.6rem;
    padding: 0.4rem 1rem 0.4rem 0.5rem;
  }
  h1 {
    overflow: hidden;
    font-size: 1.1rem;
    line-height: 1.4;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .said {
    margin-inline-start: 0.5rem;
    color: var(--quiet);
    font-size: 0.9375rem;
    white-space: nowrap;
  }
  .said.failed,
  .said.behind {
    color: var(--bad);
  }
  .space {
    flex: 1;
  }
  .edit {
    display: none;
  }
  .lost {
    padding: 3rem var(--gap);
  }
  .page {
    display: grid;
    flex: 1;
    grid-template-columns: minmax(0, 1fr) clamp(21.5rem, 27vw, 30rem);
    min-height: 0;
  }
  main {
    position: relative;
    min-height: 0;
    background: var(--panel);
  }
  /* A photo dragged across the site still belongs to the side. */
  .still :global(iframe) {
    pointer-events: none;
  }
  .middle {
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 0.6rem;
    height: 100%;
    padding: 2rem 1.5rem;
    text-align: center;
  }
  .middle p {
    max-width: 28rem;
  }
  .middle h2 {
    font-size: 1.25rem;
  }
  .starter {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 0.6rem;
    margin-top: 0.65rem;
  }
  .working {
    width: min(26rem, 80vw);
    text-align: start;
  }
  .chip {
    position: absolute;
    z-index: 3;
    bottom: 1rem;
    left: 1rem;
    max-width: calc(100% - 2rem);
    padding: 0.55rem 1rem;
    border-radius: 14px;
    background: var(--page);
    box-shadow: var(--shade);
  }
  div.chip {
    width: min(26rem, calc(100% - 2rem));
  }
  .chip .button {
    margin-inline-start: 0.5rem;
  }
  /* Most changes are on the site sooner than this. */
  .soon {
    animation: soon 0.2s 0.7s both;
  }
  @keyframes soon {
    from {
      opacity: 0;
    }
  }
  aside {
    overflow: auto;
    padding: 0 1.4rem 3rem;
    border-left: 1px solid var(--line);
    background: var(--page);
  }
  .bar {
    position: sticky;
    z-index: 3;
    top: 0;
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin-bottom: 1.1rem;
    padding: 0.35rem 0 0.6rem;
    background: var(--page);
  }
  .tabs {
    display: flex;
    flex: 1;
    padding: 3px;
    border-radius: 12px;
    background: var(--panel);
  }
  .tabs button {
    flex: 1;
    min-height: 2.4rem;
    padding: 0.2rem 0.5rem;
    border: 0;
    border-radius: 9px;
    background: none;
    color: var(--quiet);
  }
  .tabs [aria-selected="true"] {
    background: var(--raised);
    color: var(--ink);
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.18);
    font-weight: 500;
  }
  .shut,
  .scrim {
    display: none;
  }
  .veil {
    position: fixed;
    z-index: 50;
    inset: 0;
    display: grid;
    place-items: center;
    background: rgb(12 24 18 / 0.45);
  }
  .drop {
    display: grid;
    justify-items: center;
    gap: 0.6rem;
    padding: 2rem 2.5rem;
    border: 2px dashed var(--leaf);
    border-radius: 18px;
    background: var(--page);
    pointer-events: none;
  }
  .dates {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 1rem;
    margin-bottom: 0.9rem;
  }
  .dates label {
    min-width: 0;
  }
  .warn {
    color: var(--warn);
  }
  @media (max-width: 34rem) {
    header {
      gap: 0.2rem;
      padding-inline: 0.25rem 0.65rem;
    }
    header .wide,
    header h1,
    .back-link span {
      display: none;
    }
    header :global(.button) {
      padding-inline: 0.8rem;
    }
    .dates {
      grid-template-columns: 1fr;
    }
  }
  @media (max-width: 62rem) {
    .edit {
      display: inline-flex;
    }
    .page {
      grid-template-columns: minmax(0, 1fr);
    }
    .scrim {
      position: fixed;
      z-index: 29;
      inset: 0;
      display: block;
      width: 100%;
      height: 100%;
      padding: 0;
      border: 0;
      background: rgb(10 20 15 / 0.45);
    }
    aside {
      position: fixed;
      z-index: 30;
      inset: auto 0 0;
      display: none;
      max-height: 78dvh;
      padding: 0 1.25rem calc(1.75rem + env(safe-area-inset-bottom, 0px));
      border: 0;
      border-radius: 20px 20px 0 0;
      box-shadow: 0 -8px 36px rgb(0 0 0 / 0.32);
    }
    aside.open {
      display: block;
    }
    .bar {
      padding: 0.7rem 0;
    }
    .shut {
      display: inline-grid;
    }
  }
</style>
