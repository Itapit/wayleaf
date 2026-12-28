<script lang="ts">
  // Two people were given one name: are they one person?
  import { ask, face, type Merged, type Person } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import Dialog from "./Dialog.svelte";
  let { a, b, done }: { a: Person; b: Person; done: (merged: Merged | null) => void } = $props();
  let working = $state(false);

  async function same() {
    working = true;
    const merged = await app.attempt(() => ask<Merged>(`people/${a.id}/same`, { with: b.id }));
    working = false;
    if (merged) done(merged);
  }
  async function different() {
    await app.attempt(() => ask(`people/${a.id}/different`, { with: b.id }));
    done(null);
  }
</script>

<Dialog title="Is this the same person?" close={() => done(null)}>
  <p>There is someone else called <bdi>{b.name}</bdi> in your photos.</p>
  <div class="two">
    {#each [a, b] as p (p.id)}
      {#if p.face}<img src={face(p.face)} alt="" />{/if}
    {/each}
  </div>
  {#snippet foot()}
    <button class="button" onclick={different}>Two different people</button>
    <button class="button main" disabled={working} onclick={same}>Yes, the same</button>
  {/snippet}
</Dialog>

<style>
  .two {
    display: flex;
    justify-content: center;
    gap: 1.25rem;
    margin-top: 1.25rem;
  }
  img {
    width: min(9rem, 40%);
    aspect-ratio: 1;
    border-radius: 50%;
    object-fit: cover;
  }
</style>
