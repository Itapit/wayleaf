<script lang="ts">
  import { ask, type Again, type FacesState, type PickResult } from "../lib/api";
  import { app, libraryJob, link } from "../lib/app.svelte";
  import { count, looked, megabytes, moment } from "../lib/words";
  import Dialog from "../parts/Dialog.svelte";
  import Icon from "../parts/Icon.svelte";
  import Working from "../parts/Working.svelte";

  const lib = $derived(app.state?.library ?? null);
  const work = $derived(libraryJob());
  let picking = $state(false);
  let opening = $state(false);
  let loadingReport = $state(false);
  let reportText = $state<string | null>(null);
  let copyState = $state<"idle" | "copied" | "shown">("idle");
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  let again = $state<Again | null>(null);
  let asking = $state<"fresh" | "back" | null>(null);
  let changing = $state(false);
  const step = (id: string) => again?.steps.find((s) => s.id === id);
  const busy = $derived(!!work || picking || opening || changing);

  // Again whenever the photos changed or a job began or ended.
  $effect(() => {
    void [app.state, work?.id];
    ask<Again>("library/again").then((now) => (again = now), () => {});
  });

  let faces = $state<FacesState | null>(null);
  $effect(() => {
    if (!work && lib) void ask<FacesState>("library/faces").then((f) => (faces = f), () => {});
  });

  async function run(path: string, body: object = {}) {
    await app.attempt(() => ask(path, body));
  }

  async function change(path: string, body: object) {
    changing = true;
    await app.attempt(() => ask(path, body));
    changing = false;
    asking = null;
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
    const from = app.path;
    picking = true;
    const res = await app.attempt(() => ask<PickResult>("folders/pick", {}));
    picking = false;
    if (!res?.path) return;
    opening = true;
    const ok = await app.attempt(() => ask("library", { path: res.path }));
    opening = false;
    if (ok) {
      await app.refresh();
      // Unless another page was opened meanwhile.
      if (app.path === from) app.go("/");
    }
  }
</script>

<svelte:head><title>Your photos | Wayleaf</title></svelte:head>

