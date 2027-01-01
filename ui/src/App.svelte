<script lang="ts">
  import { app } from "./lib/app.svelte";
  import Icon from "./parts/Icon.svelte";
  import Frame from "./parts/Frame.svelte";
  import Albums from "./pages/Albums.svelte";
  import AllTrips from "./pages/AllTrips.svelte";
  import Editor from "./pages/Editor.svelte";
  import Gallery from "./pages/Gallery.svelte";
  import Home from "./pages/Home.svelte";
  import People from "./pages/People.svelte";
  import Person from "./pages/Person.svelte";
  import Photos from "./pages/Photos.svelte";
  import Settings from "./pages/Settings.svelte";
  import Pair from "./pages/Pair.svelte";
  import Setup from "./pages/Setup.svelte";
  import TripSite from "./pages/TripSite.svelte";

  app.start();
  const notice = $derived(app.notice);
  // Both were under /preview once: old addresses still open.
  const trip = $derived(app.path.match(/^\/(?:trip|preview)\/([a-z0-9-]+)$/)?.[1]);
  const person = $derived(app.path.match(/^\/people\/(\d+)$/)?.[1]);
  const allTrips = $derived(/^\/(trips\/site|preview)$/.test(app.path));
  const album = $derived(app.path.match(/^\/albums\/(\d+)$/)?.[1]);
  const choosing = $derived((app.path === "/folder" && !app.view) || (app.state !== null && !app.state.library));
</script>

{#if app.gone && !app.locked}
  <p class="gone" role="alert">
    {#if app.view}Can't reach the main computer. Is it on, with Wayleaf open?{:else}Wayleaf was closed. Start it again from its icon, then this page carries on.{/if}
  </p>
{/if}

{#if app.locked}
  <Pair />
{:else if app.state}
  {#if app.view && !app.state.library}
    <p class="empty">No photos are open on the main computer.</p>
  {:else if choosing}
    <Setup />
  {:else}
    <Frame narrow={!!trip || allTrips}>
      {#if app.path === "/trips"}
        <Home />
      {:else if allTrips && !app.view}
        <AllTrips />
      {:else if app.path === "/favourites"}
        <Gallery only="favourites" />
      {:else if app.path === "/albums"}
        <Albums />
      {:else if album}
        {#key album}<Gallery only={Number(album)} />{/key}
      {:else if app.path === "/people"}
        <People />
      {:else if person}
        {#key person}<Person id={Number(person)} />{/key}
      {:else if app.path === "/photos" && !app.view}
        <Photos />
      {:else if app.path === "/settings" && !app.view}
        <Settings />
      {:else if trip && app.view}
        {#key trip}<TripSite id={trip} />{/key}
      {:else if trip}
        {#key trip}<Editor id={trip} />{/key}
      {:else}
        <Gallery />
      {/if}
    </Frame>
  {/if}
{/if}

{#key notice}{#if notice}
  <!-- A popover, to be over a large photo too. -->
  <div popover="manual" {@attach (node) => node.showPopover()} class={["notice", { bad: notice.bad }]} role={notice.bad ? "alert" : "status"}>
    <span>{notice.text}</span>
    {#if notice.action}
      <button onclick={() => { notice?.action?.run(); app.notice = null; }}>{notice.action.label}</button>
    {/if}
    <button class="round" aria-label="Close" onclick={() => (app.notice = null)}><Icon name="close" size={18} /></button>
  </div>
{/if}{/key}

<style>
  .gone {
    position: sticky;
    z-index: 60;
    top: 0;
    padding: 0.7rem var(--gap);
    background: var(--warn-soft);
    color: var(--warn);
  }
  .empty {
    padding: 30dvh 1.5rem 0;
    text-align: center;
  }
  .notice {
    position: fixed;
    z-index: 70;
    bottom: calc(1.25rem + var(--foot, 0px));
    top: auto;
    right: auto;
    left: 50%;
    display: flex;
    align-items: center;
    gap: 0.75rem;
    width: max-content;
    max-width: min(40rem, calc(100vw - 2rem));
    padding: 0.4rem 0.4rem 0.4rem 1.1rem;
    margin: 0;
    border: 0;
    border-radius: 14px;
    background: var(--ink);
    color: var(--page);
    box-shadow: var(--shade);
    transform: translateX(-50%);
  }
  .notice.bad {
    background: var(--bad);
  }
  .notice .round:hover {
    background: rgb(128 128 128 / 0.35);
  }
  .notice button:not(.round) {
    padding: 0.4rem 0.7rem;
    border: 0;
    border-radius: 8px;
    background: none;
    font-weight: 600;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
</style>
