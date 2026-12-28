<script lang="ts">
  // Split a found trip at a day, or join it with one close by.
  import { ask, type Found, type FoundDay } from "../lib/api";
  import { app, photo } from "../lib/app.svelte";
  import { count, dates, weekday } from "../lib/words";
  import Dialog from "./Dialog.svelte";

  let { trip, others, undo, close }: { trip: Found; others: Found[]; undo: () => void; close: () => void } = $props();

  let days = $state<FoundDay[] | null>(null);
  let busy = $state(false);
  void app.attempt(() => ask<FoundDay[]>(`found/${trip.id}/days`)).then((d) => (days = d ?? []));

  async function change(what: "split" | "join", body: unknown, said: string) {
    busy = true;
    const done = await app.attempt(async () => {
      await ask(`found/${trip.id}/${what}`, body);
      return true;
    });
    busy = false;
    if (!done) return;
    close();
    await app.attempt(() => app.lists());
    app.say(said, false, { label: "Undo", run: undo });
  }
</script>

<Dialog title={trip.title} {close}>
  <p class="quiet">{dates(trip.start, trip.end)}, {count(trip.photos, "photo")}</p>

  <h3>Split into two trips</h3>
  {#if days && days.length < 2}
    <p class="quiet">This trip is one day, so there is nothing to split.</p>
  {:else if days}
    <p class="quiet">Choose where the second trip starts.</p>
    <ol>
      {#each days as day, i (day.date)}
        <li>
          <img src={photo(day.first)} alt="" loading="lazy" />
          <span class="what">{weekday(day.date)}<span class="quiet">{count(day.photos, "photo")}</span></span>
          {#if i}
            <button class="button" disabled={busy} aria-label="Split here, from {weekday(day.date)}" onclick={() => change("split", { day: day.date }, "Now it's two trips.")}>Split here</button>
          {/if}
        </li>
      {/each}
    </ol>
  {:else}
    <p class="quiet">Looking at the days.</p>
  {/if}

  <h3>Join with another</h3>
  {#if others.length}
    <ul>
      {#each others as other (other.id)}
        <li>
          {#if other.cover}<img src={photo(other.cover)} alt="" loading="lazy" />{/if}
          <span class="what"><bdi>{other.title}</bdi><span class="quiet">{dates(other.start, other.end)}</span></span>
          <button class="button" disabled={busy} aria-label="Join with {other.title}" onclick={() => change("join", { with: other.id }, "Now they're one trip.")}>Join</button>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="quiet">No other found trip is within two weeks of this one.</p>
  {/if}
</Dialog>

<style>
  h3 {
    margin-top: 1.5rem;
    font-size: 1.1rem;
  }
  ol,
  ul {
    display: grid;
    gap: 0.6rem;
    margin-top: 0.75rem;
  }
  li {
    display: flex;
    align-items: center;
    gap: 0.9rem;
  }
  img {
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
</style>
