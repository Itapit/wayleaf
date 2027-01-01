<script lang="ts">
  import { ask, type Settings, type ModelSize } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import { amount, count, megabytes } from "../lib/words";
  import Devices from "../parts/Devices.svelte";
  import Icon from "../parts/Icon.svelte";
  import Working from "../parts/Working.svelte";

  let s = $state<Settings | null>(null);
  const load = () => app.attempt(async () => (s = await ask<Settings>("settings")));
  void load();
  $effect(() => {
    const stop = app.watch((e) => {
      if (e.type === "job" && ["eye", "pen", "card", "film"].includes(e.job.kind) && e.job.state !== "running") void load();
    });
    return () => void stop();
  });

  let siteSaved = $state(false);
  let savedTimer: ReturnType<typeof setTimeout> | null = null;
  async function change(to: Partial<Omit<Settings, "caption_model">> & { caption_model?: ModelSize | "automatic" }, showSaved = false) {
    const now = await app.attempt(() => ask<Settings>("settings", to, "PUT"));
    if (now) {
      s = now;
      if (showSaved) {
        siteSaved = true;
        if (savedTimer) clearTimeout(savedTimer);
        savedTimer = setTimeout(() => (siteSaved = false), 2500);
      }
    }
  }
  const models = [
    { id: "eye", name: "See what photos show", why: "For better photo choices and covers." },
    { id: "pen", name: "Write captions", why: "A few a day, with the names you gave people." },
    { id: "film", name: "Show videos on sites", why: "Small copies are made with ffmpeg. Yours stay as they are." },
  ] as const;
  const sizes: { id: ModelSize; name: string }[] = [
    { id: "small", name: "Small, fastest" },
    { id: "medium", name: "Medium" },
    { id: "large", name: "Large, best" },
  ];
  const named = (size: ModelSize) => size[0].toUpperCase() + size.slice(1);
  // 16 GB sold is 15.8 GB counted.
  const gigabytes = (bytes: number) => Math.round(bytes / 2 ** 30);
  const better = $derived(
    s && !s.caption_model && s.models.pen.installed && s.models.fits !== s.models.size ? s.models : null,
  );
</script>

