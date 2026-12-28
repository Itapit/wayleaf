<script lang="ts">
  // Captions written on this computer.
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

  async function write(rewrite: boolean) {
    await editing.save();
    if (editing.saving !== "saved") return;
    await app.attempt(() => ask(`trips/${trip.id}/captions`, { with: "local", rewrite }));
  }
</script>

<section>
  <h2>Captions</h2>
  {#if job}
    <Working {job} />
  {:else}
    {#if !rewritable}
      <p class="quiet">Every photo has words of yours.</p>
    {:else if settings?.models.pen.installed}
      <p class="quiet">
        {needingLocal ? `${count(needingLocal, "photo")} without one. ` : ""}Your own words are never replaced.
      </p>
      <div class="stack">
        {#if needingLocal}
          <button class="button" onclick={() => write(false)}><Icon name="wand" size={18} />Write them on this computer</button>
        {/if}
        {#if modelWritten}
          <button class="button" onclick={() => write(true)}>Write all captions again</button>
        {/if}
      </div>
    {:else if settings}
      <p class="quiet">Click a photo to write one. Or <a href="/settings" {@attach link}>add the caption model</a>, which writes them on this computer.</p>
    {/if}
  {/if}
</section>

<style>
  h2 {
    margin-bottom: 0.5rem;
    font-size: 1.1rem;
  }
  .stack {
    margin-top: 0.7rem;
  }
  .stack {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 0.45rem;
  }
</style>
