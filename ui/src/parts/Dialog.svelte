<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  let { title, close, wide = false, children, foot }: { title: string; close: () => void; wide?: boolean; children: Snippet; foot?: Snippet } = $props();

  const show = (node: HTMLDialogElement) => {
    node.showModal();
    return () => node.close();
  };
</script>

<dialog
  class={{ wide }}
  {@attach show}
  aria-label={title}
  oncancel={(e) => { e.preventDefault(); close(); }}
  onpointerdown={(e) => e.target === e.currentTarget && close()}
>
  <div class="box">
    <header>
      <h2>{title}</h2>
      <button class="round" aria-label="Close" onclick={close}><Icon name="close" /></button>
    </header>
    <div class="body">{@render children()}</div>
    {#if foot}<footer>{@render foot()}</footer>{/if}
  </div>
</dialog>

<style>
  dialog {
    width: min(34rem, calc(100vw - 1.5rem));
    max-width: none;
    max-height: calc(100dvh - 2rem);
    padding: 0;
    overflow: hidden;
    border: 0;
    border-radius: 20px;
    background: var(--page);
    color: var(--ink);
    box-shadow: var(--shade);
  }
  dialog.wide {
    width: min(76rem, calc(100vw - 1.5rem));
  }
  dialog::backdrop {
    background: rgb(10 20 15 / 0.55);
  }
  .box {
    display: flex;
    flex-direction: column;
    max-height: calc(100dvh - 2rem);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 1rem 1rem 0.5rem 1.5rem;
  }
  h2 {
    font-size: 1.3rem;
  }
  .body {
    flex: 1;
    overflow: auto;
    padding: 0.5rem 1.5rem 1.5rem;
  }
  footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 0.5rem;
    padding: 0.9rem 1.5rem;
    border-top: 1px solid var(--line);
  }
</style>
