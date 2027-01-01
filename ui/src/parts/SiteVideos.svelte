<script lang="ts">
  // The trip's videos need a program of their own to go on the site. It is offered once.
  import { ask, type Settings } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import { count, megabytes } from "../lib/words";
  import Icon from "./Icon.svelte";
  import Working from "./Working.svelte";
  let { videos }: { videos: number } = $props();
  let settings = $state.raw<Settings | null>(null);
  const load = () => app.attempt(async () => (settings = await ask<Settings>("settings")));
  $effect(() => {
    void load();
    const stop = app.watch((e) => {
      if (e.type === "job" && e.job.kind === "film" && e.job.state !== "running") void load();
    });
    return () => void stop();
  });
  const download = $derived(app.running("film"));
  const notNow = () => app.attempt(async () => (settings = await ask<Settings>("settings", { offer_videos: false }, "PUT")));
</script>

{#if download || (settings && !settings.models.film.installed)}
  <section>
    <h2>Videos</h2>
    {#if download}
      <Working job={download} />
    {:else if settings?.offer_videos}
      <p class="quiet">To show {count(videos, "video")} on the site, Wayleaf makes small copies on this computer. The program for that, ffmpeg, downloads {megabytes(settings.models.film.bytes)} once.</p>
      <div class="offer">
        <button class="button" onclick={() => app.attempt(() => ask("ai/install", { what: "film" }))}><Icon name="play" size={18} />Download</button>
        <button class="button bare" onclick={notNow}>Not now</button>
      </div>
    {:else}
      <p class="quiet">The site shows only the photos. Videos can be turned on in <a href="/settings" {@attach link}>Settings</a>.</p>
    {/if}
  </section>
{/if}

<style>
  section {
    margin-top: 1.6rem;
    padding-top: 1.4rem;
    border-top: 1px solid var(--line);
  }
  h2 {
    margin-bottom: 0.5rem;
    font-size: 1.1rem;
  }
  .offer {
    display: flex;
    gap: 0.45rem;
    margin-top: 0.7rem;
  }
</style>
