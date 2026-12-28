<script lang="ts">
  // Who writes the captions, and what Claude may see.
  import { ask, type Settings, type Trip } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import type { Editing } from "../lib/editing.svelte";
  import { count } from "../lib/words";
  import Dialog from "./Dialog.svelte";
  import Framed from "./Framed.svelte";
  import Icon from "./Icon.svelte";
  import Working from "./Working.svelte";
  let { editing }: { editing: Editing } = $props();
  const trip = $derived(editing.trip);
  const job = $derived(app.running("captions", trip.id));
  let settings = $state<Settings | null>(null);
  let choosing = $state(false);
  let rewriteClaude = $state(false);
  void app.attempt(async () => (settings = await ask<Settings>("settings")));

  const photos = $derived(trip.days.flatMap((d) => d.photos));
  const rewritable = $derived(photos.filter((p) => !p.missing && (!p.caption || p.caption_by !== "you")).length);
  const modelWritten = $derived(
    photos.filter((p) => !p.missing && !!p.caption && (p.caption_by === "local" || p.caption_by === "claude")).length,
  );
  const needingLocal = $derived(photos.filter((p) => !p.missing && (!p.caption || p.caption_by === "facts")).length);
  const needingFacts = $derived(photos.filter((p) => !p.missing && !p.caption).length);
  const approved = $derived(new Set(trip.external.approved));
  const claudeAlready = $derived(
    photos.filter((p) => approved.has(p.id) && !!p.caption && p.caption_by === "claude").length,
  );
  const claudePending = $derived(
    photos.filter(
      (p) =>
        approved.has(p.id) &&
        !p.missing &&
        (!p.caption || p.caption_by !== "you") &&
        (rewriteClaude || p.caption_by !== "claude"),
    ).length,
  );

  async function write(kind: "local" | "claude" | "facts", rewrite = false) {
    await editing.save();
    if (editing.saving !== "saved") return;
    choosing = false;
    await app.attempt(() => ask(`trips/${trip.id}/captions`, { with: kind, rewrite }));
  }
  async function leave(allowed: boolean, ids: number[]) {
    const now = await app.attempt(() => ask<Trip>(`trips/${trip.id}/external`, { allowed, approved: ids }, "PUT"));
    if (now) editing.replace(now);
  }
  async function allow(allowed: boolean) {
    await editing.save();
    await leave(allowed, []);
  }
  const toggle = (id: number) => leave(true, approved.has(id) ? [...approved].filter((x) => x !== id) : [...approved, id]);
</script>

