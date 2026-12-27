<script lang="ts">
  import { ask, photo, type Photo } from "../lib/api";
  import { added, type Editing } from "../lib/editing.svelte";
  import { app } from "../lib/app.svelte";
  import { clock, count, weekday } from "../lib/words";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  let { editing, day, close }: { editing: Editing; day: number; close: () => void } = $props();

  let all = $state<Photo[] | null>(null);
  // svelte-ignore state_referenced_locally
  const date = editing.trip.days[day]!.date;
  void app.attempt(async () => (all = await ask<Photo[]>(`trips/${editing.trip.id}/photos`)));
  const here = $derived((all ?? []).filter((p) => p.taken?.startsWith(date)));
  const used = $derived(editing.used);

  function toggle(p: Photo) {
    const days = editing.trip.days;
    if (used.has(p.id)) {
      for (const d of days) d.photos = d.photos.filter((x) => x.id !== p.id);
      if (editing.trip.cover === p.id) editing.trip.cover = null;
    } else {
      // Among the others by time, where it most likely belongs.
      const list = days[day]!.photos;
      let at = list.findIndex((x) => (x.taken ?? "") > (p.taken ?? ""));
      if (at < 0) at = list.length;
      list.splice(at, 0, added(p));
    }
    editing.changed();
  }
</script>

<Dialog title={weekday(date)} {close} wide>
  {#if all}
    <p class="quiet">{count(here.length, "photo")} taken that day. Choose the ones for the story.</p>
    <div class="grid">
      {#each here as p (p.id)}
        <button aria-pressed={used.has(p.id)} aria-label="Photo from {clock(p.taken)}{p.city ? `, ${p.city}` : ''}" class={{ used: used.has(p.id) }} onclick={() => toggle(p)}>
          <img src={photo(p.id)} alt="" loading="lazy" />
          <span class="mark"><Icon name="check" size={18} /></span>
          <span class="time">{clock(p.taken)}</span>
        </button>
      {:else}
        <p>No photos were taken that day.</p>
      {/each}
    </div>
  {/if}
  {#snippet foot()}
    <button class="button main" onclick={close}>Done</button>
  {/snippet}
</Dialog>

<style>
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(9rem, 1fr));
    gap: 6px;
    margin-top: 1rem;
  }
  button:not(.button) {
    position: relative;
    aspect-ratio: 1;
    padding: 0;
    overflow: hidden;
    border: 0;
    border-radius: 6px;
    background: var(--panel);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    transition: transform 0.15s, border-radius 0.15s;
  }
  .used {
    background: var(--leaf-soft) !important;
  }
  .used img {
    border-radius: 8px;
    transform: scale(0.86);
  }
  .mark {
    position: absolute;
    top: 0.4rem;
    left: 0.4rem;
    display: grid;
    place-items: center;
    width: 1.6rem;
    height: 1.6rem;
    border: 2px solid #fff;
    border-radius: 50%;
    background: rgb(0 0 0 / 0.3);
    color: transparent;
  }
  .used .mark {
    border-color: transparent;
    background: var(--leaf);
    color: var(--on-leaf);
  }
  .time {
    position: absolute;
    right: 0.4rem;
    bottom: 0.35rem;
    padding: 0 0.4rem;
    border-radius: 5px;
    background: rgb(0 0 0 / 0.55);
    color: #fff;
    font-size: 0.8125rem;
  }
</style>
