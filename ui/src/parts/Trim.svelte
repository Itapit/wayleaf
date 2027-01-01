<script lang="ts">
  // The part of a video that the site plays: the video itself, and where that part begins and ends.
  import type { TripPhoto } from "../lib/api";
  import { photo } from "../lib/app.svelte";
  import { endAt, LONGEST, part, seconds, SHORTEST, startAt } from "../lib/cut";
  import { clips, closed, meet, plays, release, videoFile } from "../lib/videos.svelte";
  import { length } from "../lib/words";
  import Icon from "./Icon.svelte";

  let { p, changed }: { p: TripPhoto; changed: () => void } = $props();
  let video = $state<HTMLVideoElement>();
  let unplayable = $state(false);
  let on = $state(false);
  /** As the player found it, when the file didn't say. */
  let found = $state(0);

  $effect(() => meet([p.id]));
  $effect(() => {
    const shown = video;
    if (shown) return () => release(shown);
  });
  const of = $derived(p.video || found);
  const cut = $derived(part(of, p.clip));

  function met(e: Event & { currentTarget: HTMLVideoElement }) {
    const v = e.currentTarget;
    if (!plays(v)) return void (unplayable = true);
    if (Number.isFinite(v.duration)) found = Math.round(v.duration * 1000);
    v.currentTime = cut.from / 1000;
  }
  function show(ms: number) {
    if (!video) return;
    video.pause();
    video.currentTime = ms / 1000;
  }
  function start(ms: number) {
    p.clip = startAt(ms, cut, of);
    show(p.clip.from);
    changed();
  }
  function end(ms: number) {
    p.clip = endAt(ms, cut, of);
    // The last picture that is still in it.
    show(Math.max(p.clip.from, p.clip.to - 40));
    changed();
  }
  function play() {
    if (!video) return;
    if (!video.paused) return video.pause();
    const at = video.currentTime * 1000;
    if (at < cut.from || at >= cut.to - 100) video.currentTime = cut.from / 1000;
    void video.play().catch(() => {});
  }
  function stopAtEnd() {
    if (video && !video.paused && video.currentTime * 1000 >= cut.to) video.pause();
  }
</script>

<div class="view" style:aspect-ratio={p.w && p.h ? p.w / p.h : 16 / 9}>
  {#if unplayable || closed.has(p.id)}
    <p class="quiet">This browser can't play this video. Most of them can still go on the site.</p>
  {:else}
    <!-- svelte-ignore a11y_media_has_caption -->
    <video bind:this={video} src={videoFile(p.id)} poster={clips.get(p.id)?.drawn ? photo(p.id, "m") : undefined} playsinline preload="metadata"
      onloadedmetadata={met} onerror={() => (unplayable = true)} ontimeupdate={stopAtEnd} onplay={() => (on = true)} onpause={() => (on = false)}></video>
    <button class="play" aria-label={on ? "Pause" : "Play this part"} onclick={play}>
      {#if on}<svg width="22" height="22" viewBox="0 0 24 24" aria-hidden="true"><path d="M7 5h3.500v14H7zM13.500 5H17v14h-3.500z" fill="currentColor" /></svg>{:else}<Icon name="play" filled />{/if}
    </button>
  {/if}
</div>

{#if of > SHORTEST}
  <div class="ends" role="group" aria-label="The part that plays">
    <label>
      <span>Starts at</span>
      <input type="range" min="0" max={of} step="100" value={cut.from} aria-valuetext={length(cut.from / 1000)} oninput={(e) => start(Number(e.currentTarget.value))} />
      <output>{length(cut.from / 1000)}</output>
    </label>
    <label>
      <span>Ends at</span>
      <input type="range" min="0" max={of} step="100" value={cut.to} aria-valuetext={length(cut.to / 1000)} oninput={(e) => end(Number(e.currentTarget.value))} />
      <output>{length(cut.to / 1000)}</output>
    </label>
    <p class="quiet">{length(seconds(cut))} plays on the site{of > LONGEST ? ", a minute at most" : ""}. The video itself stays whole.</p>
  </div>
{/if}

<style>
  .view {
    position: relative;
    display: grid;
    place-items: center;
    max-width: 100%;
    max-height: 40vh;
    margin: 0 auto;
    overflow: hidden;
    border-radius: 8px;
    background: var(--panel);
  }
  .view p {
    padding: 1rem;
    text-align: center;
  }
  video {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .play {
    position: absolute;
    right: 0.6rem;
    bottom: 0.6rem;
    display: grid;
    place-items: center;
    width: 2.75rem;
    height: 2.75rem;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: rgb(13 18 16 / 0.6);
    color: #fff;
  }
  .ends {
    display: grid;
    gap: 0.35rem;
    margin-top: 0.85rem;
  }
  label {
    display: grid;
    grid-template-columns: 4.6rem 1fr 3rem;
    align-items: center;
    gap: 0.6rem;
  }
  input {
    width: 100%;
    min-height: 2.2rem;
    accent-color: var(--leaf);
  }
  output {
    font-variant-numeric: tabular-nums;
    text-align: end;
  }
  .ends p {
    font-size: 0.9375rem;
  }
  @media (max-width: 62rem) {
    .view {
      max-height: 30vh;
    }
  }
</style>
