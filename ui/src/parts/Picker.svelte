<script lang="ts">
  // Choose photos already in Wayleaf: for one day of the trip, or from anywhere
  // in the library (by month or from the "No date" list).
  import { ask, type Photo, type PhotoMonths, type PhotoPage, type Trip } from "../lib/api";
  import { added, type Editing } from "../lib/editing.svelte";
  import { app, photo } from "../lib/app.svelte";
  import { meet } from "../lib/videos.svelte";
  import { amount, clock, likelyDay, weekday } from "../lib/words";
  import Clip from "./Clip.svelte";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";

  const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
  const PAGE = 120;

  let { editing, day, close }: { editing: Editing; day: number | null; close: () => void } = $props();

  // svelte-ignore state_referenced_locally
  const dayDate = day !== null ? editing.trip.days[day]!.date : null;
  // svelte-ignore state_referenced_locally
  let tab = $state<"day" | "library" | "undated">(day !== null ? "day" : "library");

  let dayPhotos = $state<Photo[] | null>(null);
  let buckets = $state<PhotoMonths | null>(null);
  let activeMonth = $state<string>("");
  let pagePhotos = $state<Photo[]>([]);
  let pageTotal = $state(0);
  let loading = $state(false);

  // For trip-level picking (`day === null`), keep a pending selection so we can
  // expand trip days and ask for a day if any selected photo has no date.
  let picked = $state<Map<number, Photo>>(new Map());
  let undatedDay = $state<string>(
    // svelte-ignore state_referenced_locally
    editing.trip.days[0]?.date ?? new Date().toISOString().slice(0, 10),
  );
  /** The person chose the day, so it isn't suggested any more. */
  let dayChosen = false;
  let saving = $state(false);

  const used = $derived(editing.used);
  const pickedList = $derived([...picked.values()]);
  const videos = (all: Photo[]) => all.filter((p) => p.video !== undefined).length;
  const counted = (all: Photo[]) => amount(all.length - videos(all), videos(all));
  const pickedUndated = $derived(pickedList.filter((p) => !p.taken).length);

  $effect(() => {
    if (dayDate !== null) {
      void app.attempt(async () => {
        const all = await ask<Photo[]>(`trips/${editing.trip.id}/photos`);
        dayPhotos = all.filter((p) => p.taken?.startsWith(dayDate));
      });
    }
    void app.attempt(async () => {
      const m = await ask<PhotoMonths>("library/months");
      buckets = m;
      if (m.months.length) {
        const first = m.months[0]!;
        activeMonth = `${first.year}-${String(first.month).padStart(2, "0")}`;
        if (day === null) void loadMonth(first.year, first.month, true);
      } else if (day === null && m.undated > 0) {
        tab = "undated";
        void loadUndated(true);
      }
    });
  });

  async function loadMonth(year: number, month: number, reset: boolean) {
    loading = true;
    const offset = reset ? 0 : pagePhotos.length;
    const res = await app.attempt(() => ask<PhotoPage>(`library/photos?year=${year}&month=${month}&offset=${offset}&limit=${PAGE}`));
    loading = false;
    if (!res) return;
    pagePhotos = reset ? res.photos : [...pagePhotos, ...res.photos];
    pageTotal = res.total;
  }

  async function loadUndated(reset: boolean) {
    loading = true;
    const offset = reset ? 0 : pagePhotos.length;
    const res = await app.attempt(() => ask<PhotoPage>(`library/photos?undated=true&offset=${offset}&limit=${PAGE}`));
    loading = false;
    if (!res) return;
    pagePhotos = reset ? res.photos : [...pagePhotos, ...res.photos];
    pageTotal = res.total;
  }

  function switchTab(next: "day" | "library" | "undated") {
    tab = next;
    if (next === "undated") {
      void loadUndated(true);
    } else if (next === "library" && activeMonth) {
      const [y, m] = activeMonth.split("-").map(Number);
      if (y && m) void loadMonth(y, m, true);
    }
  }

  function selectMonth(value: string) {
    activeMonth = value;
    const [y, m] = value.split("-").map(Number);
    if (y && m) void loadMonth(y, m, true);
  }

  function toggleDayPhoto(p: Photo) {
    if (day === null) return;
    const days = editing.trip.days;
    if (used.has(p.id)) {
      for (const d of days) d.photos = d.photos.filter((x) => x.id !== p.id);
      if (editing.trip.cover === p.id) editing.trip.cover = null;
    } else {
      const list = days[day]!.photos;
      let at = list.findIndex((x) => (x.taken ?? "") > (p.taken ?? ""));
      if (at < 0) at = list.length;
      list.splice(at, 0, added(p));
    }
    editing.changed();
  }

  function toggleTripPhoto(p: Photo) {
    if (used.has(p.id)) return;
    const next = new Map(picked);
    if (next.has(p.id)) {
      next.delete(p.id);
    } else {
      next.set(p.id, p);
    }
    picked = next;
    // For the undated ones, suggest their folder's month, or else a day near the others.
    if (dayChosen) return;
    const undated = [...next.values()].filter((x) => !x.taken);
    const tripDays = editing.trip.days.map((d) => d.date);
    const earliest = [...next.values()]
      .map((x) => x.taken?.slice(0, 10))
      .filter((d): d is string => !!d)
      .sort()[0];
    undatedDay = likelyDay(undated.map((x) => x.folder_month), tripDays) ?? tripDays[0] ?? earliest ?? undatedDay;
  }

  async function addSelectedToTrip() {
    if (!picked.size || saving) return;
    if (pickedUndated > 0 && !undatedDay) return;
    saving = true;
    const ok = await editing.act((rev) =>
      ask<Trip>(`trips/${editing.trip.id}/add-photos`, {
        rev,
        photo_ids: [...picked.keys()],
        undated_day: pickedUndated > 0 ? undatedDay : null,
      }),
    );
    saving = false;
    if (ok) close();
  }

  const SHORT_MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
  function badge({ taken, folder_month: folder }: Photo): string {
    if (!taken) {
      const [y, m] = (folder ?? "").split("-").map(Number);
      return y && m ? `Maybe ${SHORT_MONTHS[m - 1]} ${y}` : "No date";
    }
    if (tab === "day") return clock(taken);
    const [, m, d] = taken.slice(0, 10).split("-").map(Number);
    const dayStr = d && m ? `${d} ${SHORT_MONTHS[m - 1] ?? ""}` : "";
    const t = clock(taken);
    return dayStr ? (t ? `${dayStr}, ${t}` : dayStr) : t;
  }

  const shown = $derived(tab === "day" ? (dayPhotos ?? []) : pagePhotos);
  $effect(() => meet(shown.filter((p) => p.video !== undefined).map((p) => p.id)));
  const canLoadMore = $derived(tab !== "day" && pagePhotos.length < pageTotal);
  function loadMore() {
    if (tab === "undated") {
      void loadUndated(false);
    } else if (tab === "library" && activeMonth) {
      const [y, m] = activeMonth.split("-").map(Number);
      if (y && m) void loadMonth(y, m, false);
    }
  }
