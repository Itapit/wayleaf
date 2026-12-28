<script lang="ts">
  // Every month as one photo, a year at a time.
  import { photo } from "../lib/app.svelte";
  import type { Group } from "../lib/rows";
  import { count, monthName } from "../lib/words";

  let { months, ids, open }: { months: Group[]; ids: number[]; open: (month: Group) => void } = $props();

  const years = $derived.by(() => {
    const out = new Map<string, Group[]>();
    for (const m of months) {
      const year = /^\d/.test(m.key) ? m.key.slice(0, 4) : "No date";
      out.set(year, [...(out.get(year) ?? []), m]);
    }
    return [...out];
  });
</script>

{#each years as [year, all] (year)}
  <section>
    <h2>{year}</h2>
    <ul>
      {#each all as m (m.key)}
        <li>
          <button aria-label="{m.label}, {count(m.to - m.from, 'photo')}" onclick={() => open(m)}>
            <img src={photo(ids[(m.from + m.to) >> 1]!)} alt="" loading="lazy" />
            <span><strong>{year === "No date" ? year : monthName(m.key).split(" ")[0]}</strong>{(m.to - m.from).toLocaleString("en-GB")}</span>
          </button>
        </li>
      {/each}
    </ul>
  </section>
{/each}

<style>
  section {
    margin-bottom: 2rem;
  }
  h2 {
    margin-bottom: 0.7rem;
    font-size: 1.35rem;
  }
  ul {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(11rem, 45%), 1fr));
    gap: 8px;
  }
  button {
    position: relative;
    display: block;
    width: 100%;
    padding: 0;
    overflow: hidden;
    border: 0;
    border-radius: 12px;
    background: var(--panel);
    color: #fff;
    aspect-ratio: 4 / 3;
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  span {
    position: absolute;
    inset: auto 0 0;
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 0.5rem;
    padding: 2rem 0.8rem 0.6rem;
    background: linear-gradient(transparent, rgb(0 0 0 / 0.68));
    font-size: 0.875rem;
  }
  strong {
    font-size: 1.05rem;
    font-weight: 500;
  }
</style>
