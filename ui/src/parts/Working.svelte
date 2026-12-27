<script lang="ts">
  import { ask, type Job } from "../lib/api";
  import { app } from "../lib/app.svelte";
  let { job }: { job: Job } = $props();
  const share = $derived(job.total ? Math.min(1, job.done / job.total) : null);
</script>

<div class="working" role="status">
  <div class="words">
    <span>{job.step || "Starting"}</span>
    {#if job.total}<span class="quiet">{job.done.toLocaleString("en-GB")} of {job.total.toLocaleString("en-GB")}</span>{/if}
    <button class="button bare" onclick={() => app.attempt(() => ask(`jobs/${job.id}/stop`, {}))}>Stop</button>
  </div>
  <div class={["track", { unknown: share === null }]}>
    <div style:transform={share === null ? undefined : `scaleX(${share})`}></div>
  </div>
</div>

<style>
  .words {
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }
  .words span:first-child {
    flex: 1;
  }
  .words .button {
    min-height: 2.2rem;
    padding: 0.2rem 0.7rem;
  }
  .track {
    height: 4px;
    margin-top: 0.4rem;
    overflow: hidden;
    border-radius: 2px;
    background: var(--line);
  }
  .track div {
    height: 100%;
    background: var(--leaf);
    transform-origin: 0 50%;
    transition: transform 0.3s;
  }
  .unknown div {
    width: 30%;
    animation: slide 1.6s ease-in-out infinite alternate;
  }
  @keyframes slide {
    to {
      transform: translateX(233%);
    }
  }
</style>
