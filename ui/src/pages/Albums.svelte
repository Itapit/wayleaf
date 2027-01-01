<script lang="ts">
  import { ask, type Albums } from "../lib/api";
  import { makeAlbum } from "../lib/albums.svelte";
  import { app, link, photo } from "../lib/app.svelte";
  import { amount } from "../lib/words";
  import Dialog from "../parts/Dialog.svelte";
  import Icon from "../parts/Icon.svelte";

  let all = $state.raw<Albums | null>(null);
  let asked = 0;
  async function load() {
    const mine = ++asked;
    const now = await app.attempt(() => ask<Albums>("albums"));
    if (now && mine === asked) all = now;
  }
  $effect(() => {
    void app.state;
    void load();
  });
  $effect(() =>
    app.watch((e) => {
      if (e.type === "albums") void load();
    }),
  );

  let making = $state<{ name: string; busy: boolean } | null>(null);
  async function make(e: Event) {
    e.preventDefault();
    if (!making || making.busy || !making.name.trim()) return;
    making.busy = true;
    const album = await makeAlbum(making.name);
    making.busy = false;
    if (album) app.go(`/albums/${album.id}`);
  }
</script>

{#snippet card(href: string, name: string, inside: string, cover: number | null, icon: "heart" | "album")}
  <a {href} {@attach link}>
    <span class="cover">{#if cover}<img src={photo(cover, "m")} alt="" loading="lazy" />{:else}<Icon name={icon} size={34} />{/if}</span>
    <strong>{#if icon === "heart"}<Icon name="heart" size={18} filled />{/if}<bdi>{name}</bdi></strong>
    <span class="quiet">{inside}</span>
  </a>
{/snippet}

<svelte:head><title>Albums | Wayleaf</title></svelte:head>
<main>
  <div class="head">
    <h1>Albums</h1>
    {#if !app.view}<button class="button main" onclick={() => (making = { name: "", busy: false })}><Icon name="plus" size={18} />New album</button>{/if}
  </div>
  {#if all}
    <ul>
      <li>{@render card("/favourites", "Favourites", amount(all.favourites.photos, all.favourites.videos), all.favourites.cover, "heart")}</li>
      {#each all.albums as album (album.id)}
        <li>{@render card(`/albums/${album.id}`, album.name, amount(album.photos, album.videos), album.cover, "album")}</li>
      {/each}
    </ul>
  {/if}
</main>

{#if making}
  <Dialog title="New album" close={() => (making = null)}>
    <form id="new-album" onsubmit={make}>
      <label>
        <span class="label">Album name</span>
        <!-- svelte-ignore a11y_autofocus -->
        <input class="field" dir="auto" maxlength="120" autofocus bind:value={making.name} />
      </label>
    </form>
    {#snippet foot()}
      <button class="button" onclick={() => (making = null)}>Cancel</button>
      <button class="button main" type="submit" form="new-album" disabled={making!.busy || !making!.name.trim()}>Create album</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  main {
    padding: 0.9rem var(--gap) 5rem;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    margin: 0.5rem 0 1.25rem;
  }
  h1 {
    font-size: 1.5rem;
  }
  ul {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(13rem, 45%), 1fr));
    gap: 1.5rem 1rem;
  }
  a {
    display: grid;
    text-decoration: none;
  }
  .cover {
    display: grid;
    place-items: center;
    overflow: hidden;
    margin-bottom: 0.6rem;
    border-radius: 16px;
    background: var(--panel);
    color: var(--quiet);
    aspect-ratio: 1;
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    transition: transform 0.5s;
  }
  a:hover img {
    transform: scale(1.025);
  }
  strong {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  a > .quiet {
    font-size: 0.9rem;
  }
</style>
