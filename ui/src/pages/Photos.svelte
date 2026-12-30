<script lang="ts">
  import { ask, type Again, type FacesState, type PickResult } from "../lib/api";
  import { app, libraryJob, link } from "../lib/app.svelte";
  import { count, looked, megabytes, moment } from "../lib/words";
  import Dialog from "../parts/Dialog.svelte";
  import Icon from "../parts/Icon.svelte";
  import Working from "../parts/Working.svelte";

  /** Fewer photos than this are read before anyone has read a warning. */
  const MANY = 2000;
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

  /** `long` is what it can take with many photos. */
  async function run(path: string, body: object = {}, long?: string) {
    const began = await app.attempt(async () => (await ask(path, body), true));
    if (began && long && lib && lib.photos > MANY) app.say(`This can take ${long}. You can use Wayleaf meanwhile, or stop and carry on later.`);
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
    <header>
      <div>
        <h1>Your photos</h1>
        <p class="folder quiet"><Icon name="folder" size={18} /><bdi>{lib.root}</bdi></p>
      </div>
      <div class="actions">
        {#if app.state?.native_picker}
          <a class="button bare" href="/folder" {@attach link}>Browse here instead</a>
          <button class="button" disabled={busy} onclick={chooseNative}>
            <Icon name="folder" size={18} />{picking ? "Waiting for folder window" : "Choose another folder"}
          </button>
        {:else}
          <a class="button" href="/folder" {@attach link}><Icon name="folder" size={18} />Choose another folder</a>
        {/if}
        <button class="button main" disabled={busy} onclick={() => run("library/scan")}>
          <Icon name="refresh" size={18} />Look for new photos
        </button>
      </div>
    </header>

    {#if work}
      <div class="progress"><Working job={work} /></div>
    {/if}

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

    <section aria-labelledby="again">
      <h2 id="again">Read photos again</h2>
      <ul class="cards">
        <li>
          <Icon name="photo" />
          <h3>Dates and places</h3>
          <p class="quiet">From every photo.</p>
          {@render news("details")}
          <button class="button" aria-label="Read all photos again" disabled={busy} onclick={() => run("library/reread", {}, "a few minutes")}>
            {step("details")?.unfinished ? "Carry on" : "Read again"}
          </button>
        </li>
        <li>
          <Icon name="pin" />
          <h3>Place names</h3>
          <p class="quiet">Towns and countries only.</p>
          <button class="button" aria-label="Name places again" disabled={busy} onclick={() => run("library/places")}>Name again</button>
        </li>
        <li>
          <Icon name="eye" />
          <h3>What photos show</h3>
          <p class="quiet">Beaches, mountains, sunsets.</p>
          {@render news("look")}
          {#if again && !again.can_look}
            <a class="button" href="/settings" {@attach link}>Get it in Settings</a>
          {:else}
            <button class="button" aria-label="Look at all photos again" disabled={busy} onclick={() => run("library/look", {}, "about an hour")}>
              {step("look")?.unfinished ? "Carry on" : "Look again"}
            </button>
          {/if}
        </li>
        <li>
          <Icon name="people" />
          <h3>Faces</h3>
          <p class="quiet">
            {#if faces && !faces.installed}
              Downloads {megabytes(faces.bytes)} once.
            {:else if faces?.looked && faces.left}
              {count(faces.left, "photo")} still to look at.
            {:else}
              The names you gave stay.
            {/if}
          </p>
          {@render news("faces")}
          <div class="actions">
            {#if !faces?.looked || faces.left || step("faces")?.unfinished}
              <button class="button" disabled={busy} onclick={() => run("library/faces", { again: false }, "hours")}>
                {faces?.looked ? "Carry on" : "Find faces"}
              </button>
            {/if}
            {#if faces?.looked && !step("faces")?.unfinished}
              <button class="button" aria-label="Look for faces again" disabled={busy} onclick={() => run("library/faces", { again: true }, "hours")}>
                Look again
              </button>
            {/if}
          </div>
        </li>
      </ul>
    </section>

    <section aria-labelledby="more">
      <h2 id="more">More</h2>
      <ul class="cards">
        <li>
          <Icon name="refresh" />
          <h3>From the beginning</h3>
          <p class="quiet">Reads everything as if new.</p>
          <button class="button" disabled={busy || !again} onclick={() => (asking = "fresh")}>Start fresh</button>
        </li>
        {#if again?.kept}
          <li>
            <Icon name="undo" />
            <h3>Before the fresh start</h3>
            <p class="quiet">{again.kept.at ? `Kept from ${moment(again.kept.at)}.` : "Still kept."}</p>
            <button class="button" disabled={busy} onclick={() => (asking = "back")}>Go back</button>
          </li>
        {/if}
        <li>
          <Icon name="info" />
          <h3>Report</h3>
          <p class="quiet">Counts only, to help fix things.</p>
          <button class="button" disabled={loadingReport} onclick={copyReport}>
            {#if copyState === "copied"}
              <Icon name="check" size={18} />Copied
            {:else if loadingReport}
              Preparing report
            {:else}
              Copy a report
            {/if}
          </button>
        </li>
      </ul>
      {#if reportText !== null}
        <div class="report-box">
          <div class="report-bar">
            <span class="quiet">{copyState === "copied" ? "Copied to clipboard. Counts only." : "Counts only."}</span>
            <button class="button bare" onclick={() => (reportText = null)}>Hide</button>
          </div>
          <pre class="report-text">{reportText}</pre>
        </div>
      {/if}
    </section>
  </main>
{/if}

{#snippet news(id: string)}
  {#if step(id)?.unfinished}
    <p class="news">Stopped before the end.</p>
  {:else if step(id)?.outdated}
    <p class="news">Wayleaf does this better now.</p>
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
    padding: 1.25rem var(--gap) 5rem;
  }
  .up {
    margin: 0 0 0.4rem -1.1rem;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    justify-content: space-between;
    gap: 1rem;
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
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }
  .stats {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(9.5rem, 1fr));
    margin: 1.5rem 0 0;
    padding: 1.1rem 0;
    border-radius: 16px;
    background: var(--panel);
  }
  .stats div {
    padding: 0.35rem 1.4rem;
  }
  dt {
    color: var(--quiet);
    font-size: 0.875rem;
  }
  dd {
    margin: 0.1rem 0 0;
    font-size: 1.3rem;
    font-weight: 500;
    white-space: nowrap;
  }
  .progress {
    margin-top: 1.25rem;
  }
  section {
    margin-top: 2.25rem;
  }
  h2 {
    margin-bottom: 0.9rem;
    font-size: 1.25rem;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(15.5rem, 100%), 1fr));
    gap: 0.9rem;
  }
  .cards li {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    padding: 1.25rem;
    border: 1px solid var(--line);
    border-radius: 16px;
  }
  .cards li > :global(svg) {
    margin-bottom: 0.8rem;
    color: var(--leaf);
  }
  .cards li > :last-child {
    margin-top: auto;
  }
  .cards li > :nth-last-child(2) {
    margin-bottom: 1.1rem;
  }
  h3 {
    margin-bottom: 0.2rem;
    font-size: 1.05rem;
  }
  .news {
    margin-top: 0.35rem;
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
  .report-box {
    margin-top: 0.9rem;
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
      grid-template-columns: 1fr 1fr;
    }
    .cards {
      gap: 0.6rem;
    }
    /* A row for each: the name and what it is, and its button beside them. */
    .cards li {
      display: grid;
      grid-template-columns: 1fr auto;
      gap: 0 0.9rem;
      align-items: center;
      padding: 0.9rem 1rem;
    }
    .cards li > :global(svg) {
      display: none;
    }
    .cards li > :global(*) {
      grid-column: 1;
    }
    .cards li > :last-child {
      grid-area: 1 / 2 / span 3;
      margin: 0;
    }
    .cards li > :nth-last-child(2) {
      margin-bottom: 0;
    }
  }
</style>
