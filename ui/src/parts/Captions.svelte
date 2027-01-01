<script lang="ts">
  // Captions write themselves. Here is how far they are, and a way to have them written again.
  import { ask, type Settings } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import type { Editing } from "../lib/editing.svelte";
  import { megabytes } from "../lib/words";
  import Icon from "./Icon.svelte";
  import Working from "./Working.svelte";
  let { editing }: { editing: Editing } = $props();
  const trip = $derived(editing.trip);
  let settings = $state.raw<Settings | null>(null);
  const load = () => app.attempt(async () => (settings = await ask<Settings>("settings")));
  $effect(() => {
    void load();
    const stop = app.watch((e) => {
      if (e.type === "job" && e.job.kind === "pen" && e.job.state !== "running") void load();
    });
    return () => void stop();
  });

  const photos = $derived(trip.days.flatMap((d) => d.photos).filter((p) => p.video === undefined));
  const open = $derived(photos.some((p) => !p.missing && (!p.caption || p.caption_by !== "you")));
  const written = $derived(photos.some((p) => !p.missing && !!p.caption && p.caption_by === "local"));
  const now = $derived(app.making.now?.trip === trip.id && app.making.now.stage === "captions" && !app.making.now.photo);
  const coming = $derived(app.inLine(trip.id));
  const stopped = $derived(app.making.stopped.includes(trip.id));
  const download = $derived(app.running("pen"));

  async function write(rewrite: boolean) {
    await editing.save();
    if (editing.saving !== "saved") return;
    await app.attempt(() => ask(`trips/${trip.id}/captions`, { with: "local", rewrite }));
  }
  const notNow = () => app.attempt(async () => (settings = await ask<Settings>("settings", { offer_captions: false }, "PUT")));
</script>

<section>
  <h2>Captions</h2>
  {#if download}
    <Working job={download} />
  {:else if !settings}
    <!-- Not known yet what to say. -->
  {:else if settings.models.pen.installed}
    {#if now}
      <p class="quiet">Being written now. You can change anything meanwhile.</p>
    {:else if coming}
      <p class="quiet">They come by themselves.</p>
    {:else if !open}
      <p class="quiet">Every photo has words of yours.</p>
    {:else}
      <p class="quiet">Up to three a day, with the names you gave people. Your own words stay.</p>
      {#if stopped}
        <button class="button" onclick={() => write(false)}><Icon name="wand" size={18} />Go on writing</button>
      {:else if written}
        <button class="button" onclick={() => write(true)}><Icon name="wand" size={18} />Write them again</button>
      {:else}
        <button class="button" onclick={() => write(false)}><Icon name="wand" size={18} />Write captions</button>
      {/if}
    {/if}
  {:else if settings.offer_captions}
    <p class="quiet">Wayleaf can write a few by itself, on this computer. It downloads {megabytes(settings.models.pen.bytes)} once.</p>
    <div class="offer">
      <button class="button" onclick={() => app.attempt(() => ask("ai/install", { what: "pen" }))}><Icon name="wand" size={18} />Download</button>
      <button class="button bare" onclick={notNow}>Not now</button>
    </div>
  {:else}
    <p class="quiet">Click a photo to write one. Wayleaf can do it too, from <a href="/settings" {@attach link}>Settings</a>.</p>
  {/if}
</section>

<style>
  h2 {
    margin-bottom: 0.5rem;
    font-size: 1.1rem;
  }
  p + .button,
  .offer {
    margin-top: 0.7rem;
  }
  .offer {
    display: flex;
    gap: 0.45rem;
  }
</style>
