<script lang="ts">
  import { ask, type Ticket, type TicketKind, type Trip } from "../lib/api";
  import type { Editing } from "../lib/editing.svelte";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  let { editing, id, close }: { editing: Editing; id: string; close: () => void } = $props();
  const t = $derived(editing.trip.tickets.find((x) => x.id === id));
  const kinds: [TicketKind, string][] = [
    ["flight", "Flight"], ["train", "Train"], ["bus", "Bus"], ["ferry", "Ferry"], ["car", "Car"], ["stay", "Place to stay"], ["entry", "Entry ticket"], ["other", "Something else"],
  ];
  const travels = $derived(t && ["flight", "train", "bus", "ferry", "car"].includes(t.kind));
  const time = (field: "starts" | "ends") => (e: Event) => {
    const value = (e.currentTarget as HTMLInputElement).value;
    t![field] = value ? `${value}:00`.slice(0, 19) : null;
    editing.changed();
  };
  const changed = () => editing.changed();

  async function attach(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (file) await editing.act(() => ask<Trip>(`trips/${editing.trip.id}/tickets/${id}/file?name=${encodeURIComponent(file.name)}`, file, "PUT"));
    input.value = "";
  }
  const remove = () => {
    editing.trip.tickets = editing.trip.tickets.filter((x: Ticket) => x.id !== id);
    editing.changed();
    close();
  };
</script>

{#if t}
  <Dialog title={kinds.find((k) => k[0] === t.kind)?.[1] ?? "Ticket"} {close}>
    <div class="form">
      <label class="all">
        <span class="label">Kind</span>
        <select class="field" bind:value={t.kind} onchange={changed}>
          {#each kinds as [kind, name] (kind)}<option value={kind}>{name}</option>{/each}
        </select>
      </label>
      {#if travels}
        <label><span class="label">From</span><input class="field" dir="auto" bind:value={t.from} oninput={changed} placeholder="Tel Aviv" /></label>
        <label><span class="label">To</span><input class="field" dir="auto" bind:value={t.to} oninput={changed} placeholder="Chania" /></label>
      {:else}
        <label class="all"><span class="label">Name</span><input class="field" dir="auto" bind:value={t.title} oninput={changed} placeholder={t.kind === "stay" ? "Hotel or address" : "What it was for"} /></label>
      {/if}
      <label><span class="label">{travels ? "Leaves" : "Starts"}</span><input class="field" type="datetime-local" value={t.starts?.slice(0, 16) ?? ""} onchange={time("starts")} /></label>
      <label><span class="label">{travels ? "Arrives" : "Ends"}</span><input class="field" type="datetime-local" value={t.ends?.slice(0, 16) ?? ""} onchange={time("ends")} /></label>
      <label class="all"><span class="label">{travels ? "Company and number" : "Details"}</span><input class="field" dir="auto" bind:value={t.detail} oninput={changed} /></label>
      <label class="all check"><input type="checkbox" bind:checked={t.shown} onchange={changed} /><span>Show on the trip's site<small class="quiet">Everything above, and nothing below.</small></span></label>
    </div>
    <div class="private">
      <h3><Icon name="lock" size={18} />Only for you</h3>
      <label><span class="label">Booking reference and notes</span><textarea class="field" rows="2" dir="auto" bind:value={t.private} oninput={changed}></textarea></label>
      {#if t.file}
        <p class="file">
          <a href="/api/trips/{editing.trip.id}/tickets/{id}/file" target="_blank" rel="noopener">{t.file}</a>
          <button class="button bare" onclick={() => editing.act(() => ask<Trip>(`trips/${editing.trip.id}/tickets/${id}/file`, undefined, "DELETE"))}>Remove</button>
        </p>
      {:else}
        <label class="button attach">
          <Icon name="plus" size={18} />Add the ticket (PDF or picture)
          <input class="hidden" type="file" accept="application/pdf,image/jpeg,image/png,image/webp" onchange={attach} />
        </label>
      {/if}
    </div>
    {#snippet foot()}
      <button class="button bare bad" onclick={remove}>Delete</button>
      <span class="space"></span>
      <button class="button main" onclick={close}>Done</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .form {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.9rem;
  }
  .all {
    grid-column: 1 / -1;
  }
  .check {
    display: flex;
    gap: 0.6rem;
  }
  .check input {
    width: 1.15rem;
    height: 1.15rem;
    margin-top: 0.2rem;
    accent-color: var(--leaf);
  }
  small {
    display: block;
    font-size: 0.875rem;
  }
  .private {
    margin-top: 1.25rem;
    padding: 1rem;
    border-radius: 12px;
    background: var(--panel);
  }
  h3 {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    margin-bottom: 0.75rem;
    font-size: 1rem;
  }
  .attach {
    margin-top: 0.75rem;
  }
  .attach:focus-within {
    outline: 3px solid var(--leaf);
  }
  .file {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: 0.5rem;
    overflow-wrap: anywhere;
  }
  .space {
    flex: 1;
  }
  @media (max-width: 30rem) {
    .form {
      grid-template-columns: 1fr;
    }
  }
</style>
