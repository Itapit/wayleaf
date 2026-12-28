<script lang="ts">
  import { ask, type FacesState, type PickResult } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import { count, looked, megabytes } from "../lib/words";
  import Icon from "../parts/Icon.svelte";
  import Working from "../parts/Working.svelte";

  const lib = $derived(app.state?.library ?? null);
  const work = $derived(app.jobs.find((j) => ["scan", "places", "reread", "import", "faces"].includes(j.kind)));
  let picking = $state(false);
  let opening = $state(false);
  let loadingReport = $state(false);
  let reportText = $state<string | null>(null);
  let copyState = $state<"idle" | "copied" | "shown">("idle");
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  let faces = $state<FacesState | null>(null);
  $effect(() => {
    if (!work && lib) void ask<FacesState>("library/faces").then((f) => (faces = f), () => {});
  });

  async function run(path: string, body: object = {}) {
    await app.attempt(() => ask(path, body));
  }

  async function copyReport() {
    if (loadingReport) return;
    loadingReport = true;
    const res = await app.attempt(() => ask<{ text: string }>("library/report"));
    loadingReport = false;
    if (!res) return;
    reportText = res.text;
    let copied = false;
    try {
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(res.text);
        copied = true;
      }
    } catch {
      copied = false;
    }
    copyState = copied ? "copied" : "shown";
    if (copyTimer) clearTimeout(copyTimer);
    copyTimer = setTimeout(() => {
      copyState = "idle";
    }, 3000);
  }

  async function chooseNative() {
    if (picking || opening) return;
    picking = true;
    const res = await app.attempt(() => ask<PickResult>("folders/pick", {}));
    picking = false;
    if (!res?.path) return;
    opening = true;
    const ok = await app.attempt(() => ask("library", { path: res.path }));
    opening = false;
    if (ok) {
      await app.refresh();
      app.go("/");
    }
  }
</script>

<svelte:head><title>Your photos | Wayleaf</title></svelte:head>
<header><a class="button bare" href="/" {@attach link}><Icon name="back" size={18} />Trips</a></header>

