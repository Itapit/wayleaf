<script lang="ts">
  // A trip on another device: its finished site, to look at.
  import { app, link } from "../lib/app.svelte";
  import { dates } from "../lib/words";
  import Icon from "../parts/Icon.svelte";
  import SiteView from "../parts/SiteView.svelte";

  let { id }: { id: string } = $props();
  let site = $state<SiteView>();
  let full = $state(false);
  let lost = $state(false);
  const trip = $derived(app.trips?.find((t) => t.id === id));
  const src = $derived(trip?.built ? `/site/${id}/site/index.html?${encodeURIComponent(trip.built.at)}` : "");

  $effect(() =>
    app.watch((e) => {
      if (e.type === "trip" && e.id === id) void app.attempt(() => app.lists());
    }),
  );
  $effect(() => {
    void src;
    lost = false;
  });
</script>

<svelte:head><title>{trip ? `${trip.title} | Wayleaf` : "Wayleaf"}</title></svelte:head>
<div class="page">
  <header>
    <a class="button bare" href="/trips" {@attach link}><Icon name="back" size={18} />Trips</a>
    <h1 dir="auto">{trip?.title ?? ""}</h1>
    {#if trip}<span class="quiet when">{dates(trip.start, trip.end)}</span>{/if}
    <span class="space"></span>
    {#if src && !lost}
      <button class="button main" aria-label="Full screen" title="Full screen" onclick={() => site?.enter()}><Icon name="expand" size={18} /><span class="wide">Full screen</span></button>
    {/if}
  </header>
  <main>
    {#if src && !lost}
      <SiteView bind:this={site} bind:full {src} title={trip!.title} lost={(how) => (lost = how === "gone")} />
    {:else if trip}
      <p>This trip's site isn't made yet. Open the trip on the main computer first.</p>
    {:else if app.trips}
      <p>That trip isn't there any more.</p>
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
  .when {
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
  p {
    padding: 20dvh 1.5rem 0;
    text-align: center;
  }
  @media (max-width: 40rem) {
    .wide,
    .when {
      display: none;
    }
  }
</style>
