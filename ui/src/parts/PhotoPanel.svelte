<script lang="ts">
  import { ask, type Built, type Settings, type Size } from "../lib/api";
  import { added, aspect, type Editing } from "../lib/editing.svelte";
  import { app } from "../lib/app.svelte";
  import { find, move } from "../lib/order";
  import { clock, weekday } from "../lib/words";
  import Cropper from "./Cropper.svelte";
  import Framed from "./Framed.svelte";
  import Icon from "./Icon.svelte";
  import Trim from "./Trim.svelte";
  import Working from "./Working.svelte";
  let { editing, id, built, select, close }: { editing: Editing; id: number; built: Built | null; select: (id: number | null) => void; close?: () => void } = $props();

  const spot = $derived(find(editing.trip.days, id));
  const p = $derived(spot && editing.trip.days[spot.day]!.photos[spot.index]!);
  const allPhotos = $derived(editing.trip.days.flatMap((d) => d.photos));
  const pos = $derived(allPhotos.findIndex((x) => x.id === id));
  const canPrev = $derived(pos > 0);
  const canNext = $derived(pos >= 0 && pos < allPhotos.length - 1);
  const now = $derived(app.making.now);
  const job = $derived(now?.photo && now.photo === p?.hash ? app.jobs.find((j) => j.id === now.job) : undefined);
  const waiting = $derived(app.making.waiting.some((w) => w.trip === editing.trip.id && w.photo === p?.hash));
  let settings = $state<Settings | null>(null);
  let cropping = $state(false);
  void app.attempt(async () => (settings = await ask<Settings>("settings")));

  const sizes: [Size, string][] = [["auto", "Fits in"], ["wide", "Full width"], ["small", "Small"]];
  const from = { you: "", local: "Written by the model on this computer", facts: "Put together from the place and time" };
  const film = $derived(p?.video !== undefined);
  const why = {
    tool: "Not on the site yet. The trip's page says what it needs.",
    unread: "This video can't be read, so the site doesn't have it.",
    room: "The site has no room left for it. Play a shorter part, or allow bigger sites in Settings.",
  };
  const left = $derived(film ? built?.without?.find((w) => w.hash === p?.hash)?.why : undefined);
  const yours = $derived(!!p?.caption && p.caption_by === "you");

  async function writeCaption() {
    if (!p) return;
    await editing.save();
    if (editing.saving !== "saved") return;
    await app.attempt(() => ask(`trips/${editing.trip.id}/captions`, { with: "local", photo: p.id }));
  }

  function go(by: number) {
    const next = allPhotos[pos + by];
    if (next) select(next.id);
  }
  function shift(by: number) {
    if (!spot) return;
    const days = editing.trip.days;
    let to = { day: spot.day, index: spot.index + (by > 0 ? 2 : -1) };
    if (to.index < 0) {
      if (spot.day === 0) return;
      to = { day: spot.day - 1, index: days[spot.day - 1]!.photos.length };
    } else if (to.index > days[spot.day]!.photos.length) {
      if (spot.day === days.length - 1) return;
      to = { day: spot.day + 1, index: 0 };
    }
    move(days, spot, to);
    editing.changed();
  }
  function remove() {
    if (!spot || !p) return;
    const day = editing.trip.days[spot.day]!;
    const what = film ? "video" : "photo";
    const next = day.photos[spot.index + 1] ?? day.photos[spot.index - 1];
    day.photos.splice(spot.index, 1);
    if (editing.trip.cover === id) editing.trip.cover = null;
    editing.changed();
    select(next?.id ?? null);
    app.say(`Taken out of the trip. The ${what} itself stays.`, false, { label: "Undo", run: () => editing.undo() });
  }
</script>