<svelte:head><title>Settings | Wayleaf</title></svelte:head>
{#if s}
  <main>
    <h1>Settings</h1>

    {#if app.state?.library}
      <section class="photos">
        <h2>Your photos</h2>
        <div class="item">
          <div>
            <p>{amount(app.state.library.photos, app.state.library.videos)}</p>
            <p class="quiet"><bdi>{app.state.library.root}</bdi></p>
          </div>
          <a class="button" href="/photos" {@attach link}>Folder and reading</a>
        </div>
      </section>
    {/if}

    <section class="models">
      <h2>On this computer</h2>
      <p class="quiet">Photos aren't sent anywhere.</p>
      {#each models as m (m.id)}
        <div class="item">
          <div>
            <h3>{m.name}</h3>
            <p class="quiet">{m.why}</p>
          </div>
          {#if s.models[m.id].installed}
            <span class="have"><Icon name="check" size={18} />Installed</span>
          {:else if !app.running(m.id)}
            <button class="button" onclick={() => app.attempt(() => ask("ai/install", { what: m.id }))}>Download, {megabytes(s.models[m.id].bytes)}</button>
          {/if}
        </div>
        {#each app.jobs.filter((j) => j.kind === m.id) as job (job.id)}<Working {job} />{/each}
      {/each}
      <label class="line">
        <span>
          Caption model
          <small class="quiet">
            {#if s.caption_model}
              On every computer.
            {:else}
              {named(s.models.size)} here, with {gigabytes(s.models.computer.memory)} GB of memory and {s.models.computer.card?.name ?? count(s.models.computer.cores, "core")}.
            {/if}
          </small>
        </span>
        <select class="field" value={s.caption_model ?? "automatic"} onchange={(e) => change({ caption_model: e.currentTarget.value as ModelSize | "automatic" })}>
          <option value="automatic">What fits the computer</option>
          {#each sizes as size (size.id)}<option value={size.id}>{size.name}</option>{/each}
        </select>
      </label>
      {#if s.models.card_failed}
        <p class="more quiet">The graphics card didn't work. Wayleaf tries it again next time it starts.</p>
      {:else if s.models.pen.installed && s.models.card && !s.models.card.installed && !app.running("card")}
        <p class="more">
          Much faster on the graphics card.
          <button class="button" onclick={() => app.attempt(() => ask("ai/install", { what: "card" }))}>Use it, {megabytes(s.models.card.bytes)}</button>
        </p>
      {/if}
      {#each app.jobs.filter((j) => j.kind === "card") as job (job.id)}<Working {job} />{/each}
      {#if better && !app.running("pen") && (!s.models.card || s.models.card.installed)}
        <p class="more">
          The {better.fits} one writes better captions.
          <button class="button" onclick={() => app.attempt(() => ask("ai/install", { what: "pen", size: better.fits }))}>Download it, {megabytes(better.fits_bytes)}</button>
        </p>
      {/if}
      {#if s.models.unused && !app.running("pen")}
        <p class="more quiet">
          Models for other computers take {megabytes(s.models.unused)} on the drive.
          <button class="button bare" onclick={() => app.attempt(async () => (s = await ask<Settings>("ai/unused", undefined, "DELETE")))}>Remove them</button>
        </p>
      {/if}
      <label class="line">
        <span>
          Write captions in
          {#if s.language === "Hebrew"}<small class="quiet">Translated on this computer</small>{/if}
        </span>
        <select class="field" value={s.language} onchange={(e) => change({ language: e.currentTarget.value })}>
          {#each new Set(["English", "Hebrew", "French", "German", "Spanish", s.language]) as language (language)}<option>{language}</option>{/each}
        </select>
      </label>
    </section>

    <section class="sites">
      <div class="sec-head">
        <h2>Sites</h2>
        {#if siteSaved}<span class="have" role="status"><Icon name="check" size={16} />Saved</span>{/if}
      </div>
      <label class="line">
        <span>Name of the site with all trips</span>
        <input class="field" dir="auto" maxlength="80" value={s.home_title} onchange={(e) => change({ home_title: e.currentTarget.value }, true)} />
      </label>
      <label class="line">
        <span>Biggest size of a trip's site, in MB</span>
        <input class="field num" type="number" min="5" max="1000" value={s.site_budget_mb} onchange={(e) => change({ site_budget_mb: Number(e.currentTarget.value) || 100 }, true)} />
      </label>
    </section>

    <Devices />

    <section class="end">
      <div class="quit">
        <button class="button" onclick={() => app.attempt(() => ask("quit", {}))}>Close Wayleaf</button>
        <p class="quiet">Do this before unplugging the drive.</p>
      </div>
      <p class="quiet version">Wayleaf {app.state?.version}</p>
    </section>
  </main>
{/if}

<style>
  main {
    display: grid;
    gap: 1rem;
    padding: 1.25rem var(--gap) 5rem;
  }
  h1 {
    font-size: 2rem;
  }
  section {
    padding: 1.4rem 1.5rem 1.6rem;
    border: 1px solid var(--line);
    border-radius: 16px;
  }
  @media (min-width: 72rem) {
    main {
      grid-template-columns: 1fr 1fr;
      grid-template-rows: auto auto auto 1fr;
      column-gap: 1.25rem;
    }
    h1,
    .end {
      grid-column: 1 / -1;
    }
    .models {
      grid-area: 2 / 1 / span 3;
      align-self: start;
    }
    .photos,
    .photos ~ .sites {
      grid-column: 2;
    }
    .sites {
      align-self: start;
    }
  }
  .sec-head {
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }
  h2 {
    font-size: 1.3rem;
  }
  h3 {
    font-size: 1.05rem;
  }
  .item {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
    margin-top: 1.25rem;
  }
  .item div {
    flex: 1 1 18rem;
  }
  .more {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 0.75rem;
    margin-top: 0.75rem;
    font-size: 0.9375rem;
  }
  .have {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    color: var(--leaf);
    font-size: 0.9375rem;
  }
  .line {
    display: grid;
    grid-template-columns: 1fr minmax(9rem, 16rem);
    align-items: center;
    gap: 1rem;
    margin-top: 1.1rem;
  }
  .num {
    max-width: 7rem;
    justify-self: start;
  }
  small {
    display: block;
  }
  @media (max-width: 34rem) {
    .line {
      grid-template-columns: 1fr;
      gap: 0.35rem;
    }
    .num {
      justify-self: start;
    }
  }
  .end {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.5rem 0;
    border: 0;
  }
  .quit {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 0.9rem;
  }
  .version {
    font-size: 0.9rem;
  }
</style>
