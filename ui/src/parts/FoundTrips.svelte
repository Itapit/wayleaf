<script lang="ts">
  // Trips Wayleaf found in the photos, for the person to say yes or no to.
  import { tick } from "svelte";
  import { ask, type Found } from "../lib/api";
  import { app, photo } from "../lib/app.svelte";
  import { count, dates } from "../lib/words";
  import ChangeFound from "./ChangeFound.svelte";
  import Icon from "./Icon.svelte";
  import Sketch from "./Sketch.svelte";

  let { making, make }: { making: string | null; make: (id: string) => void } = $props();

  /** A year shows this many until asked for more. */
  const FEW = 6;

  const all = $derived((app.found ?? []).filter((t) => !t.trip && !t.not));
  const nots = $derived((app.found ?? []).filter((t) => !t.trip && t.not));
  let wanted = $state("");
  let whole = $state<string[]>([]);
  let showNots = $state(false);
  let changing = $state<string | null>(null);
  const changed = $derived(all.find((t) => t.id === changing));

  const shown = $derived.by(() => {
    const words = wanted.toLowerCase().split(/\s+/).filter(Boolean);
    return all.filter((t) => {
      const about = `${t.title} ${dates(t.start, t.end)} ${month(t.start)}`.toLowerCase();
      return words.every((w) => about.includes(w));
    });
  });
  const years = $derived.by(() => {
    const out = new Map<string, Found[]>();
    for (const trip of shown) {
      const year = trip.start.slice(0, 4);
      out.set(year, [...(out.get(year) ?? []), trip]);
    }
    // The surest first; equals stay newest first.
    return [...out].map(([year, trips]) => ({
      year,
      trips: trips.toSorted((a, b) => b.sure - a.sure),
      few: !wanted && trips.length > FEW + 2 && !whole.includes(year),
    }));
  });
  const month = (iso: string) => new Intl.DateTimeFormat("en-GB", { month: "long" }).format(new Date(`${iso.slice(0, 10)}T12:00:00`));

  let section: HTMLElement;
  async function say(trip: Found, answer: "not" | "yes") {
    const buttons = () => [...section.querySelectorAll<HTMLElement>(answer === "not" ? "[data-not]" : "[data-yes]")];
    const at = buttons().findIndex((b) => (b.dataset.not ?? b.dataset.yes) === trip.id);
    const done = await app.attempt(async () => {
      await ask(`found/${trip.id}/${answer}`, {});
      await app.lists();
      return true;
    });
    if (!done) return;
    if (answer === "not") app.say(`${trip.title} won't be shown as a trip.`, false, { label: "Undo", run: undo });
    // Its button is gone: go on with the next one.
    await tick();
    const left = buttons();
    (left[Math.min(at, left.length - 1)] ?? section.querySelector("h2"))?.focus();
  }
  function undo() {
    app.notice = null;
    void app.attempt(async () => {
      await ask("found/undo", {});
      await app.lists();
    });
  }
  function jump(year: string) {
    const heading = document.getElementById(`year-${year}`);
    heading?.scrollIntoView({ block: "start" });
    heading?.focus({ preventScroll: true });
  }
</script>

