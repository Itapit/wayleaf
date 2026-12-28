<script lang="ts">
  // An album's name, and deleting it.
  import { tick } from "svelte";
  import type { Album } from "../lib/api";
  import { asOne, changeAlbum, deleteAlbum } from "../lib/albums.svelte";
  import { app } from "../lib/app.svelte";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";

  let { album, close, renamed }: { album: Album; close: () => void; renamed: (to: Album) => void } = $props();

  // svelte-ignore state_referenced_locally
  let name = $state(album.name);
  let sure = $state(false);
  let busy = $state(false);

  async function save(e: Event) {
    e.preventDefault();
    if (busy || !name.trim()) return;
    busy = true;
    const now = await changeAlbum(album.id, { name });
    busy = false;
    if (!now) return;
    renamed(now);
    close();
  }
  async function remove() {
    // Leave first, or this page asks for an album that is gone.
    const { id, name } = album;
    app.go("/albums");
    await tick();
    if (await deleteAlbum(id)) app.say(`${asOne(name)} was deleted.`);
  }
</script>

{#if sure}
  <Dialog title="Delete this album?" {close}>
    <p>Only the album goes. Its photos stay where they are.</p>
    {#snippet foot()}
      <button class="button" onclick={() => (sure = false)}>Cancel</button>
      <button class="button bad" onclick={remove}>Delete album</button>
    {/snippet}
  </Dialog>
{:else}
  <Dialog title="Edit album" {close}>
    <form id="edit-album" onsubmit={save}>
      <label>
        <span class="label">Album name</span>
        <input class="field" dir="auto" maxlength="120" bind:value={name} />
      </label>
      <p class="quiet">To change the cover, choose one photo and press Use as cover.</p>
    </form>
    {#snippet foot()}
      <button class="button bad" onclick={() => (sure = true)}><Icon name="trash" size={18} />Delete</button>
      <span class="space"></span>
      <button class="button main" type="submit" form="edit-album" disabled={busy || !name.trim()}>Save</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  form {
    display: grid;
    gap: 1rem;
  }
  .space {
    flex: 1;
  }
</style>
