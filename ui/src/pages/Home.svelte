<script lang="ts">
  import { ask, photo } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import { count, dates } from "../lib/words";
  import Icon from "../parts/Icon.svelte";
  import Sketch from "../parts/Sketch.svelte";
  import Working from "../parts/Working.svelte";

  const scan = $derived(app.running("scan"));
  const years = $derived.by(() => {
    const out = new Map<string, NonNullable<typeof app.found>>();
    for (const trip of app.found ?? []) {
      const year = trip.start.slice(0, 4);
      out.set(year, [...(out.get(year) ?? []), trip]);
    }
    return [...out];
  });
</script>

<svelte:head><title>Wayleaf</title></svelte:head>
<header>
  <span class="brand"><img src="/leaf.svg" alt="" width="30" height="30" />Wayleaf</span>
  <span class="space"></span>
  <a class="library quiet" href="/folder" {@attach link} title={app.state?.library?.root}>
    <Icon name="folder" size={20} />
    <span>{count(app.state?.library?.photos ?? 0, "photo")}</span>
  </a>
  <button class="round" aria-label="Look for new photos" title="Look for new photos" disabled={!!scan} onclick={() => app.attempt(() => ask("library/scan", {}))}>
    <Icon name="refresh" />
  </button>
</header>

<main>
  {#if scan}<Working job={scan} />{/if}

  <section>
    <h1>Trips in your photos</h1>
    {#each years as [year, trips] (year)}
      <div class="year">
        <h2>{year}</h2>
        <ul>
          {#each trips as trip (trip.id)}
            <li>
              <div class="cover">
                {#if trip.cover}<img src={photo(trip.cover, "m")} alt="" loading="lazy" />{/if}
                <span class="sketch"><Sketch line={trip.sketch} /></span>
              </div>
              <h3><bdi>{trip.title}</bdi></h3>
              <p class="quiet">{dates(trip.start, trip.end)}, {count(trip.photos, "photo")}</p>
            </li>
          {/each}
        </ul>
      </div>
    {:else}
      {#if app.found && !scan}
        <p class="quiet empty">
          No trips found yet. Wayleaf finds a trip when photos with a location were taken away from where most of your photos are.
        </p>
      {/if}
    {/each}
  </section>
</main>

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
  h1 {
    font-size: 1.6rem;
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
  h3 {
    font-size: 1.1rem;
  }
  .empty {
    max-width: 36rem;
    margin-top: 0.75rem;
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