<section bind:this={section}>
  {#if !app.found}
    <p class="quiet" role="status">Looking for trips in your photos.</p>
  {:else if all.length}
    <h2 class="big" tabindex="-1">{all.length === 1 ? "Is this a trip?" : "Are these trips?"}</h2>
    <p class="quiet about">Wayleaf found {all.length === 1 ? "it" : "them"} in your photos. Make the ones you like, and say which aren't trips.</p>
  {:else if app.trips?.length && app.found?.length}
    <h2 class="big" tabindex="-1">No more trips to look at</h2>
  {/if}

  {#if all.length > FEW}
    <div class="find">
      <input class="field" type="search" dir="auto" aria-label="Find a trip" placeholder="Find a place, month or year" bind:value={wanted} />
      {#if years.length > 1}
        <nav aria-label="Years">
          {#each years as { year } (year)}<button class="chip" onclick={() => jump(year)}>{year}</button>{/each}
        </nav>
      {/if}
    </div>
    {#if !shown.length}<p class="quiet">Nothing found for that.</p>{/if}
  {/if}

  {#each years as { year, trips, few } (year)}
    <div class="year">
      <h3 class="of" id="year-{year}" tabindex="-1">{year}</h3>
      <div>
        <ul>
          {#each few ? trips.slice(0, FEW) : trips as trip (trip.id)}
            <li>
              <!-- For the mouse; the button below says the same. -->
              <button class="cover" tabindex="-1" aria-hidden="true" disabled={making !== null} onclick={() => make(trip.id)}>
                {#if trip.cover}<img src={photo(trip.cover, "m")} alt="" loading="lazy" />{/if}
                <span class="sketch"><Sketch line={trip.sketch} /></span>
                {#if making === trip.id}<span class="busy">Choosing photos</span>{/if}
              </button>
              <h4><bdi>{trip.title}</bdi></h4>
              <p class="quiet">{dates(trip.start, trip.end)}, {count(trip.photos, "photo")}</p>
              <div class="answers">
                <button class="button small yes" disabled={making !== null} aria-label="Make this trip: {trip.title}" onclick={() => make(trip.id)}>Make this trip</button>
                <button class="button small" data-not={trip.id} aria-label="Not a trip: {trip.title}" onclick={() => say(trip, "not")}>Not a trip</button>
                <button class="round" aria-label="Split or join {trip.title}" title="Split or join" onclick={() => (changing = trip.id)}><Icon name="more" /></button>
              </div>
            </li>
          {/each}
        </ul>
        {#if few}
          <button class="button rest" onclick={() => (whole = [...whole, year])}>Show {trips.length - FEW} more from {year}</button>
        {/if}
      </div>
    </div>
  {/each}

  {#if nots.length}
    <div class="nots">
      <button class="button bare" aria-expanded={showNots} onclick={() => (showNots = !showNots)}>
        {showNots ? "Hide" : "Show"} {nots.length === 1 ? "the one that isn't a trip" : `the ${nots.length} that aren't trips`}
      </button>
      {#if showNots}
        <ul class="rows">
          {#each nots as trip (trip.id)}
            <li>
              {#if trip.cover}<img src={photo(trip.cover)} alt="" loading="lazy" />{/if}
              <span class="what"><bdi>{trip.title}</bdi><span class="quiet">{dates(trip.start, trip.end)}, {count(trip.photos, "photo")}</span></span>
              <button class="button small" data-yes={trip.id} aria-label="Bring back {trip.title}" onclick={() => say(trip, "yes")}>Bring back</button>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
</section>

{#if changed}
  <ChangeFound trip={changed} others={all.filter((t) => changed.near.includes(t.id))} {undo} close={() => (changing = null)} />
{/if}

<style>
  section {
    margin-top: 1.5rem;
  }
  .big {
    font-size: 1.5rem;
  }
  h2:focus,
  .of:focus {
    outline: none;
  }
  .about {
    max-width: 40rem;
    margin-top: 0.3rem;
  }
  .find {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
    margin-top: 1rem;
  }
  .find input {
    flex: 1 1 16rem;
    max-width: 24rem;
  }
  nav {
    display: flex;
    gap: 0.35rem;
    min-width: 0;
    padding: 4px;
    overflow-x: auto;
  }
  .chip {
    flex: none;
    min-height: 2.5rem;
    padding: 0.3rem 0.9rem;
    border: 0;
    border-radius: 999px;
    background: var(--panel);
  }
  .chip:hover {
    background: var(--leaf-soft);
  }
  .year {
    display: grid;
    grid-template-columns: 5rem 1fr;
    gap: 1rem;
    margin-top: 1.75rem;
  }
  .of {
    position: sticky;
    top: 1rem;
    align-self: start;
    scroll-margin-top: 1rem;
    color: var(--quiet);
    font-size: 1.25rem;
    font-weight: 400;
  }
  ul {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(18rem, 100%), 1fr));
    gap: 2rem 1.25rem;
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
  .busy {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: rgb(10 30 20 / 0.5);
    color: #fff;
    font-weight: 500;
  }
  h4 {
    margin: 0;
    font-size: 1.1rem;
    font-weight: 500;
    line-height: 1.3;
  }
  .answers {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    margin-top: 0.6rem;
  }
  .small {
    min-height: 2.5rem;
    padding: 0.3rem 0.85rem;
    font-size: 0.95rem;
  }
  .yes {
    border-color: transparent;
    background: var(--leaf-soft);
    color: var(--leaf-strong);
  }
  .yes:hover {
    background: var(--leaf);
    color: var(--on-leaf);
  }
  .answers .round {
    margin-inline-start: auto;
  }
  .rest {
    margin-top: 1.25rem;
  }
  .nots {
    margin-top: 2.5rem;
  }
  .nots .bare {
    margin-inline-start: -1.1rem;
    color: var(--quiet);
  }
  .rows {
    grid-template-columns: 1fr;
    gap: 0.75rem;
    max-width: 40rem;
    margin-top: 0.75rem;
  }
  .rows li {
    display: flex;
    align-items: center;
    gap: 0.9rem;
  }
  .rows img {
    width: 4rem;
    height: 3rem;
    flex: none;
    border-radius: 8px;
    object-fit: cover;
  }
  .what {
    display: grid;
    flex: 1;
    min-width: 0;
  }
  @media (max-width: 40rem) {
    .year {
      grid-template-columns: 1fr;
      gap: 0.6rem;
    }
    .of {
      position: static;
    }
  }
</style>
