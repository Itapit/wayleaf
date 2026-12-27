<script lang="ts">
  import { ask, photo, type Trip } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import { count, dates } from "../lib/words";
  import Dialog from "../parts/Dialog.svelte";
  import Icon from "../parts/Icon.svelte";
  import Sketch from "../parts/Sketch.svelte";
  import Working from "../parts/Working.svelte";

  const scan = $derived(app.jobs.find((j) => ["scan", "places", "reread"].includes(j.kind)));
  const years = $derived.by(() => {
    const out = new Map<string, NonNullable<typeof app.found>>();
    for (const trip of (app.found ?? []).filter((t) => !t.trip)) {
      const year = trip.start.slice(0, 4);
      out.set(year, [...(out.get(year) ?? []), trip]);
    }
    return [...out];
  });
  const made = $derived(app.trips ?? []);

  let making = $state<string | null>(null);
  let dating = $state<{ start: string; end: string } | null>(null);
  async function make(from: { journey: string } | { start: string; end: string }) {
    making = "journey" in from ? from.journey : "dates";
    const trip = await app.attempt(() => ask<Trip>("trips", from));
    making = null;
    if (trip) {
      dating = null;
      void app.lists();
      app.go(`/trip/${trip.id}`);
    }
  }
</script>

<svelte:head><title>Wayleaf</title></svelte:head>
<header>
  <span class="brand"><img src="/leaf.svg" alt="" width="30" height="30" />Wayleaf</span>
  <span class="space"></span>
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
      <a class="button" href="/preview" {@attach link}><Icon name="globe" size={18} />Site with all trips</a>
    </div>
    <ul class="made">
      {#each made as trip (trip.id)}
        <li>
          <a href="/trip/{trip.id}" {@attach link}>
            {#if trip.cover}<img src={photo(trip.cover, "m")} alt="" />{/if}
            <span class="words">
              <span class="sketch"><Sketch line={trip.sketch} size={56} /></span>
              <strong><bdi>{trip.title}</bdi></strong>
              <span>{dates(trip.start, trip.end)}</span>
              {#if trip.published}<span class="tag">{trip.changed_since_published ? "Published, changed since" : "Published"}</span>{/if}
            </span>
          </a>
        </li>
      {/each}
    </ul>
  {/if}

  <section>
    <div class="head">
      <h2 class="big">{!years.length && app.found?.length ? "Every trip found is above" : made.length ? "More trips in your photos" : "Trips in your photos"}</h2>
      <button class="button" onclick={() => (dating = { start: "", end: "" })}><Icon name="plus" size={18} />Trip from dates</button>
    </div>
    {#each years as [year, trips] (year)}
      <div class="year">
        <h2>{year}</h2>
        <ul>
          {#each trips as trip (trip.id)}
            <li>
              <button class="cover" disabled={making !== null} aria-label="Make a trip of {trip.title}" onclick={() => make({ journey: trip.id })}>
                {#if trip.cover}<img src={photo(trip.cover, "m")} alt="" loading="lazy" />{/if}
                <span class="sketch"><Sketch line={trip.sketch} /></span>
                <span class="make">{making === trip.id ? "Choosing photos" : "Make a trip"}</span>
              </button>
              <h3><bdi>{trip.title}</bdi></h3>
              <p class="quiet">{dates(trip.start, trip.end)}, {count(trip.photos, "photo")}</p>
            </li>
          {/each}
        </ul>
      </div>
    {:else}
      {#if app.found && !app.found.length && !scan}
        <p class="quiet empty">
          No trips found yet. Wayleaf finds a trip when photos with a location were taken away from where most of your photos are.
        </p>
      {/if}
    {/each}
  </section>
</main>

{#if dating}
  <Dialog title="Trip from dates" close={() => (dating = null)}>
    <div class="dates">
      <label><span class="label">First day</span><input class="field" type="date" bind:value={dating.start} /></label>
      <label><span class="label">Last day</span><input class="field" type="date" bind:value={dating.end} min={dating.start} /></label>
    </div>
    {#snippet foot()}
      <button class="button" onclick={() => (dating = null)}>Cancel</button>
      <button class="button main" disabled={!dating?.start || !dating?.end || dating.end < dating.start || making !== null} onclick={() => make($state.snapshot(dating!))}>Make a trip</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    padding: 0.8rem var(--gap);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    font-size: 1.25rem;
    font-weight: 500;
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
  }
  .library:hover {
    background: var(--panel);
  }
  main {
    padding: 0.5rem var(--gap) 5rem;
  }
  section {
    margin-top: 1.5rem;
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
    height: clamp(19rem, 48vh, 30rem);
  }
  .made img {
    width: 100%;
    height: 100%;
    object-fit: cover;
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
  .words strong {
    font-size: 1.5rem;
    font-weight: 600;
    line-height: 1.2;
    text-align: start;
  }
  .made li:first-child strong {
    font-size: clamp(1.8rem, 4vw, 3rem);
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
  .year {
    display: grid;
    grid-template-columns: 5rem 1fr;
    gap: 1rem;
    margin-top: 1.5rem;
  }
  .year h2 {
    position: sticky;
    top: 1rem;
    align-self: start;
    color: var(--quiet);
    font-size: 1.25rem;
    font-weight: 400;
  }
  ul {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(17rem, 100%), 1fr));
    gap: 1.75rem 1.25rem;
  }
  .cover {
    position: relative;
    display: block;
    width: 100%;
    padding: 0;
    border: 0;
    aspect-ratio: 4 / 3;
    margin-bottom: 0.6rem;
    overflow: hidden;
    border-radius: 12px;
    background: var(--panel);
  }
  .cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .sketch {
    position: absolute;
    right: 0.6rem;
    bottom: 0.6rem;
    color: #fff;
    filter: drop-shadow(0 0 2px rgb(0 0 0 / 0.7));
  }
  .make {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: rgb(10 30 20 / 0.5);
    color: #fff;
    font-weight: 500;
    opacity: 0;
    transition: opacity 0.15s;
  }
  .cover:hover .make,
  .cover:focus-visible .make,
  .cover:disabled .make {
    opacity: 1;
  }
  h3 {
    font-size: 1.1rem;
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
  @media (hover: none) {
    .make {
      inset: auto auto 0.6rem 0.6rem;
      padding: 0.25rem 0.8rem;
      border-radius: 999px;
      opacity: 1;
    }
  }
  @media (max-width: 40rem) {
    .year {
      grid-template-columns: 1fr;
      gap: 0.6rem;
    }
    .year h2 {
      position: static;
    }
  }
</style>
