<script lang="ts">
  // The trip's words and photos, day by day.
  import type { Editing } from "../lib/editing.svelte";
  import { count, dates, megabytes, weekday } from "../lib/words";
  import Captions from "./Captions.svelte";
  import DayPhotos from "./DayPhotos.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    editing: Editing;
    /** Captions are being written: the words belong to the model until then. */
    busy: boolean;
    importing: boolean;
    /** How big the site is, once there is one. */
    bytes: number | null;
    select: (id: number) => void;
    /** For one day, or the whole trip. */
    choose: (day: number | "trip") => void;
    add: () => void;
    redate: () => void;
  }
  let { editing, busy, importing, bytes, select, choose, add, redate }: Props = $props();
  const trip = $derived(editing.trip);
  const photos = $derived(trip.days.reduce((n, d) => n + d.photos.length, 0));

  /** A text box as tall as what's in it. */
  const grow = (text: string) => (node: HTMLTextAreaElement) => {
    void text;
    node.style.height = "auto";
    node.style.height = `${node.scrollHeight + 2}px`;
  };
</script>

<div class="words" inert={busy}>
  <label>
    <span class="label">Title</span>
    <textarea class="field title" rows="1" dir="auto" maxlength="120" data-word="title" bind:value={trip.title} oninput={() => editing.changed()} onkeydown={(e) => e.key === "Enter" && e.preventDefault()} {@attach grow(trip.title)}></textarea>
  </label>
  <label>
    <span class="label">Line under the title</span>
    <textarea class="field" rows="1" dir="auto" maxlength="200" data-word="subtitle" bind:value={trip.subtitle} oninput={() => editing.changed()} onkeydown={(e) => e.key === "Enter" && e.preventDefault()} {@attach grow(trip.subtitle)}></textarea>
  </label>
  <label>
    <span class="label">Opening words</span>
    <textarea class="field" rows="2" dir="auto" maxlength="4000" placeholder="How did it begin?" data-word="intro" bind:value={trip.intro} oninput={() => editing.changed()} {@attach grow(trip.intro)}></textarea>
  </label>
  <div class="about">
    <button class="button" onclick={redate}>{trip.days.length ? dates(trip.start, trip.end) : "No dates yet"}</button>
    {#if trip.days.length}
      <button class="button" onclick={() => choose("trip")}><Icon name="photo" size={18} />Choose photos</button>
      <button class="button" disabled={importing} onclick={add}><Icon name="plus" size={18} />Add photos</button>
    {/if}
  </div>
  <p class="quiet">{photos ? count(photos, "photo") : "No photos yet"}{photos && bytes ? `, ${megabytes(bytes)}` : ""}</p>
</div>

{#if photos}<div class="captions"><Captions {editing} /></div>{/if}

<div inert={busy}>
  {#each trip.days as day, i (day.date)}
    <section class="day">
      <h2>{weekday(day.date)}</h2>
      <input class="field" dir="auto" aria-label="Title of {weekday(day.date)}" placeholder="Name this day" maxlength="120" data-word="day-{i + 1}-title" bind:value={day.title} oninput={() => { day.yours = true; editing.changed(); }} />
      <textarea class="field" rows="1" dir="auto" aria-label="Story of {weekday(day.date)}" placeholder="What happened?" maxlength="8000" data-word="day-{i + 1}-text" bind:value={day.text} oninput={() => { day.yours = true; editing.changed(); }} {@attach grow(day.text)}></textarea>
      <DayPhotos {editing} day={i} selected={null} {select} add={() => choose(i)} />
    </section>
  {/each}
</div>

<style>
  .words {
    display: grid;
    gap: 0.85rem;
  }
  textarea.field {
    display: block;
    overflow: hidden;
    resize: none;
  }
  .title {
    font-size: 1.15rem;
    font-weight: 500;
  }
  .about {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
  }
  .about .button {
    padding-inline: 0.85rem;
  }
  .captions,
  .day {
    margin-top: 1.6rem;
    padding-top: 1.4rem;
    border-top: 1px solid var(--line);
  }
  .day {
    display: grid;
    gap: 0.5rem;
  }
  h2 {
    color: var(--leaf);
    font-size: 1rem;
  }
</style>