{#if p && spot}
  <div class="top">
    <button class="button bare" onclick={() => select(null)}><Icon name="back" size={18} />Trip</button>
    <span class="nav">
      <button class="round" aria-label="Photo before" disabled={!canPrev} onclick={() => go(-1)}><Icon name="back" /></button>
      <button class="round" aria-label="Photo after" disabled={!canNext} onclick={() => go(1)}><Icon name="next" /></button>
      {#if close}
        <button class="round close-sheet" aria-label="Close" onclick={close}><Icon name="close" /></button>
      {/if}
    </span>
  </div>
  {#if film && !p.missing}
    {#key p.id}<Trim {p} changed={() => editing.changed()} />{/key}
  {:else}
    <div class="view" style:aspect-ratio={aspect(p)}><Framed {p} size="m" /></div>
  {/if}
  {#if left}<p class="left">{why[left]}</p>{/if}
  <p class="quiet facts">
    {p.taken ? `${weekday(p.taken)}, ${clock(p.taken)}` : "Time unknown"}{p.city ? `, ${p.city}` : ""}
  </p>

  <label>
    <span class="label">Caption</span>
    <textarea
      class="field"
      rows="2"
      dir="auto"
      maxlength="400"
      bind:value={p.caption}
      oninput={() => {
        // Also when nothing is left: then it stays without one.
        p.caption_by = "you";
        editing.changed();
      }}
    ></textarea>
  </label>
  {#if p.caption && p.caption_by && from[p.caption_by]}<p class="quiet by">{from[p.caption_by]}. Edit it to make it yours.</p>{/if}

  {#if job}
    <div class="caption-job"><Working {job} /></div>
  {:else if waiting}
    <p class="quiet by" role="status">Its caption is written next.</p>
  {:else if !film && !yours && !p.missing && settings?.models.pen.installed}
    <div class="caption-actions">
      <button class="button small" onclick={writeCaption}>
        <Icon name="wand" size={16} />{p.caption ? "Write again" : "Write a caption"}
      </button>
    </div>
  {/if}

  <fieldset>
    <legend class="label">In the collage</legend>
    <div class="choices">
      {#each sizes as [size, name] (size)}
        <label><input type="radio" name="size" value={size} bind:group={p.size} onchange={() => editing.changed()} /><span>{name}</span></label>
      {/each}
    </div>
  </fieldset>

  <div class="actions">
    {#if !film}
    <button class="button" disabled={p.missing} onclick={() => (cropping = true)}><Icon name="crop" size={18} />Crop</button>
    <button class="button" disabled={editing.trip.cover === id} onclick={() => { editing.trip.cover = id; editing.changed(); }}>
      <Icon name="photo" size={18} />{editing.trip.cover === id ? "This is the cover" : "Make cover"}
    </button>
    {/if}
    <button class="button" disabled={!canPrev} onclick={() => shift(-1)}><Icon name="left" size={18} />Earlier</button>
    <button class="button" disabled={!canNext} onclick={() => shift(1)}>Later<Icon name="right" size={18} /></button>
    <button class="button bad" onclick={remove}><Icon name="close" size={18} />Take out</button>
  </div>

  {#if cropping}
    <Cropper {p} close={() => (cropping = false)} done={(crop) => { p.crop = crop; cropping = false; editing.changed(); }} />
  {/if}
{/if}

<style>
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 0 -0.4rem 0.5rem;
  }
  .nav {
    display: inline-flex;
    align-items: center;
  }
  .close-sheet {
    display: none;
  }
  .view {
    position: relative;
    max-height: 40vh;
    max-width: 100%;
    margin: 0 auto;
    overflow: hidden;
    border-radius: 8px;
    background: var(--panel);
  }
  @media (max-width: 62rem) {
    .top {
      position: sticky;
      z-index: 2;
      top: 0;
      margin: 0 -1.25rem 0.65rem;
      padding: 0.55rem 0.75rem 0.45rem 0.85rem;
      border-bottom: 1px solid var(--line);
      background: var(--page);
    }
    .close-sheet {
      display: inline-grid;
    }
    .view {
      max-height: 24vh;
    }
  }
  .facts {
    margin: 0.6rem 0 1.1rem;
    font-size: 0.9375rem;
  }
  .left {
    margin-top: 0.7rem;
    padding: 0.6rem 0.8rem;
    border-radius: 10px;
    background: var(--panel);
  }
  .by {
    margin-top: 0.3rem;
    font-size: 0.875rem;
  }
  .caption-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.45rem;
    margin-top: 0.55rem;
  }
  .caption-actions .small {
    padding: 0.35rem 0.7rem;
    font-size: 0.875rem;
  }
  .caption-job {
    margin-top: 0.55rem;
  }
  fieldset {
    margin: 1.1rem 0;
    padding: 0;
    border: 0;
  }
  .choices {
    display: flex;
    padding: 3px;
    border-radius: 12px;
    background: var(--panel);
  }
  .choices label {
    flex: 1;
    text-align: center;
  }
  .choices input {
    position: absolute;
    opacity: 0;
  }
  .choices span {
    display: block;
    padding: 0.4rem 0.3rem;
    border-radius: 9px;
    cursor: pointer;
  }
  .choices input:checked + span {
    background: var(--raised);
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.18);
    font-weight: 500;
  }
  .choices input:focus-visible + span {
    outline: 3px solid var(--leaf);
  }
  .actions {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.5rem;
  }
  .actions .button {
    padding-inline: 0.5rem;
  }
  .actions .bad {
    grid-column: 1 / -1;
  }
</style>
