<script lang="ts">
  // A video as it lies among the photos: its picture, a play mark and its length.
  import { photo } from "../lib/app.svelte";
  import { clips, closed, drawnHere, wantPicture } from "../lib/videos.svelte";
  import { length } from "../lib/words";
  import Icon from "./Icon.svelte";

  let { id, wait = false, seconds = null }: { id: number; /** Going by too fast to see. */ wait?: boolean; /** When only a part of it plays. */ seconds?: number | null } = $props();
  const clip = $derived(clips.get(id));
  const drawn = $derived(!!clip?.drawn || drawnHere.has(id));
  $effect(() => {
    if (clip && !drawn && !wait) return wantPicture(id);
  });
  /** Its picture went missing: draw another, but don't go on forever. */
  let tried = false;
  function again() {
    if (clip && !tried) clips.set(id, { ...clip, drawn: false });
    tried = true;
  }
</script>

{#if drawn && !wait}<img src={drawnHere.get(id) ?? photo(id)} alt="" draggable="false" decoding="async" onerror={again} />{:else if closed.has(id)}<span class="none"><Icon name="play" size={30} /></span>{/if}
<span class="mark"><Icon name="play" size={11} filled />{#if seconds ?? clip?.seconds}{length((seconds ?? clip?.seconds)!)}{/if}</span>

<style>
  .none {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    color: var(--quiet);
  }
  .mark {
    position: absolute;
    top: 0.3rem;
    right: 0.3rem;
    display: flex;
    align-items: center;
    gap: 0.15rem;
    padding: 0.12rem 0.35rem 0.12rem 0.25rem;
    border-radius: 999px;
    background: rgb(13 18 16 / 0.6);
    color: #fff;
    font-size: 0.72rem;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    line-height: 1.2;
  }
</style>