<section>
  <h2>Captions</h2>
  {#if job}
    <Working {job} />
  {:else}
    {#if !photos.length}
      <p class="quiet">Add photos first, then Wayleaf can help with captions.</p>
    {:else if !rewritable}
      <p class="quiet">Every photo has words of yours.</p>
    {:else if settings?.models.pen.installed}
      <p class="quiet">
        {#if needingLocal && modelWritten}
          {count(needingLocal, "photo")} still need a caption. Yours and existing ones stay as they are.
        {:else if needingLocal}
          {count(needingLocal, "photo")} without words of yours. Yours are never replaced.
        {:else}
          Every remaining photo already has a caption. Yours are never replaced.
        {/if}
      </p>
    {:else}
      <p class="quiet">
        {needingFacts ? `${count(needingFacts, "photo")} without a caption. Yours are never replaced.` : "Every photo has a caption."}
      </p>
    {/if}
    {#if settings}
      {#if settings.models.pen.installed}
        <div class="stack">
          <button class="button" disabled={!needingLocal} onclick={() => write("local", false)}>
            <Icon name="wand" size={18} />Write them on this computer
          </button>
          {#if modelWritten}
            <button class="button" onclick={() => write("local", true)}>Write all captions again</button>
          {/if}
        </div>
      {:else}
        <button class="button" disabled={!needingFacts} onclick={() => write("facts", false)}>
          <Icon name="wand" size={18} />Fill in places and times
        </button>
        <p class="note quiet">For real sentences, <a href="/settings" {@attach link}>install the caption model</a>. It runs on this computer.</p>
      {/if}
    {/if}
    {#if settings?.claude_on}
      <label class="switch">
        <input type="checkbox" checked={trip.external.allowed} onchange={(e) => allow(e.currentTarget.checked)} />
        <span>Let Claude help with this trip<small>Off, nothing is sent anywhere. On, only photos you approve are.</small></span>
      </label>
      {#if trip.external.allowed}
        {#if settings?.claude}
          <button class="button" onclick={() => { rewriteClaude = false; choosing = true; }}>Choose what Claude may see</button>
        {:else}
          <p class="note"><a href="/settings" {@attach link}>Add your Claude key</a> first.</p>
        {/if}
      {/if}
    {/if}
  {/if}
</section>

{#if choosing && settings?.claude_on}
  <Dialog title="What Claude may see" close={() => (choosing = false)} wide>
    <p>
      Each photo you approve is sent to Anthropic as a small copy with its town and time of day. The original, its exact
      place and its file name stay here. Everything sent is written down in the trip's folder.
    </p>
    <div class="grid">
      {#each photos as p (p.id)}
        <button aria-pressed={approved.has(p.id)} class={{ yes: approved.has(p.id) }} aria-label={p.caption || p.city || "Photo"} onclick={() => toggle(p.id)}>
          <Framed {p} />
          <span class="mark"><Icon name={approved.has(p.id) ? "check" : "lock"} size={17} /></span>
        </button>
      {/each}
    </div>
    {#if claudeAlready}
      <label class="switch">
        <input type="checkbox" bind:checked={rewriteClaude} />
        <span>Write captions again for photos Claude already captioned</span>
      </label>
    {/if}
    {#snippet foot()}
      <span class="tally">{approved.size ? `${count(approved.size, "photo")} approved` : "Nothing approved yet"}</span>
      <button class="button" onclick={() => (choosing = false)}>Close</button>
      <button class="button main" disabled={!claudePending} onclick={() => write("claude", rewriteClaude)}>
        Send {claudePending ? `${claudePending} ` : ""}and write captions
      </button>
    {/snippet}
  </Dialog>
{/if}

<style>
  h2 {
    margin-bottom: 0.5rem;
    font-size: 1.1rem;
  }
  section > .button,
  .stack {
    margin-top: 0.7rem;
  }
  .stack {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 0.45rem;
  }
  .note {
    margin-top: 0.5rem;
    font-size: 0.9375rem;
  }
  .switch {
    display: flex;
    gap: 0.65rem;
    margin-top: 1.1rem;
    cursor: pointer;
  }
  .switch input {
    flex: none;
    width: 1.15rem;
    height: 1.15rem;
    margin: 0.2rem 0 0;
    accent-color: var(--leaf);
  }
  small {
    display: block;
    color: var(--quiet);
    font-size: 0.875rem;
    line-height: 1.35;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(8.5rem, 1fr));
    gap: 6px;
    margin-top: 1rem;
  }
  .grid button {
    position: relative;
    aspect-ratio: 1;
    padding: 0;
    overflow: hidden;
    border: 0;
    border-radius: 6px;
    background: var(--panel);
  }
  .grid button:not(.yes) :global(img) {
    opacity: 0.45;
    filter: grayscale(0.7);
  }
  .yes {
    box-shadow: 0 0 0 3px var(--leaf);
  }
  .mark {
    position: absolute;
    top: 0.4rem;
    left: 0.4rem;
    display: grid;
    place-items: center;
    width: 1.8rem;
    height: 1.8rem;
    border-radius: 50%;
    background: rgb(0 0 0 / 0.55);
    color: #fff;
  }
  .yes .mark {
    background: var(--leaf);
    color: var(--on-leaf);
  }
  .tally {
    flex: 1;
    align-self: center;
  }
</style>
