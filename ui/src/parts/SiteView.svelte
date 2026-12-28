<script lang="ts">
  // A finished site. A newer one is loaded behind the one on show and takes its place without a jump.
  import { untrack } from "svelte";
  import { drawn, EDITING, picked, settle, type Picked } from "../lib/site";
  import Icon from "./Icon.svelte";

  interface Props {
    src: string;
    title: string;
    full: boolean;
    /** The photo open at the side. */
    selected?: number | null;
    /** Clicking the site chooses what to change. Without it, the site is only looked at. */
    pick?: (what: Picked) => void;
    key?: (e: KeyboardEvent) => void;
    /** Files are being dragged over the site. */
    files?: () => void;
    /** It isn't there, or was made before its photos could be clicked. */
    lost?: (how: "gone" | "old") => void;
    /** The site at this address has loaded all it needs and is on show. */
    arrived?: (src: string) => void;
  }
  let { src, title, full = $bindable(), selected = null, pick, key, files, lost, arrived }: Props = $props();

  let box: HTMLElement;
  let frames = $state<{ src: string; ready: boolean }[]>([]);
  let shown = $state.raw<HTMLIFrameElement | null>(null);

  $effect(() => {
    const next = src;
    untrack(() => {
      if (frames.at(-1)?.src !== next) frames = [...frames.filter((f) => f.ready).slice(-1), { src: next, ready: false }];
    });
  });

  async function loaded(node: HTMLIFrameElement, own: string) {
    const [site, doc] = [node.contentWindow!, node.contentDocument!];
    const isOwn = doc.URL.endsWith(own);
    if (isOwn && !doc.querySelector("main")) return lost?.("gone");
    prepare(site, doc);
    if (isOwn && doc.querySelector("a.ph:not([data-photo])")) lost?.("old");
    const last = shown;
    if (last === node) return;
    if (last) {
      settle(site, last.contentWindow!);
      await drawn(site);
      // Overtaken by a newer one meanwhile.
      if (frames.at(-1)?.src !== own) return;
      settle(site, last.contentWindow!);
    }
    frames = [{ src: own, ready: true }];
    shown = node;
    arrived?.(own);
  }

  function prepare(site: Window, doc: Document) {
    if (pick) {
      const style = doc.createElement("style");
      style.textContent = EDITING;
      doc.head.append(style);
      doc.documentElement.classList.toggle("wl-edit", !full);
    }
    // Before the site's own answer to a click, which is to show the photo large.
    doc.addEventListener(
      "click",
      (e) => {
        const what = pick && !full && picked(e.target as Element);
        if (!what) return;
        e.preventDefault();
        e.stopPropagation();
        pick(what);
      },
      true,
    );
    site.addEventListener(
      "keydown",
      (e) => {
        if (doc.querySelector("dialog[open]")) return;
        if (e.key === "Escape" && full) leave();
        else if (!full) key?.(e);
      },
      true,
    );
    // A file dropped here would open in place of the site.
    for (const type of ["dragenter", "dragover", "drop"] as const)
      doc.addEventListener(type, (e) => {
        if (!e.dataTransfer?.types.includes("Files")) return;
        e.preventDefault();
        if (type !== "drop" && !full) files?.();
      });
  }

  $effect(() => {
    const doc = shown?.contentDocument;
    if (!doc || !pick) return;
    doc.documentElement.classList.toggle("wl-edit", !full);
    for (const on of doc.querySelectorAll(".wl-on")) on.classList.remove("wl-on");
    const link = selected === null ? null : doc.querySelector(`a.ph[data-photo="${selected}"]`);
    link?.classList.add("wl-on");
  });

  /** Bring a photo chosen at the side into view. */
  export function reveal(id: number) {
    const site = shown?.contentWindow;
    const link = site?.document.querySelector(`a.ph[data-photo="${id}"]`);
    if (!site || !link) return;
    const at = link.getBoundingClientRect();
    if (at.top < 0 || at.bottom > site.innerHeight || at.left < 0 || at.right > site.innerWidth)
      link.scrollIntoView({ block: "center", inline: "center" });
  }

  export function enter() {
    full = true;
    // The whole screen where the browser allows it, or else the whole window.
    box.requestFullscreen?.().catch(() => {});
    shown?.focus();
  }
  function leave() {
    if (!full) return;
    full = false;
    shown?.contentDocument?.querySelector<HTMLDialogElement>("dialog[open]")?.close();
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && leave()} />
<svelte:document onfullscreenchange={() => document.fullscreenElement || leave()} />

<div class={["site", { full }]} bind:this={box}>
  {#each frames as frame (frame.src)}
    {const behind = $derived(frames.length > 1 && !frame.ready)}
    <iframe src={frame.src} title={behind ? "" : title} class={{ behind }} inert={behind} onload={(e) => loaded(e.currentTarget as HTMLIFrameElement, frame.src)}></iframe>
  {/each}
  {#if full}
    <button class="round leave" aria-label="Close full screen" title="Close full screen" onclick={leave}><Icon name="shrink" /></button>
  {/if}
</div>

<style>
  .site {
    position: absolute;
    inset: 0;
    background: #fff;
  }
  .site.full {
    position: fixed;
    z-index: 40;
  }
  iframe {
    position: absolute;
    z-index: 1;
    inset: 0;
    width: 100%;
    height: 100%;
    border: 0;
    background: #fff;
  }
  .behind {
    z-index: 0;
  }
  .leave {
    position: absolute;
    z-index: 2;
    right: 1rem;
    bottom: 1rem;
    background: rgb(13 20 19 / 0.7);
    color: #fff;
  }
  .leave:hover:not(:disabled) {
    background: #0d1413;
  }
</style>
