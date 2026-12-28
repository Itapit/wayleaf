<script lang="ts">
  import { ask, type Trip } from "../lib/api";
  import { app, libraryJob, link, photo } from "../lib/app.svelte";
  import { count, dates } from "../lib/words";
  import Dialog from "../parts/Dialog.svelte";
  import FoundTrips from "../parts/FoundTrips.svelte";
  import Icon from "../parts/Icon.svelte";
  import Sketch from "../parts/Sketch.svelte";
  import Working from "../parts/Working.svelte";

  const scan = $derived(libraryJob());
  const made = $derived(app.trips ?? []);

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

<svelte:head><title>Wayleaf</title></svelte:head>
<header>
  <span class="brand"><img src="/leaf.svg" alt="" width="30" height="30" />Wayleaf</span>
  <span class="space"></span>
  <a class="library quiet people" href="/people" aria-label="People" title="People" {@attach link}><Icon name="people" size={20} /><span>People</span></a>
  <a class="library quiet" href="/photos" {@attach link} title={app.state?.library?.root}>
    <Icon name="folder" size={20} />
    <span>{count(app.state?.library?.photos ?? 0, "photo")}</span>
  </a>
  <button class="round" aria-label="Look for new photos" title="Look for new photos" disabled={!!scan} onclick={() => app.attempt(() => ask("library/scan", {}))}>
    <Icon name="refresh" />
  </button>
  <a class="round" href="/settings" aria-label="Settings" title="Settings" {@attach link}><Icon name="gear" /></a>
</header>

<main>
  {#if scan}<Working job={scan} />{/if}

  {#if made.length}
    <div class="head own">
      <h1 class="big">Your trips</h1>
      <div class="head-actions">
        <button class="button main" onclick={() => (creating = { mode: "name", title: "", start: "", end: "" })}>
          <Icon name="plus" size={18} />New trip
        </button>
        <a class="button" href="/preview" {@attach link}><Icon name="globe" size={18} />Site with all trips</a>
      </div>
    </div>
    <ul class="made">
      {#each made as trip (trip.id)}
        <li>
          <a href="/trip/{trip.id}" class={{ blank: !trip.cover }} {@attach link}>
            {#if trip.cover}<img src={photo(trip.cover, "m")} alt="" />{/if}
            <span class="words">
              {#if trip.cover}
                <span class="sketch"><Sketch line={trip.sketch} size={56} /></span>
              {:else}
                <span class="blank-icon"><Icon name="photo" size={22} /></span>
              {/if}
              <strong><bdi>{trip.title}</bdi></strong>
              <span class={{ quiet: !trip.cover }}>{trip.photos ? dates(trip.start, trip.end) : "No photos yet. Open to add photos."}</span>
              {#if trip.published}<span class="tag">{trip.changed_since_published ? "Published, changed since" : "Published"}</span>{/if}
            </span>
          </a>
        </li>
      {/each}
    </ul>
  {/if}

  {#if app.trips && !made.length}
    <div class="head own">
      <h1 class="big">Your trips</h1>
      <button class="button main" onclick={() => (creating = { mode: "name", title: "", start: "", end: "" })}>
        <Icon name="plus" size={18} />New trip
      </button>
    </div>
    <p class="quiet">None yet. {app.found?.length ? "Start with one below, or make your own." : "Make your own with New trip."}</p>
  {/if}
  <FoundTrips {making} make={(journey) => make({ journey })} />
  {#if app.found && !app.found.length && !scan}
    <p class="quiet empty">
      No trips found yet. Wayleaf finds a trip when photos with a place were taken away from where most of your photos are.
    </p>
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
        <p class="quiet hint">Then choose photos already in Wayleaf, or add new ones.</p>
      {:else}
        <div class="dates">
          <label><span class="label">First day</span><input class="field" type="date" bind:value={creating.start} /></label>
          <label><span class="label">Last day</span><input class="field" type="date" bind:value={creating.end} min={creating.start} /></label>
        </div>
        <p class="quiet hint">Wayleaf will choose the best photos from those days.</p>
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
  header {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    max-width: 78rem;
    margin: 0 auto;
    padding: 0.8rem var(--gap);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    font-size: 1.25rem;
    font-weight: 500;
    white-space: nowrap;
  }
  .space {
    flex: 1;
  }
  .library {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    padding: 0.5rem 0.8rem;
    border-radius: 999px;
    text-decoration: none;
    white-space: nowrap;
  }
  .library:hover {
    background: var(--panel);
  }
  main {
    max-width: 78rem;
    margin: 0 auto;
    padding: 0.5rem var(--gap) 5rem;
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
    grid-template-columns: repeat(6, 1fr);
    gap: 10px;
    margin-bottom: 3rem;
  }
  .made li {
    grid-column: span 2;
  }
  /* The newest trip opens the page; the rest follow in threes, with the
     odd ones out made wider. */
  .made li:first-child,
  .made li:nth-child(2):nth-last-child(3n + 1) {
    grid-column: 1 / -1;
  }
  .made li:nth-child(2):nth-last-child(3n + 2),
  .made li:nth-child(3):nth-last-child(3n + 1) {
    grid-column: span 3;
  }
  .made a {
    position: relative;
    display: block;
    height: 19rem;
    overflow: hidden;
    border-radius: 16px;
    background: var(--panel);
    color: #fff;
    text-decoration: none;
  }
  .made li:first-child a {
    height: clamp(20rem, 52vh, 32rem);
  }
  .made a.blank,
  .made li:first-child a.blank {
    display: flex;
    align-items: center;
    height: auto;
    min-height: 9rem;
    border: 1.5px dashed var(--line);
    background: var(--panel);
    color: var(--ink);
  }
  .made a.blank:hover {
    border-color: var(--leaf);
  }
  .made img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: 50% 60%;
    transition: transform 0.5s;
  }
  .made a:hover img {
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
  .made li:first-child strong {
    font-size: clamp(1.8rem, 4vw, 3rem);
  }
  .made li:first-child a.blank strong {
    font-size: clamp(1.45rem, 3vw, 2rem);
  }
  .tag {
    justify-self: start;
    margin-top: 0.4rem;
    padding: 0.1rem 0.7rem;
    border-radius: 999px;
    background: #fff;
    color: #17623d;
    font-size: 0.875rem;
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
  .empty {
    max-width: 36rem;
    margin-top: 0.75rem;
  }
  @media (max-width: 52rem) {
    .made li {
      grid-column: 1 / -1 !important;
    }
  }
  @media (max-width: 34rem) {
    header {
      gap: 0.2rem;
      padding-inline: 0.75rem;
    }
    .brand {
      gap: 0.4rem;
      font-size: 1.1rem;
    }
    .brand img {
      width: 26px;
      height: 26px;
    }
    .library {
      min-height: 2.5rem;
      padding: 0.45rem 0.6rem;
      font-size: 0.9rem;
    }
    .people span {
      display: none;
    }
    .dates {
      grid-template-columns: 1fr;
    }
  }
</style>
