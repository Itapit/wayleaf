<script lang="ts">
  // One line at the foot of the window while trips are being made. Everything else can be used meanwhile.
  import { ask } from "../lib/api";
  import { asOne } from "../lib/albums.svelte";
  import { app, link } from "../lib/app.svelte";
  import { count } from "../lib/words";

  const now = $derived(app.making.now);
  const job = $derived(now && app.jobs.find((j) => j.id === now.job));
  const counted = $derived(now?.stage === "captions" && !now.photo && job?.total ? job : null);
  const more = $derived(new Set(app.making.waiting.map((w) => w.trip).filter((t) => t !== now?.trip)).size);
  const doing = $derived(now?.stage !== "captions" ? "Making the site for" : now.photo ? "Writing a caption for" : "Writing captions for");
  const stop = (all: boolean) => app.attempt(() => ask("making/stop", { all }));

  $effect(() => {
    const done = app.watch((e) => {
      if (e.type !== "made" || app.notice?.bad) return;
      const path = `/trip/${e.trip}`;
      app.say(`${asOne(e.title)} is ready.`, false, app.path === path ? undefined : { label: "Open", run: () => app.go(path) });
    });
    return () => void done();
  });
</script>

{#if now}
  <div class="making" role="status">
    <div class="track"><div style:transform="scaleX({counted ? counted.done / counted.total : 0})"></div></div>
    <p>
      {#if now.stopping}Stopping{:else}<span class="long">{doing}</span><span class="short">{now.stage === "captions" ? "Captions for" : "Site for"}</span>{/if}
      <a href="/trip/{now.trip}" {@attach link}><bdi>{now.title}</bdi></a>
    </p>
    <span class="quiet">
      {#if counted}{counted.done} of {counted.total}{/if}
      {#if more}<span class="more">{count(more, "more trip")} waiting</span>{/if}
    </span>
    <span class="space"></span>
    <button class="button bare" disabled={now.stopping} onclick={() => stop(false)}>Stop</button>
    {#if more}<button class="button bare" onclick={() => stop(true)}>Stop all</button>{/if}
  </div>
{/if}

<style>
  :global(:root:has(.making)) {
    --making: 2.9rem;
  }
  .making {
    position: fixed;
    z-index: 24;
    inset: auto 0 var(--nav, 0px) var(--side, 0px);
    display: flex;
    align-items: center;
    gap: 0.75rem;
    height: var(--making);
    padding-inline: 1.25rem 0.5rem;
    border-top: 1px solid var(--line);
    background: var(--page);
    white-space: nowrap;
  }
  .track {
    position: absolute;
    inset: -1px 0 auto;
    height: 2px;
  }
  .track div {
    height: 100%;
    background: var(--leaf);
    transform-origin: 0 50%;
    transition: transform 0.3s;
  }
  p {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  a {
    font-weight: 500;
  }
  .more {
    margin-inline-start: 0.75rem;
  }
  .space {
    flex: 1;
  }
  .button {
    min-height: 2.2rem;
    padding: 0.2rem 0.7rem;
  }
  .short {
    display: none;
  }
  @media (max-width: 40rem) {
    .long {
      display: none;
    }
    .short {
      display: inline;
    }
    .making {
      left: 0;
      gap: 0.4rem;
      padding-inline: 0.9rem 0.25rem;
      font-size: 0.9375rem;
    }
    .more {
      display: none;
    }
    .button {
      padding-inline: 0.5rem;
    }
  }
</style>
