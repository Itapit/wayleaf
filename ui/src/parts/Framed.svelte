<script lang="ts">
  // A photo as the trip shows it: with its crop, filling its box.
  import type { TripPhoto } from "../lib/api";
  import { photo } from "../lib/app.svelte";
  let { p, size = "s", alt = "" }: { p: TripPhoto; size?: "s" | "m" | "full"; alt?: string } = $props();
  // A big photo takes a moment: the middle size stands in until it's here.
  let shown = $state<number | null>(null);
  $effect(() => {
    if (size !== "full" || p.missing) return;
    const big = new Image();
    big.src = photo(p.id, "full");
    const id = p.id;
    let current = true;
    big.decode().then(() => current && (shown = id), () => {});
    return () => void (current = false);
  });
  const now = $derived(size === "full" && shown !== p.id ? "m" : size);
  const c = $derived(p.crop ?? { x: 0, y: 0, w: 1, h: 1 });
</script>

{#if p.missing}
  <span class="missing">Not in your photo folder now</span>
{:else}
  <img
    src={photo(p.id, now)}
    {alt}
    draggable="false"
    loading="lazy"
    style:width="{100 / c.w}%"
    style:height="{100 / c.h}%"
    style:left="{(-100 * c.x) / c.w}%"
    style:top="{(-100 * c.y) / c.h}%"
  />
{/if}

<style>
  img {
    position: absolute;
    max-width: none;
    object-fit: cover;
    user-select: none;
  }
  .missing {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    padding: 0.5rem;
    color: var(--quiet);
    font-size: 0.875rem;
    text-align: center;
  }
</style>
