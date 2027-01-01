<script lang="ts">
  // In Settings: letting other devices at home look at the photos.
  import { ask, type Sharing } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { dates } from "../lib/words";

  let s = $state<Sharing | null>(null);
  let busy = $state(false);
  async function get(path = "devices", body?: unknown, method?: string) {
    const now = await app.attempt(() => ask<Sharing>(path, body, method));
    if (now) s = now;
  }
  void get();
  $effect(() =>
    app.watch((e) => {
      if (e.type === "devices") void get();
    }),
  );

  async function turn(box: HTMLInputElement) {
    busy = true;
    await get("devices", { on: box.checked }, "PUT");
    // As it is, also when that didn't work.
    box.checked = !!s?.on;
    busy = false;
  }
</script>

{#if s}
  <section class="devices">
    <h2>On your other devices</h2>
    <label class="switch">
      <span>
        Look at your photos on phones and computers at home
        <small class="quiet">They can't change anything.</small>
      </span>
      <input type="checkbox" role="switch" checked={s.on} disabled={busy} onchange={(e) => turn(e.currentTarget)} />
    </label>

    {#if s.on}
      {#if s.addresses.length}
        <p class="label">Open this on the other device, on the same Wi-Fi</p>
        <p class="address" dir="ltr">{s.addresses[0]}</p>
        {#if s.addresses.length > 1}<p class="quiet small">If that doesn't open, try {s.addresses.slice(1).join(" or ")}</p>{/if}
      {:else}
        <p class="more">This computer isn't on a home network now.</p>
      {/if}

      {#if s.code}
        <div class="code">
          <p>Type this code on it</p>
          <strong dir="ltr">{s.code.slice(0, 3)} {s.code.slice(3)}</strong>
          <p class="quiet small">For one device, in the next 10 minutes.</p>
          <button class="button bare" onclick={() => get("devices/code", undefined, "DELETE")}>Cancel</button>
        </div>
      {:else}
        <button class="button" onclick={() => get("devices/code", {})}>Add a device</button>
      {/if}
    {/if}

    {#if s.devices.length}
      <ul>
        {#each s.devices as d (d.id)}
          <li>
            <span>{d.name}<small class="quiet">Added {dates(d.added, d.added)}</small></span>
            <button class="button bare" aria-label="Remove {d.name}" onclick={() => get(`devices/${d.id}`, undefined, "DELETE")}>Remove</button>
          </li>
        {/each}
      </ul>
    {/if}
    {#if s.on}
      <p class="quiet small">Wayleaf stays open while this is on, and the computer has to be awake. If Windows asks, allow Wayleaf on private networks.</p>
    {/if}
  </section>
{/if}

<style>
  section {
    display: grid;
    justify-items: start;
    align-self: start;
    gap: 0.5rem;
    padding: 1.4rem 1.5rem 1.6rem;
    border: 1px solid var(--line);
    border-radius: 16px;
  }
  @media (min-width: 72rem) {
    section {
      grid-column: 2;
    }
  }
  h2 {
    font-size: 1.3rem;
  }
  small {
    display: block;
  }
  .small,
  small {
    font-size: 0.9rem;
  }
  .switch {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    width: 100%;
    min-height: 3rem;
  }
  .switch input {
    position: relative;
    flex: none;
    width: 3.1rem;
    height: 1.8rem;
    margin: 0;
    border-radius: 999px;
    background: var(--quiet);
    appearance: none;
    transition: background 0.15s;
  }
  .switch input::before {
    content: "";
    position: absolute;
    inset: 0.2rem auto auto 0.2rem;
    width: 1.4rem;
    height: 1.4rem;
    border-radius: 50%;
    background: #fff;
    transition: transform 0.15s;
  }
  .switch input:checked {
    background: var(--leaf);
  }
  .switch input:checked::before {
    transform: translateX(1.3rem);
  }
  .label,
  .more {
    margin-top: 0.5rem;
  }
  .address {
    font-size: 1.25rem;
    font-weight: 500;
    overflow-wrap: anywhere;
    user-select: all;
  }
  .button {
    margin-top: 0.35rem;
  }
  .code {
    display: grid;
    justify-items: center;
    width: 100%;
    margin-top: 0.5rem;
    padding: 1.1rem 1rem 0.7rem;
    border-radius: 14px;
    background: var(--leaf-soft);
    text-align: center;
  }
  .code strong {
    font-size: 2.5rem;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.06em;
  }
  ul {
    width: 100%;
    margin-top: 0.5rem;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.5rem 0;
    border-top: 1px solid var(--line);
  }
  li .button {
    margin: 0;
  }
</style>
