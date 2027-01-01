<script lang="ts">
  import { ask, face, type Merged, type Person, type PersonPage } from "../lib/api";
  import { app, photo } from "../lib/app.svelte";
  import { birthday, count, dates } from "../lib/words";
  import Dialog from "../parts/Dialog.svelte";
  import SamePerson from "../parts/SamePerson.svelte";
  let { id }: { id: number } = $props();

  const MONTHS = Array.from({ length: 12 }, (_, m) => new Intl.DateTimeFormat("en-GB", { month: "long" }).format(new Date(2000, m, 1)));

  let page = $state<PersonPage | null>(null);
  let gone = $state(false);
  let more = $state(false);
  let open = $state<PersonPage["photos"][number] | null>(null);
  let namesake = $state<Person | null>(null);
  let month = $state("");
  let day = $state("");

  const p = $derived(page?.person ?? null);
  const called = $derived(p?.name ?? (p?.you ? "You" : "Someone"));
  const days = $derived(month ? new Date(2000, Number(month), 0).getDate() : 31);

  /** Around the face, with some room. */
  const ring = $derived.by(() => {
    if (!open) return "";
    const [x, y, w, h] = open.at.map((n) => n * 100);
    return `left: ${x - w * 0.15}%; top: ${y - h * 0.15}%; width: ${w * 1.3}%; height: ${h * 1.3}%`;
  });

  async function load() {
    // As many as are shown now, so nothing jumps away.
    const limit = Math.min(500, Math.max(120, page?.photos.length ?? 0));
    try {
      const first = !page;
      page = await ask<PersonPage>(`people/${id}?limit=${limit}`);
      if (!first) return;
      [month, day] = page.person.birthday?.split("-") ?? ["", ""];
      day = day.replace(/^0/, "");
    } catch {
      gone = true;
    }
  }
  void load();
  $effect(() =>
    app.watch((e) => {
      if (e.type === "people") void load();
    }),
  );

  async function loadMore() {
    if (!page || more) return;
    more = true;
    const next = await app.attempt(() => ask<PersonPage>(`people/${id}?offset=${page!.photos.length}`));
    if (next && page) page = { ...next, photos: [...page.photos, ...next.photos] };
    more = false;
  }

  async function change(to: object) {
    const res = await app.attempt(() => ask<{ person: Person; same_name: Person | null }>(`people/${id}`, to, "PUT"));
    if (!res || !page) return;
    page = { ...page, person: res.person };
    namesake = res.same_name;
  }

  function rename(input: HTMLInputElement) {
    const to = input.value.trim();
    if (to !== (p?.name ?? "")) void change({ name: to });
  }

  function born() {
    if (!month && !day) void change({ birthday: "" });
    else if (month && day) {
      day = String(Math.min(Number(day), days));
      void change({ birthday: `${month}-${day.padStart(2, "0")}` });
    }
  }

  function merged(m: Merged | null) {
    namesake = null;
    if (!m) return;
    app.go(`/people/${m.person.id}`);
    app.say("Put together as one person.", false, {
      label: "Undo",
      run: async () => {
        await app.attempt(() => ask("people/separate", { undo: m.undo }));
        app.go("/people");
      },
    });
    void load();
  }

  async function notThem() {
    if (!open) return;
    const res = await app.attempt(() => ask<{ faces: number; undo: number }>(`people/${id}/not-in`, { photo: open!.id }));
    if (!res) return;
    open = null;
    await load();
    const also = res.faces > 1 ? ` ${count(res.faces - 1, "more face", "more faces")} that looked the same went too.` : "";
    app.say(`Taken out.${also}`, false, {
      label: "Undo",
      run: async () => {
        await app.attempt(() => ask("people/undo", { undo: res.undo }));
        await load();
      },
    });
  }
</script>

<svelte:head><title>{called} | Wayleaf</title></svelte:head>

