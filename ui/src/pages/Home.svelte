<script lang="ts">
  import { ask, type Elsewhere, type Trip } from "../lib/api";
  import { app, libraryJob, link, photo } from "../lib/app.svelte";
  import { meet } from "../lib/videos.svelte";
  import { count, dates } from "../lib/words";
  import Clip from "../parts/Clip.svelte";
  import Dialog from "../parts/Dialog.svelte";
  import FoundTrips from "../parts/FoundTrips.svelte";
  import Icon from "../parts/Icon.svelte";
  import Sketch from "../parts/Sketch.svelte";
  import Working from "../parts/Working.svelte";

  const scan = $derived(libraryJob());
  const made = $derived(app.trips ?? []);
  // What changed in a trip while it was open.
  if (app.trips) void app.attempt(() => app.lists());

  // With only videos, one of those is the cover.
  $effect(() => meet(made.filter((t) => t.cover && !t.photos).map((t) => t.cover!)));

  // Trips of other photo folders come back when those are opened.
  let elsewhere = $state<Elsewhere[]>([]);
  $effect(() => {
    void app.trips;
    if (app.view) return;
    ask<Elsewhere[]>("trips/elsewhere").then((now) => (elsewhere = now), () => {});
  });
  let opening = $state(false);
  async function open(path: string) {
    opening = true;
    if (await app.attempt(() => ask("library", { path }))) await app.refresh();
    opening = false;
  }

  let making = $state<string | null>(null);
  let creating = $state<{ mode: "name" | "dates"; title: string; start: string; end: string } | null>(null);
  async function make(from: { title: string } | { journey: string } | { start: string; end: string }) {
    making = "journey" in from ? from.journey : "new";
    const trip = await app.attempt(() => ask<Trip>("trips", from));
    making = null;
    if (trip) {
      creating = null;
      void app.lists();
      app.go(`/trip/${trip.id}`);
    }
  }
  const canCreate = $derived(
    !!creating &&
      making === null &&
      (creating.mode === "name"
        ? !!creating.title.trim()
        : !!creating.start && !!creating.end && creating.end >= creating.start),
  );
  function submitNew(e?: Event) {
    e?.preventDefault();
    if (!creating || !canCreate) return;
    if (creating.mode === "name") {
      void make({ title: creating.title.trim() });
    } else {
      void make({ start: creating.start, end: creating.end });
    }
  }
</script>

