<script lang="ts">
  import { tick } from "svelte";
  import { ask, type Fit, type Shape, type Style, type Ticket, type TicketKind, type Trip } from "../lib/api";
  import type { Editing } from "../lib/editing.svelte";
  import { app } from "../lib/app.svelte";
  import { shapes } from "../lib/words";
  import Captions from "./Captions.svelte";
  import Icon from "./Icon.svelte";
  import TicketForm from "./TicketForm.svelte";
  let { editing }: { editing: Editing } = $props();
  const trip = $derived(editing.trip);
  let ticket = $state<string | null>(null);

  const styles: [Style, string, string][] = [
    ["trek", "Trek", "Stages on a route map, with heights"],
    ["beach", "Beach", "Calm and wide, few words"],
    ["city", "City", "Many photos close together"],
    ["road", "Road trip", "Many places on one long line"],
    ["classic", "Classic", "Day by day"],
  ];
  let fits = $state<Fit[]>([]);
  // What fits changes with the photos, the style and the map.
  $effect(() => {
    void trip.rev;
    const stop = new AbortController();
    ask<Fit[]>(`trips/${trip.id}/shapes`, undefined, undefined, stop.signal).then((f) => (fits = f), () => {});
    return () => stop.abort();
  });
  const can = (shape: string) => !fits.length || fits.some((f) => f.shape === shape);
  const icons = { flight: "plane", train: "train", bus: "train", ferry: "route", car: "route", stay: "bed", entry: "ticket", other: "ticket" } as const;

  async function addTracks(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    for (const file of input.files ?? [])
      await editing.act(() => ask<Trip>(`trips/${trip.id}/tracks?name=${encodeURIComponent(file.name)}`, file));
    input.value = "";
  }
  async function addTicket(kind: TicketKind) {
    const id = crypto.randomUUID();
    trip.tickets.push({ id, kind, title: "", from: "", to: "", starts: null, ends: null, detail: "", private: "", file: null, shown: false });
    editing.changed();
    ticket = id;
  }
  const named = (t: Ticket) => t.title || [t.from, t.to].filter(Boolean).join(" to ") || t.detail || "Not filled in yet";

  async function remove() {
    const { id } = trip;
    await editing.save();
    // Leave first, and wait until this page is gone and has stopped asking
    // for the trip: an answer that comes later is that there's none.
    app.go("/");
    await tick();
    if ((await app.attempt(() => ask(`trips/${id}`, undefined, "DELETE"))) === undefined) return;
    await app.lists();
    app.say("The trip was deleted. Your photos stay where they are.", false, {
      label: "Bring it back",
      run: () => void app.attempt(async () => { await ask(`trips/${id}/restore`, {}); await app.lists(); }),
    });
  }
</script>

