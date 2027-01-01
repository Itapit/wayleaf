<script module lang="ts">
  // Open beside the photo, as it was left. A phone starts without.
  let details = $state(innerWidth > 900);
</script>

<script lang="ts">
  import { ask, face, type About, type PhotoWhy } from "../lib/api";
  import { hearts, setHearts } from "../lib/albums.svelte";
  import { app, link, photo } from "../lib/app.svelte";
  import { clips, said } from "../lib/videos.svelte";
  import { clock, dates, megabytes, monthName, length, weekday } from "../lib/words";
  import Icon from "./Icon.svelte";
  import Player from "./Player.svelte";

  let { ids, at, move, close, add }: { ids: number[]; at: number; move: (at: number) => void; close: () => void; add: (id: number) => void } = $props();

  const id = $derived(ids[at]!);
  const isVideo = $derived(clips.has(id));
  const all = $derived(said(ids));
  let player = $state<Player>();
  let about = $state<About | null>(null);
  let sharp = $state<number | null>(null);
  let failed = $state<number | null>(null);
  let why = $state<{ id: number; data: PhotoWhy } | null>(null);
  let copied = $state(false);
  let showDetails = $state(false);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  const show = (node: HTMLDialogElement) => {
    node.showModal();
    // Not on the first button, or the space bar would close a video.
    node.focus();
    return () => node.close();
  };

  // Its albums can change while it is open.
  let changed = $state(0);
  $effect(() =>
    app.watch((e) => {
      if (e.type === "albums") changed++;
    }),
  );
  $effect(() => {
    void changed;
    let here = true;
    ask<About>(`photos/${id}/about`).then(
      (a) => here && (about = a),
      (e) => here && app.say((e as Error).message, true),
    );
    return () => (here = false);
  });

  $effect(() => {
    const wanted = id;
    const video = isVideo;
    let here = true;
    // The small one shows at once. The sharp one follows when nobody is
    // flicking past, and only once all of it is there.
    const wait = setTimeout(async () => {
      const image = new Image();
      try {
        if (video) throw new Error("It plays, and nothing is sharper");
        image.src = photo(wanted, "sharpest");
        await image.decode();
        if (here) {
          sharp = wanted;
          if (failed === wanted) failed = null;
        }
      } catch {
        // The small one stays.
      }
      for (const next of [ids[at + 1], ids[at - 1]]) if (here && next && !clips.has(next)) new Image().src = photo(next, "m");
    }, 200);
    return () => {
      here = false;
      clearTimeout(wait);
    };
  });

  $effect(() => {
    if (failed !== id) return;
    const wanted = id;
    let here = true;
    copied = false;
    showDetails = false;
    ask<PhotoWhy>(`photos/${wanted}/why`).then(
      (data) => {
        if (here) why = { id: wanted, data };
      },
      () => {},
    );
    return () => {
      here = false;
      if (copyTimer) {
        clearTimeout(copyTimer);
        copyTimer = null;
      }
    };
  });

  async function copyWhy() {
    if (why?.id !== id) return;
    let ok = false;
    try {
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(why.data.details);
        ok = true;
      }
    } catch {
      ok = false;
    }
    if (ok) {
      copied = true;
      if (copyTimer) clearTimeout(copyTimer);
      copyTimer = setTimeout(() => {
        copied = false;
      }, 3000);
    } else {
      showDetails = true;
    }
  }

  const it = $derived(about?.photo.id === id ? about : null);
  const size = (bytes: number) => (bytes < 1e5 ? `${Math.ceil(bytes / 1000)} KB` : megabytes(bytes));
  const step = (by: number) => ids[at + by] !== undefined && move(at + by);

  const loved = $derived(hearts.has(id));
  function key(e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === "ArrowRight") step(1);
    else if (e.key === "ArrowLeft") step(-1);
    else if (e.key === " " && isVideo && !(e.target as HTMLElement).closest("button, a, video")) player?.toggle();
    else if (e.key === "i") details = !details;
    else if (e.key === "f" && !app.view) void setHearts([id], !loved);
    else return;
    e.preventDefault();
  }

  let from: { x: number; y: number } | null = null;
  /** Along the bottom of a video a finger moves through it. */
  const press = (e: PointerEvent) => {
    const { bottom } = (e.currentTarget as HTMLElement).getBoundingClientRect();
    from = e.pointerType === "mouse" || (isVideo && e.clientY > bottom - 110) ? null : { x: e.clientX, y: e.clientY };
  };
  function lift(e: PointerEvent) {
    if (!from) return;
    const [x, y] = [e.clientX - from.x, e.clientY - from.y];
    from = null;
    if ((visualViewport?.scale ?? 1) > 1.05) return;
    if (Math.abs(x) > 50 && Math.abs(x) > Math.abs(y) * 1.5) step(x < 0 ? 1 : -1);
  }
</script>