<svelte:head><title>Trips | Wayleaf</title></svelte:head>
<main>
  {#if scan}<Working job={scan} />{/if}

  {#if made.length}
    <div class="head own">
      <h1 class="big">Your trips</h1>
      {#if !app.view}
        <div class="head-actions">
          <button class="button main" onclick={() => (creating = { mode: "name", title: "", start: "", end: "" })}>
            <Icon name="plus" size={18} />New trip
          </button>
          <a class="button" href="/trips/site" {@attach link}><Icon name="globe" size={18} />Site with all trips</a>
        </div>
      {/if}
    </div>
    <ul class="made">
      {#each made as trip (trip.id)}
        <li>
          <a href="/trip/{trip.id}" class={{ blank: !trip.cover }} {@attach link}>
            {#if trip.cover && !trip.photos}<Clip id={trip.cover} />{:else if trip.cover}<img src={photo(trip.cover, "m")} alt="" />{/if}
            <span class="words">
              {#if trip.cover}
                <span class="sketch"><Sketch line={trip.sketch} size={56} /></span>
              {:else}
                <span class="blank-icon"><Icon name="photo" size={22} /></span>
              {/if}
              <strong><bdi>{trip.title}</bdi></strong>
              <span class={{ quiet: !trip.cover }}>{trip.photos || trip.videos ? dates(trip.start, trip.end) : app.view ? "No photos yet." : "No photos yet. Open to add photos."}</span>
            </span>
          </a>
        </li>
      {/each}
    </ul>
  {/if}

  {#if app.trips && !made.length}
    <div class="head own">
      <h1 class="big">Your trips</h1>
      {#if !app.view}
        <button class="button main" onclick={() => (creating = { mode: "name", title: "", start: "", end: "" })}>
          <Icon name="plus" size={18} />New trip
        </button>
      {/if}
    </div>
    <p class="quiet">None yet. {app.view ? "Trips are made on the main computer." : app.found?.length ? "Start with one below, or make your own." : "Make your own with New trip."}</p>
  {/if}
  {#if !app.view}<FoundTrips {making} make={(journey) => make({ journey })} />{/if}
  {#if app.found && !app.found.length && !scan && !app.view}
    <p class="quiet empty">
      No trips found in these photos yet.
    </p>
  {/if}
  {#if elsewhere.length}
    <section class="elsewhere">
      <h2>In other photo folders</h2>
      <ul>
        {#each elsewhere as there (there.path)}
          <li>
            <Icon name="folder" />
            <span><bdi>{there.path}</bdi><span class="quiet">{count(there.trips, "trip")}</span></span>
            <button class="button" aria-label="Open {there.path}" disabled={opening || !!scan} onclick={() => open(there.path)}>Open</button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
</main>

{#if creating}
  <Dialog title="New trip" close={() => (creating = null)}>
    <div class="modes" role="tablist" aria-label="How to start">
      <button type="button" role="tab" aria-selected={creating.mode === "name"} class={["mode", { on: creating.mode === "name" }]} onclick={() => creating && (creating.mode = "name")}>By name</button>
      <button type="button" role="tab" aria-selected={creating.mode === "dates"} class={["mode", { on: creating.mode === "dates" }]} onclick={() => creating && (creating.mode = "dates")}>From dates</button>
    </div>
    <form id="new-trip-form" onsubmit={submitNew}>
      {#if creating.mode === "name"}
        <label class="name-field">
          <span class="label">Trip name</span>
          <input class="field" type="text" dir="auto" maxlength="120" placeholder="Summer in the Galilee" bind:value={creating.title} />
        </label>
        <p class="quiet hint">Then choose its photos.</p>
      {:else}
        <div class="dates">
          <label><span class="label">First day</span><input class="field" type="date" bind:value={creating.start} /></label>
          <label><span class="label">Last day</span><input class="field" type="date" bind:value={creating.end} min={creating.start} /></label>
        </div>
        <p class="quiet hint">With the best photos from those days.</p>
      {/if}
    </form>
    {#snippet foot()}
      <button class="button" onclick={() => (creating = null)}>Cancel</button>
      <button class="button main" type="submit" form="new-trip-form" disabled={!canCreate}>
        {making ? "Creating trip" : "Create trip"}
      </button>
    {/snippet}
  </Dialog>
{/if}

<style>
  main {
    padding: 0.9rem var(--gap) 5rem;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .own {
    margin: 0.5rem 0 1rem;
  }
  .big {
    font-size: 1.5rem;
  }
  .made {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(19rem, 100%), 1fr));
    grid-auto-rows: 15rem;
    gap: 10px;
    margin-bottom: 3rem;
  }
  .made a {
    position: relative;
    display: block;
    height: 100%;
    overflow: hidden;
    border-radius: 16px;
    background: var(--panel);
    color: #fff;
    text-decoration: none;
  }
  .made a.blank {
    display: flex;
    align-items: center;
    border: 1.5px dashed var(--line);
    background: var(--panel);
    color: var(--ink);
  }
  .made a.blank:hover {
    border-color: var(--leaf);
  }
  .made :global(img) {
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: 50% 60%;
    transition: transform 0.5s;
  }
  .made a:hover :global(img) {
    transform: scale(1.025);
  }
  .words {
    position: absolute;
    inset: auto 0 0;
    display: grid;
    padding: 5rem 5.5rem 1.2rem 1.4rem;
    background: linear-gradient(transparent, rgb(0 0 0 / 0.68));
  }
  .made a.blank .words {
    position: static;
    gap: 0.25rem;
    width: 100%;
    padding: 1.4rem 1.5rem;
    background: none;
  }
  .blank-icon {
    display: inline-flex;
    color: var(--quiet);
    margin-bottom: 0.2rem;
  }
  .words strong {
    font-size: 1.5rem;
    font-weight: 600;
    line-height: 1.2;
    text-align: start;
  }
  /* The newest trip opens the page, where there is room for that. */
  @media (min-width: 60rem) {
    .made li:first-child:not(:has(.blank)) {
      grid-area: span 2 / span 2;
    }
    .made li:first-child :not(.blank) strong {
      font-size: clamp(1.8rem, 3vw, 2.75rem);
    }
  }
  .dates {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 1rem;
  }
  .dates label {
    min-width: 0;
  }
  .head-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  .modes {
    display: inline-flex;
    gap: 0.25rem;
    margin-bottom: 1rem;
    padding: 0.2rem;
    border-radius: 999px;
    background: var(--panel);
  }
  .mode {
    min-height: 2.5rem;
    padding: 0.35rem 0.9rem;
    border: 1px solid transparent;
    border-radius: 999px;
    background: none;
    color: var(--quiet);
    font-weight: 500;
  }
  .mode.on {
    border-color: var(--line);
    background: var(--raised);
    color: var(--ink);
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.16);
  }
  .name-field {
    display: block;
  }
  .hint {
    margin-top: 0.65rem;
    font-size: 0.9rem;
  }
  .elsewhere {
    margin-top: 3rem;
  }
  .elsewhere h2 {
    margin-bottom: 0.75rem;
    font-size: 1.25rem;
  }
  .elsewhere ul {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(22rem, 100%), 1fr));
    gap: 0.75rem;
  }
  .elsewhere li {
    display: flex;
    align-items: center;
    gap: 0.8rem;
    padding: 0.8rem 1rem;
    border: 1px solid var(--line);
    border-radius: 14px;
  }
  .elsewhere li > span {
    flex: 1;
    display: grid;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .empty {
    max-width: 36rem;
    margin-top: 0.75rem;
  }
  @media (max-width: 34rem) {
    .dates {
      grid-template-columns: 1fr;
    }
  }
</style>
