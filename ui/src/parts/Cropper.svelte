<script lang="ts">
  import type { Crop, TripPhoto } from "../lib/api";
  import { photo } from "../lib/app.svelte";
  import { drag, shape } from "../lib/order";
  import Dialog from "./Dialog.svelte";
  let { p, done, close }: { p: TripPhoto; done: (crop: Crop | null) => void; close: () => void } = $props();

  const whole = { x: 0, y: 0, w: 1, h: 1 };
  // svelte-ignore state_referenced_locally
  let crop = $state<Crop>({ ...(p.crop ?? whole) });
  let box: HTMLElement;
  const shapes: [string, number][] = [["Square", 1], ["3:2", 1.5], ["2:3", 2 / 3], ["16:9", 16 / 9]];
  const names: Record<string, string> = { nw: "Top left corner", ne: "Top right corner", sw: "Bottom left corner", se: "Bottom right corner" };

  function grab(e: PointerEvent, part: string) {
    e.preventDefault();
    e.stopPropagation();
    const start = { ...crop };
    const size = box.getBoundingClientRect();
    const go = (m: PointerEvent) =>
      (crop = drag(start, part, (m.clientX - e.clientX) / size.width, (m.clientY - e.clientY) / size.height));
    const up = () => {
      removeEventListener("pointermove", go);
      removeEventListener("pointerup", up);
      removeEventListener("pointercancel", up);
    };
    addEventListener("pointermove", go);
    addEventListener("pointerup", up);
    addEventListener("pointercancel", up);
  }
  function key(e: KeyboardEvent, part: string) {
    const by = { ArrowLeft: [-0.01, 0], ArrowRight: [0.01, 0], ArrowUp: [0, -0.01], ArrowDown: [0, 0.01] }[e.key];
    if (!by) return;
    e.preventDefault();
    e.stopPropagation();
    crop = drag(crop, part, by[0]!, by[1]!);
  }
  const uncut = $derived(crop.w > 0.995 && crop.h > 0.995);
</script>

<Dialog title="Crop" {close} wide>
  <div class="stage">
    <div class="photo" bind:this={box} style:aspect-ratio="{p.w} / {p.h}" style:--r={p.w / p.h}>
      <img src={photo(p.id, "m")} alt="" draggable="false" />
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <div
        class="frame"
        role="group"
        aria-label="The part to keep. Arrow keys move it."
        tabindex="0"
        style:left="{crop.x * 100}%"
        style:top="{crop.y * 100}%"
        style:width="{crop.w * 100}%"
        style:height="{crop.h * 100}%"
        onpointerdown={(e) => grab(e, "all")}
        onkeydown={(e) => key(e, "all")}
      >
        {#each Object.entries(names) as [part, name] (part)}
          <button class={["corner", part]} aria-label={name} onpointerdown={(e) => grab(e, part)} onkeydown={(e) => key(e, part)}></button>
        {/each}
      </div>
    </div>
  </div>
  <p class="quiet note">Only the trip shows it cut. Your photo stays whole.</p>
  {#snippet foot()}
    <div class="shapes">
      {#each shapes as [name, ratio] (name)}
        <button class="button bare" onclick={() => (crop = shape(crop, p.w / p.h, ratio))}>{name}</button>
      {/each}
      <button class="button bare" disabled={uncut} onclick={() => (crop = { ...whole })}>Whole photo</button>
    </div>
    <button class="button" onclick={close}>Cancel</button>
    <button class="button main" onclick={() => done(uncut ? null : $state.snapshot(crop))}>Crop</button>
  {/snippet}
</Dialog>

<style>
  .stage {
    display: grid;
    place-items: center;
    padding: 0.75rem;
  }
  .photo {
    position: relative;
    width: min(100%, calc(62dvh * var(--r)));
    overflow: hidden;
    border-radius: 4px;
    touch-action: none;
  }
  img {
    width: 100%;
    height: 100%;
    user-select: none;
  }
  .frame {
    position: absolute;
    border: 2px solid #fff;
    box-shadow: inset 0 0 0 1px rgb(0 0 0 / 0.35), 0 0 0 200vmax rgb(0 0 0 / 0.55);
    cursor: move;
  }
  .corner {
    position: absolute;
    width: 2.75rem;
    height: 2.75rem;
    padding: 0;
    border: 0 solid #fff;
    border-radius: 0;
    background: none;
    filter: drop-shadow(0 0 2px rgb(0 0 0 / 0.85));
  }
  .nw { top: 0; left: 0; border-width: 4px 0 0 4px; cursor: nwse-resize; }
  .ne { top: 0; right: 0; border-width: 4px 4px 0 0; cursor: nesw-resize; }
  .sw { bottom: 0; left: 0; border-width: 0 0 4px 4px; cursor: nesw-resize; }
  .se { right: 0; bottom: 0; border-width: 0 4px 4px 0; cursor: nwse-resize; }
  .note {
    text-align: center;
  }
  .shapes {
    display: flex;
    flex: 1;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem;
  }
  @media (max-width: 34rem) {
    .shapes {
      flex-basis: 100%;
    }
  }
</style>