<dialog tabindex="-1" {@attach show} aria-label="Photo" onkeydown={key} oncancel={(e) => { e.preventDefault(); close(); }}>
  <div class={["all", { details }]}>
    <div class="stage">
      <div class="bar">
        <button class="round" aria-label="Close" title="Close" onclick={close}><Icon name="left" /></button>
        <span class="space"></span>
        {#if !app.view}
          <button class={["round", { loved }]} aria-label="Favourite" title={loved ? "Not a favourite" : "Favourite"} aria-pressed={loved} onclick={() => setHearts([id], !loved)}><Icon name="heart" filled={loved} /></button>
          <button class="round" aria-label="Add to album" title="Add to album" onclick={() => add(id)}><Icon name="album" /></button>
        {/if}
        <button class="round" aria-label="Details" title="Details" aria-pressed={details} onclick={() => (details = !details)}><Icon name="info" /></button>
      </div>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="picture" onpointerdown={press} onpointerup={lift} onpointercancel={() => (from = null)}>
        {#if isVideo}
          {#key id}<Player bind:this={player} {id} />{/key}
        {:else if failed === id}
          <div class="broken">
            <p class="broken-title">This photo can't be shown.</p>
            {#if why?.id === id}
              <p class="broken-reason">{why.data.reason}</p>
              <div class="broken-actions">
                <button class="broken-btn" onclick={copyWhy}>
                  {#if copied}<Icon name="check" size={16} />Copied{:else}Copy details{/if}
                </button>
                <button class="broken-btn bare" onclick={() => (showDetails = !showDetails)}>
                  {showDetails ? "Hide details" : "Show details"}
                </button>
              </div>
              {#if showDetails}
                <pre class="broken-details" dir="ltr">{why.data.details}</pre>
              {/if}
            {/if}
          </div>
        {:else}
          {#key id}<img src={photo(id, sharp === id ? "sharpest" : "m")} alt="" draggable="false" onerror={() => (failed = id)} />{/key}
        {/if}
      </div>
      {#if at > 0}<button class="round side back" aria-label="Newer photo" onclick={() => step(-1)}><Icon name="back" /></button>{/if}
      {#if at < ids.length - 1}<button class="round side next" aria-label="Older photo" onclick={() => step(1)}><Icon name="next" /></button>{/if}
    </div>
    {#if details}
      <aside aria-label="Details">
        <button class="round shut" aria-label="Close details" onclick={() => (details = false)}><Icon name="close" /></button>
        {#if it}
          {#if it.photo.taken}
            <h2>{dates(it.photo.taken, it.photo.taken)}</h2>
            <p class="quiet">{weekday(it.photo.taken).split(" ")[0]!.replace(",", "")}, {clock(it.photo.taken)}</p>
          {:else}
            <h2>No date</h2>
            {#if it.photo.folder_month}<p class="quiet">In a folder for {monthName(it.photo.folder_month)}</p>{/if}
          {/if}
          {#if it.photo.city || it.photo.country}
            <p class="line"><Icon name="pin" /><bdi>{[it.photo.city, it.photo.country].filter(Boolean).join(", ")}</bdi></p>
          {/if}
          {#if it.trips.length}
            <h3>Trips</h3>
            {#each it.trips as trip (trip.id)}
              <a class="line" href="/trip/{trip.id}" {@attach link}><Icon name="route" /><bdi>{trip.title}</bdi></a>
            {/each}
          {/if}
          {#if it.albums.length}
            <h3>Albums</h3>
            {#each it.albums as album (album.id)}
              <a class="line" href="/albums/{album.id}" {@attach link}><Icon name="album" /><bdi>{album.name}</bdi></a>
            {/each}
          {/if}
          {#if it.people.length}
            <h3>People</h3>
            <ul>
              {#each it.people as who (who.id)}
                <li>
                  <a href="/people/{who.id}" {@attach link}>
                    {#if who.face}<img src={face(who.face)} alt="" />{/if}
                    <span>{#if who.name}<bdi>{who.name}</bdi>{:else if who.you}You{:else if app.view}No name{:else}Add a name{/if}</span>
                  </a>
                </li>
              {/each}
            </ul>
          {/if}
          <h3>File</h3>
          <p class="file"><bdi>{it.photo.path.split("/").at(-1)}</bdi></p>
          <p class="quiet">{[it.video?.seconds ? length(it.video.seconds) : "", it.photo.w && it.photo.h ? `${it.photo.w} × ${it.photo.h}` : "", size(it.bytes)].filter(Boolean).join(", ")}</p>
          {#if it.photo.path.includes("/")}<p class="quiet file"><bdi>{it.photo.path.split("/").slice(0, -1).join("/")}</bdi></p>{/if}
          {#if it.camera}<p class="quiet">{it.camera}</p>{/if}
        {/if}
      </aside>
    {/if}
  </div>
  <p class="hidden" aria-live="polite">{it ? `${it.photo.taken ? dates(it.photo.taken, it.photo.taken) : "No date"}. ${isVideo ? "Video" : "Photo"} ${at + 1} of ${all}.` : ""}</p>
</dialog>

<style>
  dialog {
    width: 100vw;
    max-width: none;
    height: 100dvh;
    max-height: none;
    padding: 0;
    overflow: hidden;
    border: 0;
    background: #0d1210;
    color: #fff;
    outline: 0;
  }
  dialog::backdrop {
    background: #0d1210;
  }
  .all {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    height: 100%;
  }
  .all.details {
    grid-template-columns: minmax(0, 1fr) 21rem;
  }
  .stage {
    position: relative;
    min-height: 0;
  }
  .bar {
    position: absolute;
    z-index: 2;
    inset: 0 0 auto;
    display: flex;
    gap: 0.4rem;
    padding: 0.6rem;
    pointer-events: none;
  }
  .space {
    flex: 1;
  }
  .stage .round {
    background: rgb(13 18 16 / 0.55);
    pointer-events: auto;
  }
  .stage .round:hover,
  .stage .round[aria-pressed="true"] {
    background: rgb(80 95 88 / 0.75);
  }
  .stage .round.loved:not(:hover) {
    background: rgb(13 18 16 / 0.55);
  }
  .round.loved {
    color: #ff8f86;
  }
  .picture {
    display: grid;
    place-items: center;
    height: 100%;
    touch-action: pan-y pinch-zoom;
  }
  .broken {
    display: grid;
    justify-items: center;
    gap: 0.75rem;
    max-width: min(30rem, 100%);
    max-height: 100%;
    padding: 4rem 1.25rem 1.5rem;
    overflow: auto;
    text-align: center;
  }
  .broken-title {
    margin: 0;
    font-size: 1.05rem;
    font-weight: 500;
  }
  .broken-reason {
    margin: 0;
    color: rgb(255 255 255 / 0.78);
    font-size: 0.92rem;
    overflow-wrap: anywhere;
  }
  .broken-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 0.5rem;
    margin-top: 0.2rem;
  }
  .broken-btn {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    min-height: 2.3rem;
    padding: 0 0.9rem;
    border: 1px solid rgb(255 255 255 / 0.28);
    border-radius: 999px;
    background: rgb(255 255 255 / 0.12);
    color: #fff;
    font: inherit;
    font-size: 0.9rem;
    cursor: pointer;
  }
  .broken-btn:hover {
    background: rgb(255 255 255 / 0.2);
  }
  .broken-btn.bare {
    border-color: transparent;
    background: none;
    color: rgb(255 255 255 / 0.8);
  }
  .broken-btn.bare:hover {
    color: #fff;
    background: rgb(255 255 255 / 0.1);
  }
  .broken-details {
    width: 100%;
    margin: 0.2rem 0 0;
    padding: 0.75rem 0.9rem;
    overflow: auto;
    border: 1px solid rgb(255 255 255 / 0.16);
    border-radius: 10px;
    background: rgb(255 255 255 / 0.06);
    color: rgb(255 255 255 / 0.9);
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: 0.8rem;
    line-height: 1.45;
    text-align: left;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .picture img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .side {
    position: absolute;
    top: calc(50% - 1.5rem);
    width: 3rem;
    height: 3rem;
  }
  .back {
    left: 0.75rem;
  }
  .next {
    right: 0.75rem;
  }
  aside {
    position: relative;
    overflow: auto;
    padding: 1.1rem 1.4rem 2rem;
    background: var(--page);
    color: var(--ink);
  }
  .shut {
    position: absolute;
    top: 0.6rem;
    right: 0.6rem;
  }
  h2 {
    padding-right: 2.5rem;
    font-size: 1.25rem;
  }
  h3 {
    margin: 1.5rem 0 0.4rem;
    color: var(--quiet);
    font-size: 0.9rem;
    font-weight: 400;
  }
  .line {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    margin-top: 0.8rem;
  }
  h3 + .line,
  .line + .line {
    margin-top: 0;
    min-height: 2.6rem;
  }
  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 0.75rem;
  }
  li a {
    display: grid;
    justify-items: center;
    gap: 0.25rem;
    width: 5rem;
    font-size: 0.9rem;
    text-align: center;
    text-decoration: none;
    overflow-wrap: anywhere;
  }
  li img {
    width: 4rem;
    height: 4rem;
    border-radius: 50%;
    object-fit: cover;
  }
  .file {
    overflow-wrap: anywhere;
  }
  @media (max-width: 56rem) {
    .all.details {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: minmax(0, 1fr) minmax(0, 46dvh);
    }
    aside {
      border-radius: 20px 20px 0 0;
    }
  }
  /* A finger swipes. */
  @media (hover: none) {
    .side {
      display: none;
    }
  }
</style>
