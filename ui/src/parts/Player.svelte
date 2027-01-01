<script lang="ts">
  // One video, large: the file itself from the drive, or a way to open it elsewhere.
  import { ask } from "../lib/api";
  import { app, photo } from "../lib/app.svelte";
  import { clips, plays, release, videoFile } from "../lib/videos.svelte";
  import Icon from "./Icon.svelte";

  let { id }: { id: number } = $props();
  let video = $state<HTMLVideoElement>();
  let trouble = $state<{ text: string; there: boolean } | null>(null);
  let opening = $state(false);

  $effect(() => {
    const shown = video;
    if (!shown) return;
    // The browser may say no, before anything was pressed: then it waits.
    void shown.play().catch(() => {});
    return () => release(shown);
  });

  /** A file this browser doesn't know, or one that isn't there? */
  async function failed() {
    if (trouble) return;
    trouble = { text: "This browser can't play this video.", there: true };
    try {
      const answer = await fetch(videoFile(id), { headers: { range: "bytes=0-0" } });
      if (!answer.ok) trouble = { text: app.view ? "That video isn't there." : "That video isn't there. Is the drive plugged in?", there: false };
    } catch {
      trouble = { text: app.view ? "Can't reach the main computer." : "Wayleaf isn't running any more. Start it again from its icon.", there: false };
    }
  }

  async function open() {
    opening = true;
    const done = await app.attempt(async () => {
      await ask(`videos/${id}/open`, {});
      return true;
    });
    opening = false;
    if (done) app.say("Opened in your video player.");
  }

  /** The space bar, wherever the keyboard is. */
  export function toggle() {
    if (!video) return;
    if (video.paused) void video.play().catch(() => {});
    else video.pause();
  }
</script>

{#if trouble}
  <div class="trouble">
    <p>{trouble.text}</p>
    {#if trouble.there && !app.view}<button class="button" disabled={opening} onclick={open}><Icon name="out" size={18} />Open in your video player</button>{/if}
  </div>
{:else}
  <!-- svelte-ignore a11y_media_has_caption -->
  <video bind:this={video} src={videoFile(id)} poster={clips.get(id)?.drawn ? photo(id, "m") : undefined} controls playsinline
    onloadedmetadata={(e) => plays(e.currentTarget) || failed()} onerror={failed}></video>
{/if}

<style>
  video {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .trouble {
    display: grid;
    justify-items: center;
    gap: 1rem;
    padding: 4rem 1.25rem 1.5rem;
    text-align: center;
  }
</style>