{#if lib}
  <main>
    <h1>Your photos</h1>
    <p class="folder quiet"><Icon name="folder" size={18} /><bdi>{lib.root}</bdi></p>

    <dl class="stats">
      <div>
        <dt>Photos</dt>
        <dd>{lib.photos.toLocaleString("en-GB")}</dd>
      </div>
      <div>
        <dt>No date</dt>
        <dd>{lib.no_date.toLocaleString("en-GB")}</dd>
      </div>
      <div>
        <dt>No place</dt>
        <dd>{lib.no_place.toLocaleString("en-GB")}</dd>
      </div>
      <div>
        <dt>Last looked</dt>
        <dd>{looked(lib.last_looked)}</dd>
      </div>
    </dl>

    {#if work}
      <div class="progress"><Working job={work} /></div>
    {/if}

    <section>
      <div class="item">
        <div>
          <h2>Look for new photos</h2>
          <p class="quiet">Checks this folder for newly added photos and reads their details. Usually takes a few seconds.</p>
        </div>
        <button class="button main" disabled={!!work || picking || opening} onclick={() => run("library/scan")}>
          <Icon name="refresh" size={18} />Look for new photos
        </button>
      </div>

      <div class="item">
        <div>
          <h2>Name the places again</h2>
          <p class="quiet">
            Matches photos with coordinates to their town and country. Leaves dates, favourites, people and trips alone.
            Usually takes a few seconds.
          </p>
        </div>
        <button class="button" disabled={!!work || picking || opening} onclick={() => run("library/places")}>
          Name places again
        </button>
      </div>

      <div class="item">
        <div>
          <h2>Read dates and places from all photos again</h2>
          <p class="quiet">
            Reads the date, camera and location from all {count(lib.photos, "photo")} again. Leaves named people, favourites
            and trips alone. May take a few minutes for a large library.
          </p>
        </div>
        <button class="button" disabled={!!work || picking || opening} onclick={() => run("library/reread")}>
          Read all photos again
        </button>
      </div>

      <div class="item">
        <div>
          <h2>Find faces</h2>
          <p class="quiet">
            Looks for faces and groups them into people you can name. It all happens on this computer, and it can take hours
            for a large library. You can stop it and carry on another time.
            {#if faces && !faces.installed}Needs a download of {megabytes(faces.bytes)}, once.{/if}
          </p>
          {#if faces?.looked}
            <p class="quiet">
              {faces.left ? `${count(faces.left, "photo")} still to look at.` : "Every photo was looked at."}
              Names and answers stay when you look again.
            </p>
          {/if}
          {#if faces?.better}<p>Wayleaf has learned to do this better.</p>{/if}
        </div>
        <div class="folder-actions">
          {#if !faces?.looked || faces.left}
            <button class="button" disabled={!!work || picking || opening} onclick={() => run("library/faces", { again: false })}>
              {faces?.looked ? "Carry on" : "Find faces"}
            </button>
          {/if}
          {#if faces?.looked}
            <button class="button" disabled={!!work || picking || opening} onclick={() => run("library/faces", { again: true })}>
              Look for faces again
            </button>
          {/if}
        </div>
      </div>

      <div class="item">
        <div>
          <h2>Choose another folder</h2>
          <p class="quiet">Open a different photo folder. Your trips stay where they are.</p>
        </div>
        {#if app.state?.native_picker}
          <div class="folder-actions">
            <button class="button" disabled={!!work || picking || opening} onclick={chooseNative}>
              <Icon name="folder" size={18} />{picking ? "Waiting for folder window" : "Choose a folder"}
            </button>
            <a class="button bare" href="/folder" {@attach link}>Browse here instead</a>
          </div>
        {:else}
          <a class="button" href="/folder" {@attach link}><Icon name="folder" size={18} />Choose another folder</a>
        {/if}
      </div>

      <div class="item">
        <div>
          <h2>Copy a report</h2>
          <p class="quiet">
            Copies counts of your photos, files that could not be opened, step times and found trips. No names, places,
            dates, paths or pictures are included.
          </p>
        </div>
        <button class="button" disabled={loadingReport} onclick={copyReport}>
          {#if copyState === "copied"}
            <Icon name="check" size={18} />Copied
          {:else if loadingReport}
            Preparing report
          {:else}
            Copy a report
          {/if}
        </button>
        {#if reportText !== null}
          <div class="report-box">
            <div class="report-bar">
              <span class="quiet">{copyState === "copied" ? "Copied to clipboard. Counts only." : "Counts only."}</span>
              <button class="button bare" onclick={() => (reportText = null)}>Hide</button>
            </div>
            <pre class="report-text">{reportText}</pre>
          </div>
        {/if}
      </div>
    </section>
  </main>
{/if}

<style>
  header {
    padding: 0.7rem var(--gap);
  }
  main {
    max-width: 44rem;
    margin: 0 auto;
    padding: 1rem 1.25rem 5rem;
  }
  h1 {
    font-size: 2rem;
  }
  .folder {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    margin-top: 0.4rem;
    overflow-wrap: anywhere;
  }
  .stats {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr)) minmax(0, 1.55fr);
    gap: 0.75rem;
    margin-top: 1.5rem;
  }
  .stats div {
    padding: 0.9rem 1rem;
    border-radius: 14px;
    background: var(--panel);
  }
  dt {
    color: var(--quiet);
    font-size: 0.875rem;
  }
  dd {
    margin: 0.25rem 0 0;
    font-size: 1.15rem;
    font-weight: 500;
    white-space: nowrap;
  }
  .progress {
    margin-top: 1.25rem;
  }
  section {
    margin-top: 2rem;
  }
  .item {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem 1.25rem;
    padding: 1.25rem 0;
    border-top: 1px solid var(--line);
  }
  .item > div:first-child {
    flex: 1 1 18rem;
  }
  h2 {
    font-size: 1.05rem;
    margin-bottom: 0.2rem;
  }
  .folder-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4rem;
  }
  .report-box {
    flex: 1 0 100%;
    padding: 0.85rem 1rem;
    border-radius: 14px;
    background: var(--panel);
  }
  .report-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    margin-bottom: 0.5rem;
    font-size: 0.875rem;
  }
  .report-text {
    margin: 0;
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: 0.85rem;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  @media (max-width: 40rem) {
    .stats {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
</style>
