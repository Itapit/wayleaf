<script lang="ts">
  // Which album these photos go in: one there is, or a new one.
  import { ask, type Album, type Albums } from "../lib/api";
  import { fillAlbum, makeAlbum, sayAdded } from "../lib/albums.svelte";
  import { app, photo } from "../lib/app.svelte";
  import { some } from "../lib/videos.svelte";
  import { amount } from "../lib/words";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";

  let { photos, close, done, over = false }: { photos: number[]; close: () => void; done?: () => void; /** Over a large photo. */ over?: boolean } = $props();

  let albums = $state.raw<Album[] | null>(null);
  let name = $state("");
  let busy = $state(false);
  void app.attempt(() => ask<Albums>("albums")).then((all) => (albums = all?.albums ?? []));

  function finish(album: Album, added: number) {
    // Closing takes the photos away.
    const words = added ? some(photos, added) : null;
    close();
    done?.();
    sayAdded(album, words, !over);
  }
  async function make(e: Event) {
    e.preventDefault();
    if (busy || !name.trim()) return;
    busy = true;
    const album = await makeAlbum(name, photos);
    busy = false;
    if (album) finish(album, album.photos + album.videos);
  }
  async function add(album: Album) {
    if (busy) return;
    busy = true;
    const added = await fillAlbum(album.id, photos, true);
    busy = false;
    if (added !== undefined) finish(album, added);
  }
</script>

<Dialog title="Add to album" {close}>
  <form onsubmit={make}>
    <input class="field" dir="auto" maxlength="120" aria-label="New album" placeholder="New album" bind:value={name} />
    <button class="button main" type="submit" disabled={busy || !name.trim()}>Create</button>
  </form>
  {#if albums?.length}
    <ul>
      {#each albums as album (album.id)}
        <li>
          <button disabled={busy} onclick={() => add(album)}>
            <span class="cover">{#if album.cover}<img src={photo(album.cover)} alt="" />{:else}<Icon name="album" />{/if}</span>
            <span class="words"><bdi>{album.name}</bdi><span class="quiet">{amount(album.photos, album.videos)}</span></span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</Dialog>

<style>
  form {
    display: flex;
    gap: 0.5rem;
  }
  ul {
    margin: 1rem -0.75rem 0;
  }
  li button {
    display: flex;
    align-items: center;
    gap: 0.9rem;
    width: 100%;
    padding: 0.4rem 0.75rem;
    border: 0;
    border-radius: 12px;
    background: none;
    text-align: start;
  }
  li button:hover {
    background: var(--panel);
  }
  .cover {
    display: grid;
    flex: none;
    place-items: center;
    width: 3.25rem;
    height: 3.25rem;
    overflow: hidden;
    border-radius: 10px;
    background: var(--panel);
    color: var(--quiet);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .words {
    display: grid;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .words .quiet {
    font-size: 0.9rem;
  }
</style>
