<script lang="ts">
  // A photo as the trip shows it: with its crop, filling its box.
  import { photo, type TripPhoto } from "../lib/api";
  let { p, size = "s", alt = "" }: { p: TripPhoto; size?: "s" | "m"; alt?: string } = $props();
  const c = $derived(p.crop ?? { x: 0, y: 0, w: 1, h: 1 });
</script>

{#if p.missing}
  <span class="missing">Not in your photo folder now</span>
{:else}
  <img
    src={photo(p.id, size)}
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
