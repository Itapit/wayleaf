<script lang="ts">
  // The way around the app: down the side, or along the bottom on a phone.
  import type { Snippet } from "svelte";
  import { app, link } from "../lib/app.svelte";
  import Icon from "./Icon.svelte";
  import MakingLine from "./MakingLine.svelte";

  /** `narrow` leaves more room for the page: icons only. */
  let { narrow = false, children }: { narrow?: boolean; children: Snippet } = $props();

  const places = [
    { name: "Photos", href: "/", icon: "photo", of: /^\/$/ },
    // On a phone there is no room: it is the first of the albums there.
    { name: "Favourites", href: "/favourites", icon: "heart", of: /^\/favourites$/ },
    { name: "Albums", href: "/albums", icon: "album", of: /^\/albums/ },
    { name: "Trips", href: "/trips", icon: "route", of: /^\/(trips.*|trip\/.*|preview.*)$/ },
    { name: "People", href: "/people", icon: "people", of: /^\/people/ },
    { name: "Settings", href: "/settings", icon: "gear", of: /^\/(settings|photos|folder)$/ },
  ] as const;

  /** Already there: back to the top. Asked before the link itself goes. */
  const again = (href: string) => app.path === href && scrollTo({ top: 0 });
</script>

<div class={["frame", { narrow }]}>
  <nav aria-label="Wayleaf">
    <span class="brand"><img src="/leaf.svg" alt="" width="30" height="30" /><span>Wayleaf</span></span>
    {#each places.filter((p) => !app.view || p.name !== "Settings") as { name, href, icon, of } (name)}
      <a {href} title={narrow ? name : undefined} aria-current={of.test(app.path) ? "page" : undefined} onclickcapture={() => again(href)} class={{ roomy: name === "Favourites", holds: name === "Albums" && app.path === "/favourites" }} {@attach link}>
        <span class="icon"><Icon name={icon} /></span><span class="name">{name}</span>
      </a>
    {/each}
  </nav>
  <div class="content">{@render children()}</div>
  <MakingLine />
</div>

<style>
  .frame {
    --side: 13rem;
    display: grid;
    grid-template-columns: var(--side) minmax(0, 1fr);
    padding-bottom: var(--making, 0px);
  }
  :global(:root) {
    --foot: calc(var(--nav, 0px) + var(--making, 0px));
  }
  nav {
    position: sticky;
    z-index: 25;
    top: 0;
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    align-self: start;
    height: 100dvh;
    padding: 0.9rem 0.75rem;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    margin-bottom: 1.1rem;
    padding-inline: 0.65rem;
    font-size: 1.25rem;
    font-weight: 500;
  }
  a {
    display: flex;
    align-items: center;
    gap: 0.9rem;
    min-height: 2.9rem;
    padding-inline: 0.9rem;
    border-radius: 999px;
    text-decoration: none;
  }
  a:hover {
    background: var(--panel);
  }
  a[aria-current] {
    background: var(--leaf-soft);
    color: var(--leaf-strong);
    font-weight: 500;
  }
  .icon {
    display: grid;
    place-items: center;
  }
  .content {
    min-width: 0;
  }
  .narrow {
    --side: 4.5rem;
  }
  .narrow .brand span,
  .narrow .name {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  .narrow .brand {
    padding-inline: 0.55rem;
  }
  .narrow a {
    justify-content: center;
    padding-inline: 0;
  }
  @media (max-width: 62rem) {
    .frame:not(.narrow) {
      --side: 5.75rem;
    }
    .frame:not(.narrow) .brand {
      justify-content: center;
      padding: 0;
    }
    .frame:not(.narrow) .brand span {
      display: none;
    }
    .frame:not(.narrow) a {
      flex-direction: column;
      justify-content: center;
      gap: 0.15rem;
      padding: 0.5rem 0;
      border-radius: 16px;
      font-size: 0.85rem;
    }
  }
  /* A phone: along the bottom, in reach of the thumb. */
  @media (max-width: 40rem) {
    :global(:root) {
      --nav: calc(3.9rem + env(safe-area-inset-bottom, 0px));
    }
    .frame {
      display: block;
      padding-bottom: var(--foot);
    }
    nav {
      position: fixed;
      inset: auto 0 0;
      flex-direction: row;
      height: var(--nav);
      gap: 0;
      padding: 0 0.25rem env(safe-area-inset-bottom, 0px);
      border-top: 1px solid var(--line);
      background: var(--page);
    }
    .brand {
      display: none;
    }
    .frame a,
    .frame:not(.narrow) a {
      flex: 1;
      flex-direction: column;
      justify-content: center;
      gap: 0.1rem;
      padding: 0;
      background: none;
      font-size: 0.8125rem;
    }
    .frame a.roomy {
      display: none;
    }
    .narrow .name {
      position: static;
      width: auto;
      height: auto;
      clip-path: none;
    }
    .icon {
      padding: 0.1rem 1.1rem;
      border-radius: 999px;
    }
    a.holds .icon,
    a[aria-current] .icon {
      background: var(--leaf-soft);
    }
  }
</style>
