<script lang="ts">
  // A day's photos, in order. Drag one to move it, here or to another day.
  import type { Editing } from "../lib/editing.svelte";
  import { aspect } from "../lib/editing.svelte";
  import { drag } from "../lib/dragging.svelte";
  import { clock } from "../lib/words";
  import Framed from "./Framed.svelte";
  import Icon from "./Icon.svelte";

  let { editing, day, selected, select, add }: { editing: Editing; day: number; selected: number | null; select: (id: number) => void; add: () => void } = $props();
  const photos = $derived(editing.trip.days[day]!.photos);

  function key(e: KeyboardEvent, index: number) {
    const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    if (!step || !(e.ctrlKey || e.metaKey)) return;
    e.preventDefault();
    const to = index + step;
    if (to < 0 || to >= photos.length) return;
    const [photo] = photos.splice(index, 1);
    photos.splice(to, 0, photo!);
    editing.changed();
    const node = e.currentTarget as HTMLElement;
    queueMicrotask(() => node.focus());
  }
</script>

<div class="photos" data-day={day}>
  {#each photos as p, index (p.id)}
    <button
      class={["photo", { selected: selected === p.id, moving: drag.id === p.id, before: drag.over?.day === day && drag.over.index === index, after: drag.over?.day === day && drag.over.index === photos.length && index === photos.length - 1 }]}
      style:flex-grow={aspect(p)}
      style:flex-basis="{aspect(p) * 6.5}rem"
      style:aspect-ratio={aspect(p)}
      data-index={index}
      aria-label={`${p.caption || p.city || (p.video === undefined ? "Photo" : "Video")} ${clock(p.taken)}. Hold Control and press an arrow to move it.`}
      aria-pressed={selected === p.id}
      onpointerdown={(e) => drag.start(e, editing, p, day, index)}
      onclick={() => !drag.moved && select(p.id)}
      onkeydown={(e) => key(e, index)}
    >
      <Framed {p} size={p.size === "wide" ? "m" : "s"} />
      {#if editing.trip.cover === p.id}<span class="cover">Cover</span>{/if}
      {#if p.caption}<span class="caption" dir="auto">{p.caption}</span>{/if}
    </button>
  {/each}
  <button class={["add", { alone: !photos.length, over: drag.over?.day === day && !photos.length }]} onclick={add}>
    <Icon name="plus" /><span>{photos.length ? "Add" : "Choose photos for this day"}</span>
  </button>
  <!-- Keeps the last row from stretching. -->
  <span class="rest"></span>
</div>

<style>
  .photos {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .photo {
    position: relative;
    max-height: 14rem;
    padding: 0;
    overflow: hidden;
    border: 0;
    border-radius: 6px;
    background: var(--panel);
    cursor: grab;
    touch-action: pan-y;
  }
  .photo.selected {
    outline: 4px solid var(--leaf);
    outline-offset: -4px;
  }
  .photo.selected::after {
    position: absolute;
    inset: 0;
    border-radius: 6px;
    box-shadow: inset 0 0 0 4px var(--leaf), inset 0 0 0 6px var(--page);
    content: "";
  }
  .photo.moving {
    opacity: 0.35;
  }
  .photo.before,
  .photo.after {
    overflow: visible;
  }
  .photo.before::before,
  .photo.after::before {
    position: absolute;
    z-index: 2;
    top: 0;
    bottom: 0;
    left: -6px;
    width: 5px;
    border-radius: 3px;
    background: var(--leaf);
    content: "";
  }
  .photo.after::before {
    right: -6px;
    left: auto;
  }
  .cover {
    position: absolute;
    top: 0.5rem;
    left: 0.5rem;
    padding: 0.1rem 0.6rem;
    border-radius: 999px;
    background: var(--leaf);
    color: var(--on-leaf);
    font-size: 0.8125rem;
  }
  .caption {
    position: absolute;
    right: 0;
    bottom: 0;
    left: 0;
    display: -webkit-box;
    padding: 1.4rem 0.6rem 0.45rem;
    overflow: hidden;
    background: linear-gradient(transparent, rgb(0 0 0 / 0.72));
    color: #fff;
    font-size: 0.75rem;
    line-height: 1.25;
    text-align: start;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    white-space: normal;
  }
  .add {
    display: grid;
    place-content: center;
    justify-items: center;
    width: 5rem;
    min-height: 5rem;
    border: 1.5px dashed var(--line);
    border-radius: 6px;
    background: none;
    color: var(--quiet);
  }
  .add.alone {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 0.5rem;
    width: 100%;
  }
  .add:hover,
  .add.over {
    border-color: var(--leaf);
    color: var(--leaf);
  }
  .rest {
    flex: 1000 1 0;
  }
</style>
