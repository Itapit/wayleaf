<script lang="ts">
  import { ask, type Settings, type ModelSize } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import { megabytes } from "../lib/words";
  import Icon from "../parts/Icon.svelte";
  import Working from "../parts/Working.svelte";

  let s = $state<Settings | null>(null);
  const load = () => app.attempt(async () => (s = await ask<Settings>("settings")));
  void load();
  $effect(() => {
    const stop = app.watch((e) => {
      if (e.type === "job" && ["eye", "pen"].includes(e.job.kind) && e.job.state !== "running") void load();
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
  let given = $state({ claude: "", vercel: "" });
  async function keep(which: "claude" | "vercel") {
    const kept = await app.attempt(() => ask<{ stored: boolean }>(`keys/${which}`, { key: given[which] }, "PUT"));
    if (!kept) return;
    given[which] = "";
    app.say(kept.stored ? "Saved in this computer's key store." : "Kept until Wayleaf closes: this computer has no key store.");
    void load();
  }
  const forget = (which: "claude" | "vercel") => app.attempt(async () => { await ask(`keys/${which}`, undefined, "DELETE"); await load(); });

  const models = [
    { id: "eye", name: "See what photos show", why: "Better photo choices, covers and pages. Looks for beaches, mountains, sunsets and more." },
    { id: "pen", name: "Write captions", why: "Writes a line under each photo. It takes a few seconds a photo, more on an older computer, and you can stop it any time." },
  ] as const;
  const sizes: { id: ModelSize; name: string }[] = [
    { id: "small", name: "Small, fastest" },
    { id: "medium", name: "Medium" },
    { id: "large", name: "Large, slowest" },
  ];
  const named = (size: ModelSize) => size[0].toUpperCase() + size.slice(1);
  // 16 GB sold is 15.8 GB counted.
  const gigabytes = (bytes: number) => Math.round(bytes / 2 ** 30);
  const better = $derived(
    s && !s.caption_model && s.models.pen.installed && s.models.fits !== s.models.size ? s.models : null,
  );
  const keys = $derived(([
    { id: "vercel", name: "Vercel token", where: "https://vercel.com/account/settings/tokens", why: "Needed to publish. Make one on Vercel's site and paste it here." },
    { id: "claude", name: "Claude key", where: "https://platform.claude.com/settings/keys", why: "Only for trips where you let Claude help. Claude Opus 5.6 keeps what it's sent for 30 days." },
  ] as const).filter((k) => k.id !== "claude" || s?.claude_on));
</script>

<svelte:head><title>Settings | Wayleaf</title></svelte:head>
<header><a class="button bare" href="/" {@attach link}><Icon name="back" size={18} />Trips</a></header>
{#if s}
  <main>
    <h1>Settings</h1>

    <section>
      <h2>On this computer</h2>
      <p class="quiet">These models run here. Photos aren't sent anywhere.</p>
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
              Used on every computer you plug the drive into.
            {:else}
              {named(s.models.size)} here: this computer has {gigabytes(s.models.computer.memory)} GB of memory and {s.models.computer.cores} cores.
            {/if}
          </small>
        </span>
        <select class="field" value={s.caption_model ?? "automatic"} onchange={(e) => change({ caption_model: e.currentTarget.value as ModelSize | "automatic" })}>
          <option value="automatic">What fits the computer</option>
          {#each sizes as size (size.id)}<option value={size.id}>{size.name}</option>{/each}
        </select>
      </label>
      {#if better && !app.running("pen")}
        <p class="more">
          This computer can run the {better.fits} one, which writes better captions.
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
          {#if s.language === "Hebrew"}<small class="quiet">Written in English, then translated on this computer</small>{/if}
        </span>
        <select class="field" value={s.language} onchange={(e) => change({ language: e.currentTarget.value })}>
          {#each new Set(["English", "Hebrew", "French", "German", "Spanish", s.language]) as language (language)}<option>{language}</option>{/each}
        </select>
      </label>
    </section>

    <section>
      <h2>Keys</h2>
      <p class="quiet">Kept in this computer's own key store, not on the drive. On another computer you add them again.</p>
      {#each keys as k (k.id)}
        <div class="item">
          <div>
            <h3>{k.name}</h3>
            <p class="quiet">{k.why} <a class="get-link" href={k.where} target="_blank" rel="noopener noreferrer">Get one</a></p>
          </div>
          {#if s[k.id]}
            <span class="have"><Icon name="check" size={18} />Added</span>
            <button class="button bare" onclick={() => forget(k.id)}>Remove</button>
          {/if}
        </div>
        {#if !s[k.id]}
          <form onsubmit={(e) => { e.preventDefault(); void keep(k.id); }}>
            <input class="field" type="password" autocomplete="off" spellcheck="false" aria-label={k.name} placeholder="Paste it here" bind:value={given[k.id]} />
            <button class="button" disabled={!given[k.id].trim()}>Save</button>
          </form>
        {/if}
      {/each}
    </section>

    <section>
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
        <input class="field num" type="number" min="5" max="100" value={s.site_budget_mb} onchange={(e) => change({ site_budget_mb: Number(e.currentTarget.value) || 20 }, true)} />
      </label>
      <label class="line">
        <span>Vercel team<small class="quiet">Empty for your own account</small></span>
        <input class="field" value={s.vercel_team} onchange={(e) => change({ vercel_team: e.currentTarget.value }, true)} />
      </label>
    </section>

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
  section {
    margin-top: 2.5rem;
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
  .get-link {
    white-space: nowrap;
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
  form {
    display: flex;
    gap: 0.5rem;
    margin-top: 0.6rem;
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
    padding-top: 1.5rem;
    border-top: 1px solid var(--line);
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