<section>
  <h2>Style</h2>
  <div class="styles" role="radiogroup" aria-label="Style">
    <label>
      <input type="radio" name="style" checked={trip.style === null} onchange={() => { trip.style = null; editing.changed(); }} />
      <span><b>Let the photos decide</b><small>{styles.find((s) => s[0] === trip.fits)?.[1]}: {trip.fits_because}</small></span>
    </label>
    {#each styles as [style, name, what] (style)}
      <label>
        <input type="radio" name="style" checked={trip.style === style} onchange={() => { trip.style = style; editing.changed(); }} />
        <span><b>{name}</b><small>{what}</small></span>
      </label>
    {/each}
  </div>
</section>

<section>
  <h2>Page shape</h2>
  <div class="styles" role="radiogroup" aria-label="Page shape">
    <label>
      <input type="radio" name="shape" checked={trip.shape === null} onchange={() => { trip.shape = null; editing.changed(); }} />
      <span><b>Whatever fits best</b>{#if fits[0]}<small>{shapes[fits[0].shape][0]}: {fits[0].because}</small>{/if}</span>
    </label>
    {#each Object.entries(shapes) as [shape, [name, what]] (shape)}
      <label>
        <input type="radio" name="shape" disabled={!can(shape)} checked={trip.shape === shape} onchange={() => { trip.shape = shape as Shape; editing.changed(); }} />
        <span><b>{name}</b><small>{can(shape) ? what : "Needs a map, and photos with a place"}</small></span>
      </label>
    {/each}
  </div>
  <p><small>The preview shows the three that fit best, with your photos.</small></p>
</section>

<Captions {editing} />

<section class="after">
  <h2>Route</h2>
  {#each trip.tracks as track (track.file)}
    <div class="row">
      <Icon name="route" />
      <span class="grow"><bdi>{track.name}</bdi><small>{track.km.toFixed(1)} km, up {Math.round(track.up_m).toLocaleString("en-GB")} m</small></span>
      <button class="round" aria-label="Remove {track.name}" onclick={() => editing.act(() => ask<Trip>(`trips/${trip.id}/tracks/${track.file}`, undefined, "DELETE"))}><Icon name="close" size={18} /></button>
    </div>
  {/each}
  <label class="button add"><Icon name="plus" size={18} />Add GPX files<input class="hidden" type="file" accept=".gpx,application/gpx+xml" multiple onchange={addTracks} /></label>
  <label class="below">
    <span class="label">On the map</span>
    <select class="field" bind:value={trip.map} onchange={() => editing.changed()}>
      <option value="exact">Where each photo was taken</option>
      <option value="rough">Only roughly, to a few kilometres</option>
      <option value="off">No map</option>
    </select>
  </label>
</section>

<section>
  <h2>Flights and tickets</h2>
  {#each trip.tickets as t (t.id)}
    <button class="row open" onclick={() => (ticket = t.id)}>
      <Icon name={icons[t.kind]} />
      <span class="grow"><bdi>{named(t)}</bdi><small>{t.shown ? "On the site" : "Only for you"}</small></span>
      <Icon name="next" size={18} />
    </button>
  {/each}
  <div class="kinds">
    <button class="button" onclick={() => addTicket("flight")}><Icon name="plane" size={18} />Flight</button>
    <button class="button" onclick={() => addTicket("stay")}><Icon name="bed" size={18} />Stay</button>
    <button class="button" onclick={() => addTicket("entry")}><Icon name="ticket" size={18} />Ticket</button>
  </div>
</section>

<section>
  <h2>Site</h2>
  <label class="check">
    <input type="checkbox" bind:checked={trip.searchable} onchange={() => editing.changed()} />
    <span>Let search engines list it<small>Off, only people with the address find it.</small></span>
  </label>
  <button class="button bare bad delete" onclick={remove}><Icon name="trash" size={18} />Delete this trip</button>
</section>

{#if ticket}<TicketForm {editing} id={ticket} close={() => (ticket = null)} />{/if}

<style>
  section + section,
  .after {
    margin-top: 1.75rem;
    padding-top: 1.5rem;
    border-top: 1px solid var(--line);
  }
  h2 {
    margin-bottom: 0.7rem;
    font-size: 1.1rem;
  }
  small {
    display: block;
    color: var(--quiet);
    font-size: 0.875rem;
    font-weight: 400;
    line-height: 1.35;
  }
  b {
    font-weight: 500;
  }
  .styles label,
  .check {
    display: flex;
    gap: 0.65rem;
    padding: 0.4rem 0;
    cursor: pointer;
  }
  input[type="radio"],
  input[type="checkbox"] {
    flex: none;
    width: 1.15rem;
    height: 1.15rem;
    margin: 0.2rem 0 0;
    accent-color: var(--leaf);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 0.7rem;
    width: 100%;
    margin-bottom: 0.4rem;
    padding: 0.5rem 0.6rem;
    border: 0;
    border-radius: 10px;
    background: var(--panel);
    text-align: start;
  }
  .open:hover {
    background: var(--leaf-soft);
  }
  .grow {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .add:focus-within {
    outline: 3px solid var(--leaf);
  }
  .below {
    display: block;
    margin-top: 1rem;
  }
  .kinds {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
  }
  .kinds .button {
    padding-inline: 0.85rem;
  }
  .delete {
    margin: 0.75rem 0 0 -0.8rem;
  }
</style>
