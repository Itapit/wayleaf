<script lang="ts">
  import { ask, type Trip } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import { Editing } from "../lib/editing.svelte";
  import { count, dates, weekday } from "../lib/words";
  import DayPhotos from "../parts/DayPhotos.svelte";
  import Dialog from "../parts/Dialog.svelte";
  import Framed from "../parts/Framed.svelte";
  import Icon from "../parts/Icon.svelte";
  import PhotoPanel from "../parts/PhotoPanel.svelte";
  import Picker from "../parts/Picker.svelte";
  import TripPanel from "../parts/TripPanel.svelte";

  let { id }: { id: string } = $props();
  let editing = $state.raw<Editing | null>(null);
  let missing = $state("");
  let selected = $state<number | null>(null);
  let picking = $state<number | null>(null);
  let dating = $state<{ start: string; end: string } | null>(null);
  let panel = $state(false);

  $effect(() => {
    const wanted = id;
    const left = new AbortController();
    ask<Trip>(`trips/${wanted}`).then(
      (trip) => (editing = new Editing(trip)),
      (e: Error) => (missing = e.message),
    );
    const stop = app.watch((event) => {
      if (event.type === "trip" && event.id === wanted && editing?.saving === "saved")
        ask<Trip>(`trips/${wanted}`, undefined, undefined, left.signal).then((trip) => editing?.replace(trip), () => {});
    });
    return () => {
      stop();
      left.abort();
      void editing?.save();
    };
  });
  const trip = $derived(editing?.trip);
  const cover = $derived(trip && (trip.days.flatMap((d) => d.photos).find((p) => p.id === trip.cover) ?? trip.days.flatMap((d) => d.photos)[0]));
  /** Captions are being written: the words belong to the model until then. */
  const busy = $derived(!!app.running("captions", id));
  const said = { saved: "Saved", waiting: "Saving", saving: "Saving", failed: "Not saved", behind: "Changed elsewhere" };

  function key(e: KeyboardEvent) {
    const typing = (e.target as HTMLElement).matches?.("input, textarea, select");
    if (e.key === "Escape" && !document.querySelector("dialog[open]")) selected = null;
    if (typing || !(e.ctrlKey || e.metaKey) || !editing) return;
    if (e.key === "z" && !e.shiftKey) { e.preventDefault(); editing.undo(); }
    if (e.key === "y" || (e.key === "z" && e.shiftKey) || e.key === "Z") { e.preventDefault(); editing.redo(); }
  }
  /** A text box as tall as what's in it. */
  const grow = (text: string) => (node: HTMLTextAreaElement) => {
    void text;
    node.style.height = "auto";
    node.style.height = `${node.scrollHeight + 2}px`;
  };
  async function preview() {
    await editing!.save();
    if (editing!.saving === "saved") app.go(`/preview/${id}`);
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

<header>
  <a class="button bare" href="/" aria-label="Trips" {@attach link}><Icon name="back" size={18} /><span class="wide">Trips</span></a>
  {#if editing}
    <span class={["said", editing.saving]} role="status">{said[editing.saving]}</span>
    <span class="space"></span>
    <button class="round flip" aria-label="Undo" title="Undo" disabled={!editing.undoable} onclick={() => editing?.undo()}><Icon name="refresh" /></button>
    <button class="round" aria-label="Redo" title="Redo" disabled={!editing.redoable} onclick={() => editing?.redo()}><Icon name="refresh" /></button>
    <button class="button options" aria-label="Options" aria-expanded={panel} onclick={() => { panel = !panel; selected = null; }}><Icon name="gear" size={18} /><span class="wide">Options</span></button>
    <button class="button main" disabled={busy} onclick={preview}><Icon name="eye" size={18} />Preview</button>
  {/if}
</header>

{#if missing}
  <p class="lost">{missing}. <a href="/" {@attach link}>All trips</a></p>
{:else if editing && trip}
  <div class="page">
    <main inert={busy} class={{ busy }}>
      <div class="hero">
        {#if cover}<div class="picture"><Framed p={cover} size="full" /></div>{/if}
        <div class="titles">
          <textarea class="title" rows="1" dir="auto" aria-label="Title" maxlength="120" bind:value={trip.title} oninput={() => editing?.changed()} onkeydown={(e) => e.key === "Enter" && e.preventDefault()} {@attach grow(trip.title)}></textarea>
          <input class="subtitle" dir="auto" aria-label="Line under the title" placeholder="A line under the title" maxlength="200" bind:value={trip.subtitle} oninput={() => editing?.changed()} />
        </div>
      </div>
      <div class="about">
        <button class="button" onclick={() => (dating = { start: trip.start, end: trip.end })}>{dates(trip.start, trip.end)}</button>
        <span class="quiet">{count(trip.days.reduce((n, d) => n + d.photos.length, 0), "photo")}. Click one to crop or caption it, drag to reorder.</span>
      </div>
      <textarea class="intro plain" rows="1" dir="auto" aria-label="Opening words" placeholder="How did it begin? A few words to open the story." maxlength="4000" bind:value={trip.intro} oninput={() => editing?.changed()} {@attach grow(trip.intro)}></textarea>

      {#each trip.days as day, i (day.date)}
        <section class="day" id="day-{i + 1}">
          <p class="date">{weekday(day.date)}</p>
          <input class="plain name" dir="auto" aria-label="Title of {weekday(day.date)}" placeholder="Name this day" maxlength="120" bind:value={day.title} oninput={() => { day.yours = true; editing?.changed(); }} />
          <textarea class="plain" rows="1" dir="auto" aria-label="Story of {weekday(day.date)}" placeholder="What happened?" maxlength="8000" bind:value={day.text} oninput={() => { day.yours = true; editing?.changed(); }} {@attach grow(day.text)}></textarea>
          <DayPhotos {editing} day={i} {selected} select={(p) => { selected = p; panel = true; }} add={() => (picking = i)} />
        </section>
      {/each}
    </main>
    <aside class={{ open: panel }} aria-label={selected ? "Photo" : "Trip options"}>
      <button class="round shut" aria-label="Close" onclick={() => { panel = false; selected = null; }}><Icon name="close" /></button>
      {#if selected !== null}
        <PhotoPanel {editing} id={selected} select={(p) => (selected = p)} />
      {:else}
        <TripPanel {editing} />
      {/if}
    </aside>
  </div>

  {#if picking !== null}<Picker {editing} day={picking} close={() => (picking = null)} />{/if}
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
  header {
    position: sticky;
    z-index: 20;
    top: 0;
    display: flex;
    align-items: center;
    gap: 0.4rem;
    min-height: 3.6rem;
    padding: 0.4rem 1rem 0.4rem 0.5rem;
    background: var(--page);
  }
  .said {
    color: var(--quiet);
    font-size: 0.9375rem;
  }
  .said.failed,
  .said.behind {
    color: var(--bad);
  }
  .space {
    flex: 1;
  }
  .flip {
    transform: scaleX(-1);
  }
  .round:disabled {
    opacity: 0.3;
  }
  .options {
    display: none;
  }
  .lost {
    padding: 3rem var(--gap);
  }
  .page {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 21.5rem;
  }
  main {
    padding: 0 var(--gap) 8rem;
  }
  main.busy {
    cursor: progress;
  }
  .hero {
    position: relative;
    display: flex;
    align-items: flex-end;
    min-height: clamp(16rem, 44vh, 30rem);
    overflow: hidden;
    border-radius: 18px;
    background: var(--panel);
  }
  .picture {
    position: absolute;
    inset: 0;
  }
  .picture::after {
    position: absolute;
    inset: 30% 0 0;
    background: linear-gradient(transparent, rgb(0 0 0 / 0.66));
    content: "";
  }
  .titles {
    position: relative;
    width: 100%;
    padding: 1.5rem;
    color: #fff;
  }
  .titles textarea,
  .titles input {
    display: block;
    width: 100%;
    padding: 0.1rem 0.5rem;
    overflow: hidden;
    border: 1px solid transparent;
    border-radius: 8px;
    background: none;
    text-shadow: 0 1px 12px rgb(0 0 0 / 0.5);
    resize: none;
  }
  .titles :hover:is(textarea, input),
  .titles :focus {
    border-color: rgb(255 255 255 / 0.55);
  }
  .titles ::placeholder {
    color: rgb(255 255 255 / 0.75);
  }
  .title {
    font-size: clamp(2rem, 5vw, 3.4rem);
    font-weight: 600;
    line-height: 1.1;
  }
  .subtitle {
    margin-top: 0.3rem;
    font-size: 1.15rem;
  }
  .about {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4rem 0.9rem;
    margin: 1rem 0;
  }
  .plain {
    display: block;
    width: calc(100% + 1rem);
    max-width: 46rem;
    margin: 0 -0.5rem;
    padding: 0.3rem 0.5rem;
    overflow: hidden;
    border: 1px solid transparent;
    border-radius: 8px;
    background: none;
    line-height: 1.6;
    resize: none;
  }
  .plain:hover,
  .plain:focus {
    border-color: var(--line);
  }
  .plain::placeholder {
    color: var(--quiet);
    opacity: 0.8;
  }
  .day {
    margin-top: 2.75rem;
    scroll-margin-top: 4.5rem;
  }
  .date {
    color: var(--leaf);
    font-weight: 500;
  }
  .name {
    font-size: 1.6rem;
    font-weight: 500;
    line-height: 1.3;
  }
  .day :global(.photos) {
    margin-top: 0.75rem;
  }
  aside {
    position: sticky;
    top: 3.6rem;
    align-self: start;
    height: calc(100dvh - 3.6rem);
    overflow: auto;
    padding: 0.5rem 1.4rem 3rem;
    border-left: 1px solid var(--line);
    background: var(--page);
  }
  .shut {
    display: none;
  }
  .dates {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 1rem;
    margin-bottom: 0.9rem;
  }
  .warn {
    color: var(--warn);
  }
  @media (max-width: 34rem) {
    header .wide {
      display: none;
    }
    header :global(.button) {
      padding-inline: 0.8rem;
    }
  }
  @media (max-width: 62rem) {
    .options {
      display: inline-flex;
    }
    .page {
      display: block;
    }
    aside {
      position: fixed;
      z-index: 30;
      inset: auto 0 0;
      display: none;
      height: auto;
      max-height: 72dvh;
      padding-top: 1rem;
      border: 0;
      border-radius: 20px 20px 0 0;
      box-shadow: 0 0 40px rgb(0 0 0 / 0.35);
    }
    aside.open {
      display: block;
    }
    .shut {
      display: inline-grid;
      float: right;
    }
  }
</style>