</script>

<Dialog title={dayDate ? weekday(dayDate) : "Choose from your photos"} {close} wide>
  <div class="bar">
    <div class="tabs" role="tablist">
      {#if dayDate !== null}
        <button type="button" role="tab" aria-selected={tab === "day"} class={["tab", { on: tab === "day" }]} onclick={() => switchTab("day")}>
          This day
        </button>
      {/if}
      <button type="button" role="tab" aria-selected={tab === "library"} class={["tab", { on: tab === "library" }]} onclick={() => switchTab("library")}>
        By month
      </button>
      <button type="button" role="tab" aria-selected={tab === "undated"} class={["tab", { on: tab === "undated" }]} onclick={() => switchTab("undated")}>
        {buckets && buckets.undated > 0 ? `No date (${buckets.undated})` : "No date"}
      </button>
    </div>

    {#if tab === "library" && buckets?.months.length}
      <select class="field month-pick" aria-label="Month" value={activeMonth} onchange={(e) => selectMonth((e.currentTarget as HTMLSelectElement).value)}>
        {#each buckets.months as m (`${m.year}-${m.month}`)}
          <option value="{m.year}-{String(m.month).padStart(2, '0')}">
            {MONTHS[m.month - 1]} {m.year} ({m.count})
          </option>
        {/each}
      </select>
    {/if}
  </div>

  {#if tab === "day" && dayPhotos}
    <p class="quiet">{counted(dayPhotos)} from that day.</p>
  {:else if tab === "undated"}
    <p class="quiet">
      {#if day !== null}
        Click one to add it to {weekday(dayDate!)}.
      {:else}
        Choose some, and a day for them below.
      {/if}
    </p>
  {:else if tab === "library"}
    <p class="quiet">
      {#if day !== null}
        Click one to add it to {weekday(dayDate!)}.
      {:else}
        Choose from any month.
      {/if}
    </p>
  {/if}

  <div class="grid">
    {#each shown as p (p.id)}
      <button
        type="button"
        aria-pressed={day !== null ? used.has(p.id) : used.has(p.id) || picked.has(p.id)}
        aria-label="{p.video === undefined ? 'Photo' : 'Video'}{p.taken ? ` from ${badge(p)}` : ' without a date'}{p.city ? `, ${p.city}` : ''}"
        class={{ used: day !== null ? used.has(p.id) : used.has(p.id) || picked.has(p.id), locked: day === null && used.has(p.id) }}
        onclick={() => (day !== null ? toggleDayPhoto(p) : toggleTripPhoto(p))}
      >
        {#if p.video !== undefined}<Clip id={p.id} />{:else}<img src={photo(p.id)} alt="" loading="lazy" />{/if}
        <span class="tick"><Icon name="check" size={18} /></span>
        <span class="time">{badge(p)}</span>
      </button>
    {:else}
      {#if !loading && (tab !== "day" || dayPhotos !== null)}
        <p class="empty quiet">
          {#if tab === "day"}No photos were taken that day.{:else if tab === "undated"}Every photo in your folder has a date.{:else}No photos found in this month.{/if}
        </p>
      {/if}
    {/each}
  </div>

  {#if canLoadMore}
    <div class="more">
      <button type="button" class="button" disabled={loading} onclick={loadMore}>
        {loading ? "Loading" : `Show more (${pagePhotos.length} of ${pageTotal})`}
      </button>
    </div>
  {/if}

  {#if day === null && pickedUndated > 0}
    <div class="undated-ask">
      <label>
        <span class="label">
          {pickedUndated === 1 ? "Which day is this undated photo from?" : `Which day are these ${pickedUndated} undated photos from?`}
        </span>
        <input class="field" type="date" bind:value={undatedDay} oninput={() => (dayChosen = true)} />
      </label>
    </div>
  {/if}

  {#snippet foot()}
    {#if day !== null}
      <button class="button main" onclick={close}>Done</button>
    {:else}
      <button class="button" onclick={close}>Cancel</button>
      <button class="button main" disabled={!picked.size || saving || (pickedUndated > 0 && !undatedDay)} onclick={addSelectedToTrip}>
        {saving ? "Adding" : picked.size ? `Add ${counted(pickedList)}` : "Add to trip"}
      </button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    margin-bottom: 0.75rem;
  }
  .tabs {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    padding: 0.2rem;
    border-radius: 999px;
    background: var(--panel);
  }
  .tab {
    min-height: 2.5rem;
    padding: 0.35rem 0.9rem;
    border: 1px solid transparent;
    border-radius: 999px;
    background: none;
    color: var(--quiet);
    font-weight: 500;
  }
  .tab.on {
    border-color: var(--line);
    background: var(--raised);
    color: var(--ink);
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.16);
  }
  .month-pick {
    width: auto;
    min-width: 12rem;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(9rem, 1fr));
    gap: 6px;
    margin-top: 0.85rem;
  }
  .empty {
    grid-column: 1 / -1;
    padding: 1.5rem 0;
  }
  .grid button {
    position: relative;
    aspect-ratio: 1;
    padding: 0;
    overflow: hidden;
    border: 0;
    border-radius: 6px;
    background: var(--panel);
  }
  .grid :global(img) {
    width: 100%;
    height: 100%;
    object-fit: cover;
    transition: transform 0.15s, border-radius 0.15s;
  }
  .used {
    background: var(--leaf-soft) !important;
  }
  .used :global(img) {
    border-radius: 8px;
    transform: scale(0.86);
  }
  .locked {
    opacity: 0.65;
  }
  .tick {
    position: absolute;
    top: 0.4rem;
    left: 0.4rem;
    display: grid;
    place-items: center;
    width: 1.6rem;
    height: 1.6rem;
    border: 2px solid #fff;
    border-radius: 50%;
    background: rgb(0 0 0 / 0.3);
    color: transparent;
  }
  .used .tick {
    border-color: transparent;
    background: var(--leaf);
    color: var(--on-leaf);
  }
  .time {
    position: absolute;
    right: 0.4rem;
    bottom: 0.35rem;
    padding: 0.05rem 0.45rem;
    border-radius: 5px;
    background: rgb(0 0 0 / 0.62);
    color: #fff;
    font-size: 0.75rem;
  }
  .more {
    margin-top: 1rem;
    text-align: center;
  }
  .undated-ask {
    position: sticky;
    z-index: 2;
    bottom: 0;
    margin-top: 1rem;
    padding: 0.9rem 1rem;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--raised);
    box-shadow: 0 -4px 16px rgb(0 0 0 / 0.12);
  }
  .undated-ask .field {
    max-width: 14rem;
  }
</style>