{#if lib}
  <main>
    <a class="button bare up" href="/settings" {@attach link}><Icon name="back" size={18} />Settings</a>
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
          <h3>Look for new photos</h3>
          <p class="quiet">Checks this folder for newly added photos and reads their details. Usually takes a few seconds.</p>
        </div>
        <button class="button main" disabled={busy} onclick={() => run("library/scan")}>
          <Icon name="refresh" size={18} />Look for new photos
        </button>
      </div>
    </section>

    <section aria-labelledby="again">
      <h2 id="again" class="group">Read photos again</h2>
      <p class="quiet">
        Worth doing now and then, when Wayleaf has got better. People you named, favourites and your trips stay as they are,
        and you can stop at any time.
      </p>

      <div class="item">
        <div>
          <h3>Dates and places</h3>
          <p class="quiet">
            Reads the date, camera and location from {lib.photos === 1 ? "your photo" : `all ${count(lib.photos, "photo")}`} again.
            May take a few minutes for a large library.
          </p>
          {@render news("details")}
        </div>
        <button class="button" disabled={busy} onclick={() => run("library/reread")}>
          {step("details")?.unfinished ? "Carry on" : "Read all photos again"}
        </button>
      </div>

      <div class="item">
        <div>
          <h3>Place names only</h3>
          <p class="quiet">Finds the town and country for each photo's location again. Usually takes a few seconds.</p>
        </div>
        <button class="button" disabled={busy} onclick={() => run("library/places")}>Name places again</button>
      </div>

      <div class="item">
        <div>
          <h3>What the photos show</h3>
          <p class="quiet">
            Looks at every photo again for beaches, mountains, sunsets and more, on this computer. About an hour for 20,000 photos, depending on the computer.
          </p>
          {@render news("look")}
        </div>
        {#if again && !again.can_look}
          <a class="button" href="/settings" {@attach link}>Get it in Settings</a>
        {:else}
          <button class="button" disabled={busy} onclick={() => run("library/look")}>
            {step("look")?.unfinished ? "Carry on" : "Look at all photos again"}
          </button>
        {/if}
      </div>

      <div class="item">
        <div>
          <h3>Faces</h3>
          <p class="quiet">
            Looks for faces and groups them into people you can name, on this computer. Names and answers stay when you look
            again. It can take hours for a large library.
            {#if faces && !faces.installed}Needs a download of {megabytes(faces.bytes)}, once.{/if}
          </p>
          {#if faces?.looked && faces.left}<p class="quiet">{count(faces.left, "photo")} still to look at.</p>{/if}
          {@render news("faces")}
        </div>
        <div class="folder-actions">
          {#if !faces?.looked || faces.left || step("faces")?.unfinished}
            <button class="button" disabled={busy} onclick={() => run("library/faces", { again: false })}>
              {faces?.looked ? "Carry on" : "Find faces"}
            </button>
          {/if}
          {#if faces?.looked && !step("faces")?.unfinished}
            <button class="button" disabled={busy} onclick={() => run("library/faces", { again: true })}>
              Look for faces again
            </button>
          {/if}
        </div>
      </div>

      <div class="item">
        <div>
          <h3>Start fresh</h3>
          <p class="quiet">
            Forgets everything Wayleaf knows about your photos and reads them all from the beginning. Your photos and trips stay,
            and you can go back.
          </p>
        </div>
        <button class="button" disabled={busy || !again} onclick={() => (asking = "fresh")}>Start fresh</button>
      </div>

      {#if again?.kept}
        <div class="item">
          <div>
            <h3>Go back</h3>
            <p class="quiet">
              Wayleaf kept what it knew before{again.kept.at ? `, up to ${moment(again.kept.at)}` : ""}. Going back brings that in
              again, with its names, favourites and albums.
            </p>
          </div>
          <button class="button" disabled={busy} onclick={() => (asking = "back")}>Go back</button>
        </div>
      {/if}
    </section>

    <section aria-labelledby="folder">
      <h2 id="folder" class="group">Your folder</h2>
      <div class="item">
        <div>
          <h3>Choose another folder</h3>
          <p class="quiet">Open a different photo folder. Your trips stay where they are.</p>
        </div>
        {#if app.state?.native_picker}
          <div class="folder-actions">
            <button class="button" disabled={busy} onclick={chooseNative}>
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
          <h3>Copy a report</h3>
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

{#snippet news(id: string)}
  {#if step(id)?.unfinished}
    <p class="news">This was stopped before the end. It carries on where it was.</p>
  {:else if step(id)?.outdated}
    <p class="news">Wayleaf has learned to do this better since your photos were last read.</p>
  {/if}
{/snippet}

{#if asking === "fresh"}
  <Dialog title="Start fresh?" close={() => !changing && (asking = null)}>
    <div class="ask">
      <p>Wayleaf reads all your photos again, as if it had never seen them. With many photos this can take a while.</p>
      <p>
        <strong>What goes:</strong> names you gave to people, favourites and albums, here and in the Smriti app if you use it with
        this folder. Photos in Smriti's bin show up again.
        {#if again?.takeout}Dates and places you brought in from Google Takeout go too.{/if}
      </p>
      <p>
        <strong>What stays:</strong> your photo files, and your trips with their photos, words and covers. Until the reading is
        done, some photos in a trip may look missing.
      </p>
      <p>You can go back afterwards from this page.</p>
      {#if again?.kept?.replaced}
        <p class="warn">
          Only the last one is kept. What Wayleaf kept{again.kept.at ? ` on ${moment(again.kept.at)}` : " before"} will be removed for good.
        </p>
      {/if}
    </div>
    {#snippet foot()}
      <button class="button bare" disabled={changing} onclick={() => (asking = null)}>Cancel</button>
      <button class="button main" disabled={changing} onclick={() => change("library/fresh", { replace: !!again?.kept?.replaced })}>
        {changing ? "Starting" : "Start fresh"}
      </button>
    {/snippet}
  </Dialog>
{:else if asking === "back"}
  <Dialog title="Go back?" close={() => !changing && (asking = null)}>
    <div class="ask">
      <p>
        Wayleaf uses what it knew before{again?.kept?.at ? `, up to ${moment(again.kept.at)}` : ""}, with the names, favourites and
        albums from then. After that it looks for photos that are new since.
      </p>
      <p>What it knows now is kept in its place, so you can change back again. Your photo files and trips stay.</p>
    </div>
    {#snippet foot()}
      <button class="button bare" disabled={changing} onclick={() => (asking = null)}>Cancel</button>
      <button class="button main" disabled={changing} onclick={() => change("library/back", {})}>
        {changing ? "Going back" : "Go back"}
      </button>
    {/snippet}
  </Dialog>
{/if}

<style>
  main {
    max-width: 60rem;
    padding: 1.25rem var(--gap) 5rem;
  }
  .up {
    margin: 0 0 0.4rem -1.1rem;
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
    margin-top: 2.5rem;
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
  h3 {
    font-size: 1.05rem;
    margin-bottom: 0.2rem;
  }
  .group {
    font-size: 1.35rem;
    margin-bottom: 0.4rem;
  }
  .group + .quiet {
    margin-bottom: 1.25rem;
  }
  .group + .item {
    margin-top: 0.9rem;
  }
  .news {
    margin-top: 0.4rem;
    color: var(--leaf-strong);
    font-weight: 500;
  }
  .ask {
    display: grid;
    gap: 0.75rem;
  }
  .ask strong {
    font-weight: 500;
  }
  .warn {
    padding: 0.7rem 0.9rem;
    border-radius: 12px;
    background: var(--warn-soft);
    color: var(--warn);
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
