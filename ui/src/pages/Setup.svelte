<script lang="ts">
  import { ask, type Folders } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import Icon from "../parts/Icon.svelte";

  let here = $state<Folders | null>(null);
  let opening = $state(false);
  let drawing = $state(false);

  async function look(path: string) {
    const found = await app.attempt(() => ask<Folders>(`folders?path=${encodeURIComponent(path)}`));
    if (found) here = found;
  }
  void look("");

  async function choose() {
    if (!here?.path) return;
    opening = true;
    const ok = await app.attempt(() => ask("library", { path: here!.path }));
    opening = false;
    if (ok) {
      await app.refresh();
      app.go("/");
    }
  }

  async function samples() {
    drawing = true;
    const ok = await app.attempt(() => ask("library/samples", {}));
    drawing = false;
    if (ok) {
      await app.refresh();
      app.go("/");
    }
  }
  const last = $derived(here?.path.split(/[\\/]/).filter(Boolean).at(-1) ?? here?.path);
</script>

<svelte:head><title>Choose your photos | Wayleaf</title></svelte:head>
<main>
  <img src="/leaf.svg" alt="" width="56" height="56" />
  <h1>Where are your photos?</h1>
  <p class="quiet">
    Choose the folder that holds all of them, such as the one with a folder for each year. Wayleaf only reads your photos.
    It never changes, moves or uploads them.
  </p>
  {#if app.state?.missing}
    <p class="missing">Last time it was {app.state.missing}. Plug that drive in and start Wayleaf again, or choose another folder.</p>
  {/if}

  {#if here}
    <div class="picker">
      <div class="where">
        {#if here.parent !== null}
          <button class="round" aria-label="Up one folder" onclick={() => look(here!.parent!)}><Icon name="back" /></button>
        {/if}
        <bdi>{here.path || "This computer"}</bdi>
      </div>
      <ul>
        {#each here.folders as folder (folder.path)}
          <li>
            <button onclick={() => look(folder.path)}>
              <Icon name="folder" />
              <bdi>{folder.name}</bdi>
              {#if folder.indexed}<span class="known">Already indexed by Smriti</span>{/if}
              <Icon name="next" size={18} />
            </button>
          </li>
        {:else}
          <li class="empty quiet">No folders inside this one.</li>
        {/each}
      </ul>
      <div class="choose">
        {#if app.state?.library}<button class="button bare" onclick={() => app.go("/")}>Cancel</button>{/if}
        <button class="button main" disabled={!here.path || opening || drawing} onclick={choose}>
          {here.path ? `Use “${last}”` : "Open a folder first"}
        </button>
      </div>
    </div>
  {/if}
  <p class="try quiet">
    Just looking?
    <button class="link" disabled={opening || drawing} onclick={samples}>
      {drawing ? "Drawing the photos, half a minute or so" : "Try it with two sample trips"}
    </button>
  </p>
</main>

<style>
  main {
    max-width: 38rem;
    margin: 0 auto;
    padding: clamp(2rem, 9vh, 6rem) 1.25rem 3rem;
  }
  h1 {
    margin: 1.25rem 0 0.6rem;
    font-size: clamp(1.8rem, 5vw, 2.4rem);
  }
  .missing {
    margin-top: 1rem;
    padding: 0.8rem 1rem;
    border-radius: 10px;
    background: var(--warn-soft);
    color: var(--warn);
  }
  .try {
    margin-top: 1.25rem;
  }
  .link {
    padding: 0.3rem 0;
    border: 0;
    background: none;
    color: var(--leaf);
    font-weight: 500;
    text-decoration: underline;
    text-underline-offset: 0.2em;
  }
  .picker {
    margin-top: 1.75rem;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: 16px;
  }
  .where {
    display: flex;
    align-items: center;
    gap: 0.3rem;
    min-height: 3.2rem;
    padding: 0.3rem 0.6rem;
    border-bottom: 1px solid var(--line);
    font-weight: 500;
  }
  .where bdi {
    padding: 0 0.5rem;
    overflow-wrap: anywhere;
  }
  ul {
    height: min(22rem, 45vh);
    overflow: auto;
  }
  li button {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    width: 100%;
    padding: 0.65rem 1rem;
    border: 0;
    background: none;
    text-align: start;
  }
  li button:hover {
    background: var(--panel);
  }
  li button:focus-visible {
    outline-offset: -3px;
  }
  li bdi {
    flex: 1;
    overflow-wrap: anywhere;
  }
  .known {
    color: var(--leaf);
    font-size: 0.875rem;
  }
  .empty {
    padding: 1.5rem;
  }
  .choose {
    display: flex;
    justify-content: flex-end;
    gap: 0.5rem;
    padding: 0.8rem;
    border-top: 1px solid var(--line);
  }
  .choose .button {
    white-space: normal;
    overflow-wrap: anywhere;
  }
</style>
