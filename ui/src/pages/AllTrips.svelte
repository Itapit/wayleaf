<script lang="ts">
  // The site that holds all the trips.
  import { ask, type Built } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import { count, megabytes } from "../lib/words";
  import Icon from "../parts/Icon.svelte";
  import SiteView from "../parts/SiteView.svelte";
  import Working from "../parts/Working.svelte";

  let title = $state("");
  let built = $state<Built | null>(null);
  let site = $state<SiteView>();
  let full = $state(false);
  const making = $derived(app.running("home"));

  $effect(() => {
    const stop = app.watch((e) => {
      if (e.type === "job" && e.job.kind === "home" && e.job.state === "done") built = e.job.result;
    });
    // Always the trips as they are now.
    void app.attempt(async () => {
      title = (await ask<{ title: string }>("home")).title;
      await ask("home/preview", {});
    });
    return () => void stop();
  });
</script>

<svelte:head><title>{title ? `${title} | Wayleaf` : "Wayleaf"}</title></svelte:head>
<div class="page">
  <header>
    <a class="button bare" href="/trips" {@attach link}><Icon name="back" size={18} />Trips</a>
    <h1 dir="auto">{title}</h1>
    {#if built}<span class="quiet size">{count(built.photos, "trip")}, {megabytes(built.bytes)}</span>{/if}
    <span class="space"></span>
    <button class="button main" aria-label="Full screen" title="Full screen" disabled={!built} onclick={() => site?.enter()}><Icon name="expand" size={18} /><span class="wide">Full screen</span></button>
  </header>
  <main>
    {#if built}
      <SiteView bind:this={site} bind:full src="/site/.home/preview/index.html?{encodeURIComponent(built.at)}" {title} />
    {:else if making}
      <div class="making"><Working job={making} /></div>
    {/if}
  </main>
</div>

<style>
  .page {
    display: flex;
    flex-direction: column;
    height: calc(100dvh - var(--foot, 0px));
  }
  header {
    display: flex;
    align-items: center;
    gap: 0.4rem 0.75rem;
    min-height: 3.6rem;
    padding: 0.4rem 1rem 0.4rem 0.5rem;
  }
  h1 {
    overflow: hidden;
    font-size: 1.1rem;
    line-height: 1.4;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .size {
    font-size: 0.9375rem;
    white-space: nowrap;
  }
  .space {
    flex: 1;
  }
  main {
    position: relative;
    flex: 1;
    background: var(--panel);
  }
  .making {
    position: absolute;
    top: 45%;
    left: 50%;
    width: min(28rem, 85vw);
    transform: translateX(-50%);
  }
  @media (max-width: 34rem) {
    .wide,
    .size {
      display: none;
    }
  }
</style>
