<script lang="ts">
  // The finished site as others will see it.
  // Without a trip: the site that holds all of them.
  import { ask, type Built, type Trip } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import { count, megabytes } from "../lib/words";
  import Icon from "../parts/Icon.svelte";
  import Working from "../parts/Working.svelte";
  let { id }: { id: string | null } = $props();

  interface Home { title: string; sites: number }
  let trip = $state<Trip | null>(null);
  let home = $state<Home | null>(null);
  let built = $state<Built | null>(null);
  let shown = $state("");
  let phone = $state(false);
  let missing = $state("");

  const making = $derived(app.running(id ? "build" : "home", id));
  const title = $derived(id ? trip?.title : home?.title);

  async function load() {
    if (id) trip = await ask<Trip>(`trips/${id}`);
    else home = await ask<Home>("home");
  }
  function show(now: Built) {
    built = now;
    shown = `${id ? `/site/${id}/site` : "/site/.home/preview"}/index.html?${encodeURIComponent(now.at)}`;
  }
  $effect(() => {
    const own = id;
    const stop = app.watch((e) => {
      if (e.type !== "job" || (e.job.trip ?? null) !== own || e.job.state === "running") return;
      if (e.job.state === "done" && e.job.result?.at) show(e.job.result);
    });
    load().then(
      async () => {
        // Always the trip as it is now.
        if (own && trip?.built?.rev === trip?.rev && trip?.built) show(trip.built);
        else await app.attempt(() => ask(own ? `trips/${own}/site` : "home/preview", {}));
      },
      (e: Error) => (missing = e.message),
    );
    return () => void stop();
  });
</script>

<svelte:head><title>{title ? `${title}, preview | Wayleaf` : "Preview | Wayleaf"}</title></svelte:head>
<div class="page">
<header>
  <a class="button bare back" href={id ? `/trip/${id}` : "/"} {@attach link}><Icon name="back" size={18} />{id ? "Edit" : "Trips"}</a>
  <div class="meta">
    <h1 class="title" dir="auto">{title ?? ""}</h1>
    {#if built}<span class="quiet size">{id ? `${count(built.photos, "photo")}, ` : ""}{megabytes(built.bytes)}</span>{/if}
  </div>
  <span class="space"></span>
  <div class="as" role="group" aria-label="Show as">
    <button aria-pressed={!phone} onclick={() => (phone = false)}>Computer</button>
    <button aria-pressed={phone} onclick={() => (phone = true)}>Phone</button>
  </div>
</header>

<main class={{ phone }}>
  {#if missing}
    <p class="quiet">{missing}. <a href="/trips" {@attach link}>All trips</a></p>
  {:else if making}
    <div class="making"><Working job={making} /></div>
  {:else if shown}
    <iframe src={shown} title="Preview of {title}"></iframe>
  {/if}
</main>
</div>

<style>
  .page {
    display: flex;
    flex-direction: column;
    height: 100dvh;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4rem 0.75rem;
    min-height: 3.6rem;
    padding: 0.4rem 1rem 0.4rem 0.5rem;
  }
  .meta {
    display: flex;
    align-items: baseline;
    gap: 0.65rem;
    min-width: 0;
  }
  .title {
    overflow: hidden;
    max-width: 40vw;
    font-size: 1rem;
    font-weight: 500;
    line-height: 1.3;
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
  .as {
    display: flex;
    padding: 3px;
    border-radius: 999px;
    background: var(--panel);
  }
  .as button {
    min-height: 2.2rem;
    padding: 0 1rem;
    border: 1px solid transparent;
    border-radius: 999px;
    background: none;
    color: var(--quiet);
    font-weight: 500;
  }
  .as [aria-pressed="true"] {
    border-color: var(--line);
    background: var(--raised);
    color: var(--ink);
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.18);
  }
  main {
    display: grid;
    flex: 1;
    min-height: 0;
    background: var(--panel);
  }
  main.phone {
    place-items: center;
    padding: 1rem;
  }
  iframe {
    width: 100%;
    height: 100%;
    border: 0;
    background: #fff;
  }
  .phone iframe {
    width: 390px;
    max-width: 100%;
    max-height: 844px;
    border-radius: 28px;
    box-shadow: 0 0 0 8px #1b2420, var(--shade);
  }
  .making {
    align-self: center;
    justify-self: center;
    width: min(28rem, 85vw);
  }
  /* On a phone it is already as a phone shows it. */
  @media (max-width: 34rem) {
    header {
      gap: 0.3rem 0.5rem;
      padding: 0.4rem 0.75rem 0.5rem 0.45rem;
    }
    .as,
    .space {
      display: none;
    }
    .meta {
      flex-basis: 100%;
      justify-content: space-between;
      padding: 0 0.5rem;
    }
    .title {
      max-width: none;
      flex: 1;
    }
    .size {
      font-size: 0.85rem;
    }
  }
</style>
