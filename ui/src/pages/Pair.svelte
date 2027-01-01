<script lang="ts">
  // The first page on another device: it types the code that the main computer shows.
  import { ask } from "../lib/api";

  let code = $state("");
  let wrong = $state("");
  let busy = $state(false);

  async function pair(e: Event) {
    e.preventDefault();
    if (busy || !code.trim()) return;
    busy = true;
    try {
      await ask("pair", { code });
      location.reload();
    } catch (e) {
      wrong = (e as Error).message;
      code = "";
      busy = false;
    }
  }
</script>

<svelte:head><title>Wayleaf</title></svelte:head>
<main>
  <img src="/leaf.svg" alt="" width="52" height="52" />
  <h1>Look at the photos here</h1>
  <p class="quiet">On the main computer, open Settings in Wayleaf and press Add a device. Then type the code it shows.</p>
  <form onsubmit={pair}>
    <!-- svelte-ignore a11y_autofocus -->
    <input class="field" aria-label="Code" inputmode="numeric" autocomplete="one-time-code" maxlength="7" autofocus placeholder="000 000" bind:value={code} />
    {#if wrong}<p class="wrong" role="alert">{wrong}</p>{/if}
    <button class="button main" disabled={busy || code.replace(/\D/g, "").length !== 6}>Open Wayleaf</button>
  </form>
</main>

<style>
  main {
    display: grid;
    justify-items: center;
    gap: 1rem;
    max-width: 25rem;
    margin: 0 auto;
    padding: 16dvh 1.5rem 2rem;
    text-align: center;
  }
  h1 {
    font-size: 1.5rem;
  }
  form {
    display: grid;
    gap: 0.9rem;
    width: 100%;
    max-width: 17rem;
    margin-top: 0.75rem;
  }
  input {
    font-size: 1.75rem;
    letter-spacing: 0.12em;
    text-align: center;
  }
  .button {
    justify-content: center;
  }
  .wrong {
    color: var(--bad);
  }
</style>
