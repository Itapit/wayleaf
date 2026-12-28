<script lang="ts">
  import { ask, type Trip } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import { Editing } from "../lib/editing.svelte";
  import { count, dates, weekday } from "../lib/words";
  import AddPhotos from "../parts/AddPhotos.svelte";
  import DayPhotos from "../parts/DayPhotos.svelte";
  import Dialog from "../parts/Dialog.svelte";
  import Framed from "../parts/Framed.svelte";
  import Icon from "../parts/Icon.svelte";
  import PhotoPanel from "../parts/PhotoPanel.svelte";
  import Picker from "../parts/Picker.svelte";
  import TripPanel from "../parts/TripPanel.svelte";
  import Working from "../parts/Working.svelte";

  let { id }: { id: string } = $props();
  let editing = $state.raw<Editing | null>(null);
  let missing = $state("");
  let selected = $state<number | null>(null);
  let picking = $state<number | "trip" | null>(null);
  let adding = $state<File[] | null>(null);
  let dropping = $state(false);
  let dropDepth = 0;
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
  const totalPhotos = $derived(trip ? trip.days.reduce((n, d) => n + d.photos.length, 0) : 0);
  /** Captions are being written: the words belong to the model until then. */
  const busy = $derived(!!app.running("captions", id));
  const importing = $derived(app.jobs.find((j) => j.kind === "import" && j.trip === id && j.state === "running"));
  const said = { saved: "Saved", waiting: "Saving", saving: "Saving", failed: "Not saved", behind: "Changed elsewhere" };

  function key(e: KeyboardEvent) {
    const typing = (e.target as HTMLElement).matches?.("input, textarea, select");
    if (e.key === "Escape" && !document.querySelector("dialog[open]")) {
      selected = null;
      panel = false;
    }
    if (typing || !(e.ctrlKey || e.metaKey) || !editing) return;
    if (e.key === "z" && !e.shiftKey) { e.preventDefault(); editing.undo(); }
    if (e.key === "y" || (e.key === "z" && e.shiftKey) || e.key === "Z") { e.preventDefault(); editing.redo(); }
  }
  function hasFiles(e: DragEvent) {
    return !!e.dataTransfer?.types && [...e.dataTransfer.types].includes("Files");
  }
  function onDragEnter(e: DragEvent) {
    if (!hasFiles(e) || adding !== null) return;
    e.preventDefault();
    dropDepth += 1;
    dropping = true;
  }
  function onDragOver(e: DragEvent) {
    if (!hasFiles(e) || adding !== null) return;
    e.preventDefault();
  }
  function onDragLeave(e: DragEvent) {
    if (!dropping) return;
    if (!hasFiles(e)) return;
    dropDepth = Math.max(0, dropDepth - 1);
    if (dropDepth === 0) dropping = false;
  }
  function onDrop(e: DragEvent) {
    if (!dropping && !hasFiles(e)) return;
    e.preventDefault();
    dropDepth = 0;
    dropping = false;
    const files = e.dataTransfer?.files ? [...e.dataTransfer.files] : [];
    if (files.length && adding === null) adding = files;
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
  <a class="button bare back-link" href="/trips" aria-label="Trips" {@attach link}><Icon name="back" size={18} /><span>Trips</span></a>
  {#if editing}
    <span class={["said", editing.saving]} role="status">{said[editing.saving]}</span>
    <span class="space"></span>
    <button class="round" aria-label="Undo" title="Undo" disabled={!editing.undoable} onclick={() => editing?.undo()}><Icon name="undo" /></button>
    <button class="round" aria-label="Redo" title="Redo" disabled={!editing.redoable} onclick={() => editing?.redo()}><Icon name="redo" /></button>
    <button class="button options" aria-label="Options" title="Options" aria-expanded={panel} onclick={() => { panel = !panel; selected = null; }}><Icon name="sliders" size={18} /><span class="wide">Options</span></button>
    <button class="button main" disabled={busy} onclick={preview}><Icon name="eye" size={18} />Preview</button>
  {/if}
</header>

{#if missing}
  <p class="lost">{missing}. <a href="/trips" {@attach link}>All trips</a></p>
{:else if editing && trip}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="page" ondragenter={onDragEnter} ondragover={onDragOver} ondragleave={onDragLeave} ondrop={onDrop}>
    <main inert={busy} class={{ busy }}>
      <h1 class="hidden">{trip.title || "Trip"}</h1>
      {#if importing}
        <div class="import-job"><Working job={importing} /></div>
      {/if}
      <div class={["hero", { blank: !cover }]}>
        {#if cover}<div class="picture"><Framed p={cover} size="full" /></div>{/if}
        <div class="titles">
          <textarea class="title" rows="1" dir="auto" aria-label="Title" maxlength="120" bind:value={trip.title} oninput={() => editing?.changed()} onkeydown={(e) => e.key === "Enter" && e.preventDefault()} {@attach grow(trip.title)}></textarea>
          <input class="subtitle" dir="auto" aria-label="Line under the title" placeholder="A line under the title" maxlength="200" bind:value={trip.subtitle} oninput={() => editing?.changed()} />
        </div>
      </div>
      <div class="about">
        <button class="button" onclick={() => (dating = { start: trip.start, end: trip.end })}>
          {trip.days.length ? dates(trip.start, trip.end) : "No dates yet"}
        </button>
        {#if trip.days.length}
          <button class="button" onclick={() => (picking = "trip")}><Icon name="photo" size={18} />Choose photos</button>
          <button class="button" disabled={!!importing} onclick={() => (adding = [])}><Icon name="plus" size={18} />Add photos</button>
        {/if}
        <span class="quiet">
          {#if totalPhotos}
            {count(totalPhotos, "photo")}. Click one to crop or caption it, drag to reorder.
          {:else}
            No photos yet.
          {/if}
        </span>
      </div>
      <textarea class="intro plain" rows="1" dir="auto" aria-label="Opening words" placeholder="How did it begin? A few words to open the story." maxlength="4000" bind:value={trip.intro} oninput={() => editing?.changed()} {@attach grow(trip.intro)}></textarea>

      {#if !trip.days.length}
        <div class="starter">
          <Icon name="photo" size={32} />
          <h2>Start adding photos</h2>
          <p class="quiet">Choose photos already in Wayleaf, or drop new photo files here. Days follow from the photos.</p>
          <div class="starter-actions">
            <button class="button main" onclick={() => (picking = "trip")}><Icon name="photo" size={18} />Choose from your photos</button>
            <button class="button" disabled={!!importing} onclick={() => (adding = [])}><Icon name="plus" size={18} />Add photos</button>
          </div>
        </div>
      {:else}
        {#each trip.days as day, i (day.date)}
          <section class="day" id="day-{i + 1}">
            <p class="date">{weekday(day.date)}</p>
            <input class="plain name" dir="auto" aria-label="Title of {weekday(day.date)}" placeholder="Name this day" maxlength="120" bind:value={day.title} oninput={() => { day.yours = true; editing?.changed(); }} />
            <textarea class="plain" rows="1" dir="auto" aria-label="Story of {weekday(day.date)}" placeholder="What happened?" maxlength="8000" bind:value={day.text} oninput={() => { day.yours = true; editing?.changed(); }} {@attach grow(day.text)}></textarea>
            <DayPhotos {editing} day={i} {selected} select={(p) => { selected = p; panel = true; }} add={() => (picking = i)} />
          </section>
        {/each}
      {/if}
    </main>
    {#if panel}
      <button type="button" class="scrim" aria-label="Close panel" onclick={() => { panel = false; selected = null; }}></button>
    {/if}
    <aside class={{ open: panel }} aria-label={selected ? "Photo" : "Trip options"}>
      {#if selected !== null}
        <PhotoPanel {editing} id={selected} select={(p) => (selected = p)} close={() => { panel = false; selected = null; }} />
      {:else}
        <div class="sheet-bar">
          <span class="sheet-title">Trip options</span>
          <button class="round shut" aria-label="Close" onclick={() => { panel = false; selected = null; }}><Icon name="close" /></button>
        </div>
        <TripPanel {editing} />
      {/if}
    </aside>
  </div>

  {#if dropping}
    <div class="drop-veil" aria-hidden="true">
      <div class="drop-card">
        <Icon name="photo" size={32} />
        <strong>Drop photos to add to this trip</strong>
      </div>
    </div>
  {/if}

  {#if picking !== null}<Picker {editing} day={picking === "trip" ? null : picking} close={() => (picking = null)} />{/if}
  {#if adding !== null}
    <AddPhotos
      tripId={trip.id}
      defaultDay={trip.days[0]?.date ?? ""}
      initialFiles={adding}
      close={() => (adding = null)}
    />
  {/if}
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
  .import-job {
    margin-bottom: 1rem;
  }
  .hero {
    position: relative;
    display: flex;
    align-items: flex-end;
    min-height: clamp(18rem, 48vh, 32rem);
    overflow: hidden;
    border-radius: 18px;
    background: var(--panel);
  }
  .hero.blank {
    min-height: 11rem;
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
  .hero.blank .titles {
    color: var(--ink);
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
  .hero.blank .titles textarea,
  .hero.blank .titles input {
    text-shadow: none;
  }
  .titles :hover:is(textarea, input),
  .titles :focus {
    border-color: rgb(255 255 255 / 0.55);
  }
  .hero.blank .titles :hover:is(textarea, input),
  .hero.blank .titles :focus {
    border-color: var(--line);
  }
  .titles ::placeholder {
    color: rgb(255 255 255 / 0.75);
  }
  .hero.blank .titles ::placeholder {
    color: var(--quiet);
  }
  .title {
    font-size: clamp(2rem, 5vw, 3.4rem);
    font-weight: 600;
    line-height: 1.1;
  }
  .subtitle {
    margin-top: 0.3rem;
    min-height: 2.5rem;
    font-size: 1.15rem;
  }
  .starter {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.55rem;
    margin-top: 2rem;
    padding: 2.5rem 1.5rem;
    border: 1.5px dashed var(--line);
    border-radius: 18px;
    background: var(--panel);
    text-align: center;
  }
  .starter h2 {
    font-size: 1.25rem;
  }
  .starter p {
    max-width: 28rem;
  }
  .starter-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 0.6rem;
    margin-top: 0.65rem;
  }
  .drop-veil {
    position: fixed;
    z-index: 50;
    inset: 0;
    display: grid;
    place-items: center;
    background: rgb(12 24 18 / 0.45);
    pointer-events: none;
  }
  .drop-card {
    display: grid;
    justify-items: center;
    gap: 0.6rem;
    padding: 2rem 2.5rem;
    border: 2px dashed var(--leaf);
    border-radius: 18px;
    background: var(--page);
    color: var(--ink);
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
  .scrim {
    display: none;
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
  .sheet-bar {
    display: none;
  }
  .dates {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 1rem;
    margin-bottom: 0.9rem;
  }
  .dates label {
    min-width: 0;
  }
  .warn {
    color: var(--warn);
  }
  @media (max-width: 34rem) {
    header {
      gap: 0.2rem;
      padding-inline: 0.45rem 0.65rem;
    }
    header .wide {
      display: none;
    }
    header .back-link {
      gap: 0.2rem;
      padding-inline: 0.45rem 0.55rem;
    }
    header .said {
      font-size: 0.8125rem;
    }
    header :global(.button) {
      padding-inline: 0.65rem;
    }
    header :global(.round) {
      width: 2.5rem;
      height: 2.5rem;
    }
    .dates {
      grid-template-columns: 1fr;
    }
  }
  @media (max-width: 62rem) {
    .options {
      display: inline-flex;
    }
    .page {
      display: block;
    }
    .scrim {
      position: fixed;
      z-index: 29;
      inset: 0;
      display: block;
      width: 100%;
      height: 100%;
      padding: 0;
      border: 0;
      background: rgb(10 20 15 / 0.45);
    }
    aside {
      position: fixed;
      z-index: 30;
      inset: auto 0 0;
      display: none;
      height: auto;
      max-height: 78dvh;
      padding: 0 1.25rem calc(1.75rem + env(safe-area-inset-bottom, 0px));
      border: 0;
      border-radius: 20px 20px 0 0;
      box-shadow: 0 -8px 36px rgb(0 0 0 / 0.32);
    }
    aside.open {
      display: block;
    }
    .sheet-bar {
      position: sticky;
      z-index: 2;
      top: 0;
      display: flex;
      align-items: center;
      justify-content: space-between;
      margin: 0 -1.25rem 0.75rem;
      padding: 0.65rem 0.75rem 0.5rem 1.25rem;
      border-bottom: 1px solid var(--line);
      background: var(--page);
    }
    .sheet-title {
      font-weight: 500;
      color: var(--quiet);
      font-size: 0.9375rem;
    }
  }
</style>
