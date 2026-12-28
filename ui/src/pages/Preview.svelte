<script lang="ts">
  // The finished site as others will see it, and the way to put it online.
  // Without a trip: the site that holds all of them.
  import { ask, type Built, type Published, type Settings, type Trip } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import { count, megabytes } from "../lib/words";
  import Dialog from "../parts/Dialog.svelte";
  import Icon from "../parts/Icon.svelte";
  import Working from "../parts/Working.svelte";
  let { id }: { id: string | null } = $props();

  interface Home { title: string; url: string | null; sites: number; published: number }
  let trip = $state<Trip | null>(null);
  let home = $state<Home | null>(null);
  let settings = $state<Settings | null>(null);
  let built = $state<Built | null>(null);
  let shown = $state("");
  let phone = $state(false);
  let publishing = $state(false);
  let removing = $state(false);
  let done = $state<{ url: string; open: boolean | null } | null>(null);
  let missing = $state("");

  const making = $derived(app.running(id ? "build" : "home", id));
  const sending = $derived(id ? app.running("publish", id) : null);
  const title = $derived(id ? trip?.title : home?.title);
  const online = $derived<string | null>(id ? ((trip?.published as Published | null)?.url ?? null) : (home?.url ?? null));
  const behind = $derived(!!trip?.published && trip.published.rev !== trip.rev);

  async function load() {
    settings = await ask<Settings>("settings");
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
      if (["publish", "home"].includes(e.job.kind)) {
        if (e.job.result?.url) done = e.job.result;
        void load();
      }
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

  async function publish() {
    done = null;
    if (await app.attempt(() => ask(id ? `trips/${id}/publish` : "home/publish", {}))) publishing = false;
  }
  async function remove() {
    if (await app.attempt(() => ask(`trips/${id}/publish`, undefined, "DELETE"))) {
      removing = false;
      done = null;
    }
  }
  async function copy() {
    await navigator.clipboard.writeText(online!);
    app.say("Address copied.");
  }
  const tickets = $derived(trip?.tickets.filter((t) => t.shown).length ?? 0);
  const maps = { exact: "The map shows where each photo was taken.", rough: "The map is only roughly right.", off: "There's no map." };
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
  <button class="button main publish" disabled={!built || !!sending || !!making || (id ? !!online && !behind : !home?.published)} onclick={() => (publishing = true)}>
    <Icon name="globe" size={18} />{online ? (id && !behind ? "Published" : "Publish changes") : "Publish"}
  </button>
</header>

{#if sending}<div class="bar"><Working job={sending} /></div>{/if}
{#if online && !sending}
  <div class="bar online" role="status">
    <span>{done ? "It's online at" : behind ? "Online, without your latest changes:" : "Online at"} <a href={online} target="_blank" rel="noopener noreferrer">{online.replace("https://", "")}</a></span>
    <button class="button bare" onclick={copy}>Copy address</button>
    {#if id}<button class="button bare" onclick={() => (removing = true)}>Take it off the web</button>{/if}
  </div>
  {#if done?.open === false}
    <p class="bar warn">
      Others can't open it yet: this Vercel account asks visitors to sign in. In the project on vercel.com, open Settings, then
      Deployment Protection, and turn Vercel Authentication off.
    </p>
  {/if}
{/if}

<main class={{ phone }}>
  {#if missing}
    <p class="quiet">{missing}. <a href="/" {@attach link}>All trips</a></p>
  {:else if making}
    <div class="making"><Working job={making} /></div>
  {:else if shown}
    <iframe src={shown} title="Preview of {title}"></iframe>
  {/if}
</main>
</div>

{#if publishing}
  <Dialog title={online ? "Publish changes" : "Put it online"} close={() => (publishing = false)}>
    {#if !settings?.vercel}
      <p>Wayleaf publishes with your own free Vercel account. It needs a token from there, once.</p>
    {:else}
      <p>
        {#if id && built}
          {count(built.photos, "small photo")} and the words you see go to your Vercel account. Your originals stay here.
        {:else}
          The site lists {count(home?.published ?? 0, "published trip")}. Trips that aren't published aren't mentioned.
        {/if}
      </p>
      <ul>
        <li>Anyone who has the address can open it.</li>
        {#if trip}
          <li>{trip.searchable ? "Search engines may list it." : "Search engines are asked not to list it."}</li>
          <li>{maps[trip.map]}</li>
          {#if tickets}<li>{count(tickets, "ticket")} shown, without booking references.</li>{/if}
        {/if}
      </ul>
    {/if}
    {#snippet foot()}
      <button class="button" onclick={() => (publishing = false)}>Cancel</button>
      {#if settings?.vercel}<button class="button main" onclick={publish}>{online ? "Publish changes" : "Publish"}</button>
      {:else}<a class="button main" href="/settings" {@attach link}>Add a token</a>{/if}
    {/snippet}
  </Dialog>
{/if}
{#if removing}
  <Dialog title="Take it off the web" close={() => (removing = false)}>
    <p>The address stops working for everyone, and the Vercel project made for it is deleted. The trip and its site stay here, and you can publish again.</p>
    {#snippet foot()}
      <button class="button" onclick={() => (removing = false)}>Keep it online</button>
      <button class="button main" onclick={remove}>Take it off the web</button>
    {/snippet}
  </Dialog>
{/if}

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
  .bar {
    margin: 0;
    padding: 0.4rem 1.25rem 0.7rem;
  }
  .online {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.75rem;
  }
  .warn {
    max-width: 60rem;
    color: var(--warn);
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
  ul {
    margin-top: 0.8rem;
    padding-left: 1.2rem;
    list-style: disc;
  }
  li {
    margin-top: 0.3rem;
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
    .back {
      order: 1;
    }
    .publish {
      order: 2;
      margin-inline-start: auto;
    }
    .meta {
      order: 3;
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