<main>
  {#if gone}
    <h1>They aren't in your photos any more</h1>
  {:else if page && p}
    <div class="who">
      {#if p.face}<img class="face" src={face(p.face)} alt="" />{/if}
      {#if app.view}
        <div class="about">
          <h1><bdi>{called}</bdi></h1>
          {#if p.birthday}<p class="quiet">Birthday on {birthday(p.birthday)}</p>{/if}
        </div>
      {:else}
        <div class="about">
          <label class="name">
            <span class="label">Name</span>
            <input class="field" dir="auto" maxlength="60" autocomplete="off" placeholder="Add a name" value={p.name ?? ""}
              onblur={(e) => rename(e.currentTarget)} onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()} />
          </label>
          <fieldset>
            <legend class="label">Birthday</legend>
            <select class="field" aria-label="Day" bind:value={day} onchange={born}>
              <option value="">Day</option>
              {#each { length: days }, d}<option value={String(d + 1)}>{d + 1}</option>{/each}
            </select>
            <select class="field" aria-label="Month" bind:value={month} onchange={born}>
              <option value="">Month</option>
              {#each MONTHS as m, i (m)}<option value={String(i + 1).padStart(2, "0")}>{m}</option>{/each}
            </select>
          </fieldset>
          <div class="marks">
            <label><input type="checkbox" checked={p.you} onchange={(e) => change({ you: e.currentTarget.checked })} />This is me</label>
            <label><input type="checkbox" checked={p.aside} onchange={(e) => change({ aside: e.currentTarget.checked })} />Not someone I keep up with</label>
          </div>
        </div>
      {/if}
    </div>

    <h2>{count(page.total, "photo")}</h2>
    <ul class="photos">
      {#each page.photos as it (it.id)}
        <li><button aria-label="Open photo{it.taken ? ` from ${dates(it.taken, it.taken)}` : ''}" onclick={() => (open = it)}><img src={photo(it.id, "s")} alt="" loading="lazy" /></button></li>
      {/each}
    </ul>
    {#if page.photos.length < page.total}
      <button class="button" disabled={more} onclick={loadMore}>Show more photos</button>
    {/if}
  {/if}
</main>

{#if open}
  {#snippet notTheirs()}
    <button class="button" onclick={notThem}><span>This isn't {#if p?.name}<bdi>{p.name}</bdi>{:else if p?.you}me{:else}them{/if}</span></button>
  {/snippet}
  <Dialog foot={app.view ? undefined : notTheirs} title={open.taken ? dates(open.taken, open.taken) : "Photo"} wide close={() => (open = null)}>
    <div class="big" style:aspect-ratio="{open.w} / {open.h}" style:--shape={open.w / open.h}>
      <img src={photo(open.id, "m")} alt="" />
      <span class="ring" style={ring}></span>
    </div>
  </Dialog>
{/if}

{#if namesake && p}<SamePerson a={p} b={namesake} done={merged} />{/if}

<style>
  main {
    padding: 1.25rem var(--gap) 6rem;
  }
  .who {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 1.5rem 2rem;
  }
  .face {
    width: 10rem;
    aspect-ratio: 1;
    border-radius: 50%;
    object-fit: cover;
  }
  .about {
    display: grid;
    flex: 1 1 17rem;
    gap: 0.9rem;
    max-width: 26rem;
  }
  .name .field {
    font-size: 1.25rem;
    font-weight: 500;
  }
  fieldset {
    display: flex;
    flex-wrap: wrap;
    gap: 0 0.6rem;
    margin: 0;
    padding: 0;
    border: 0;
  }
  legend {
    padding: 0;
  }
  fieldset .field {
    flex: 1;
    min-width: 0;
  }
  fieldset .field:first-of-type {
    flex: 0 0 6rem;
  }
  .marks {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem 1.5rem;
  }
  .marks label {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    min-height: 2.4rem;
  }
  .marks input {
    width: 1.15rem;
    height: 1.15rem;
    accent-color: var(--leaf);
  }
  h2 {
    margin-top: 2.25rem;
    font-size: 1.25rem;
  }
  .photos {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(10rem, 30%), 1fr));
    gap: 6px;
    margin: 1rem 0;
  }
  .photos button {
    display: block;
    width: 100%;
    padding: 0;
    overflow: hidden;
    border: 0;
    border-radius: 10px;
    background: var(--panel);
  }
  .photos img {
    width: 100%;
    aspect-ratio: 1;
    object-fit: cover;
  }
  .big {
    position: relative;
    width: min(100%, calc(68dvh * var(--shape)));
    margin: 0 auto;
  }
  .big img {
    width: 100%;
    height: 100%;
    border-radius: 10px;
  }
  .ring {
    position: absolute;
    border: 3px solid #fff;
    border-radius: 14px;
    box-shadow: 0 0 0 2px rgb(0 0 0 / 0.45);
    pointer-events: none;
  }
</style>
