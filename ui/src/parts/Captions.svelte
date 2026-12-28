<script lang="ts">
  // Who writes the captions on this computer.
  import { ask, type Settings } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import type { Editing } from "../lib/editing.svelte";
  import { count } from "../lib/words";
  import Icon from "./Icon.svelte";
  import Working from "./Working.svelte";
  let { editing }: { editing: Editing } = $props();
  const trip = $derived(editing.trip);
  const job = $derived(app.running("captions", trip.id));
  let settings = $state<Settings | null>(null);
  void app.attempt(async () => (settings = await ask<Settings>("settings")));

  const photos = $derived(trip.days.flatMap((d) => d.photos));
  const rewritable = $derived(photos.filter((p) => !p.missing && (!p.caption || p.caption_by !== "you")).length);
  const modelWritten = $derived(
    photos.filter((p) => !p.missing && !!p.caption && p.caption_by === "local").length,
  );
  const needingLocal = $derived(
    photos.filter((p) => !p.missing && (!p.caption || (p.caption_by !== "you" && p.caption_by !== "local"))).length,
  );
  const needingFacts = $derived(photos.filter((p) => !p.missing && !p.caption).length);

  async function write(kind: "local" | "facts", rewrite = false) {
    await editing.save();
    if (editing.saving !== "saved") return;
    await app.attempt(() => ask(`trips/${trip.id}/captions`, { with: kind, rewrite }));
  }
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
  {/if}
</section>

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
</style>
