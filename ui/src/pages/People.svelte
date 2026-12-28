<script lang="ts">
  import { ask, face, type Face, type FacesState, type Merged, type Person, type Question } from "../lib/api";
  import { app, link } from "../lib/app.svelte";
  import { birthday, count, megabytes } from "../lib/words";
  import Icon from "../parts/Icon.svelte";
  import SamePerson from "../parts/SamePerson.svelte";
  import Working from "../parts/Working.svelte";

  let faces = $state<FacesState | null>(null);
  let people = $state<Person[]>([]);
  let question = $state<Question | null>(null);
  let answering = $state(false);
  let namesake = $state<{ a: Person; b: Person } | null>(null);
  let passing = $state(0);
  let showAside = $state(false);

  const work = $derived(app.jobs.find((j) => ["scan", "places", "reread", "import", "faces"].includes(j.kind)));
  const named = $derived(people.filter((p) => !p.aside && (p.name || p.you)));
  const unnamed = $derived(people.filter((p) => !p.aside && !p.name && !p.you && p.close));
  const others = $derived(people.filter((p) => !p.aside && !p.name && !p.you && !p.close));
  const aside = $derived(people.filter((p) => p.aside));
  const born = $derived(named.filter((p) => p.birthday).sort((a, b) => a.birthday!.localeCompare(b.birthday!)));
  const you = $derived(question?.kind === "you" ? question : null);
  const birth = $derived(question?.kind === "birthday" ? question : null);
  const same = $derived(question?.kind === "same" ? question : null);
  const called = (p: Person) => p.name ?? (p.you ? "You" : "Someone");

  async function load() {
    const res = await app.attempt(() => ask<{ faces: FacesState; people: Person[] }>("people"));
    if (!res) return;
    faces = res.faces;
    people = res.people;
    // Afterwards, because comparing everyone takes a moment.
    question = (await app.attempt(() => ask<Question | null>("people/question"))) ?? null;
  }
  void load();
  $effect(() =>
    app.watch((e) => {
      if (e.type === "people" || e.type === "library") void load();
    }),
  );

  const find = (again: boolean) => app.attempt(() => ask("library/faces", { again }));

  function merged(m: Merged) {
    app.say(m.person.name ? `Put together as ${m.person.name}.` : "Put together as one person.", false, {
      label: "Undo",
      run: async () => {
        await app.attempt(() => ask("people/separate", { undo: m.undo }));
        await load();
      },
    });
  }

  async function reply(body: object) {
    if (answering) return;
    answering = true;
    const res = await app.attempt(async () => ({ merged: await ask<Merged | null>("people/question", body) }));
    if (res?.merged) merged(res.merged);
    await load();
    answering = false;
  }

  async function name(p: Person, input: HTMLInputElement) {
    const to = input.value.trim();
    if (!to) return;
    const res = await app.attempt(() => ask<{ person: Person; same_name: Person | null }>(`people/${p.id}`, { name: to }, "PUT"));
    if (!res) return;
    if (res.same_name) namesake = { a: res.person, b: res.same_name };
    await load();
  }
</script>

{#snippet row(list: Face[])}
  <div class="row">
    {#each list as f (f.id)}<img src={face(f)} alt="" />{/each}
  </div>
{/snippet}

{#snippet card(p: Person)}
  <li>
    <a href="/people/{p.id}" {@attach link} aria-label="{called(p)}, {count(p.photos, 'photo')}">
      {#if p.face}<img src={face(p.face)} alt="" loading="lazy" />{:else}<span class="none"><Icon name="people" size={34} /></span>{/if}
    </a>
    {#if p.name || p.you || p.aside}
      <strong><bdi>{called(p)}</bdi></strong>
    {:else}
      <form onsubmit={(e) => { e.preventDefault(); void name(p, e.currentTarget.elements.namedItem("name") as HTMLInputElement); }}>
        <input class="field" name="name" dir="auto" maxlength="60" autocomplete="off" placeholder="Add a name" aria-label="Name of this person"
          onblur={(e) => void name(p, e.currentTarget)} />
      </form>
    {/if}
    <span class="quiet">{count(p.photos, "photo")}</span>
  </li>
{/snippet}

<svelte:head><title>People | Wayleaf</title></svelte:head>
<header><a class="button bare" href="/" {@attach link}><Icon name="back" size={18} />Trips</a></header>

<main>
  <h1>People</h1>
  {#if work}<div class="progress"><Working job={work} /></div>{/if}

  {#if faces && !faces.looked && !people.length && work?.kind !== "faces"}
    <div class="start">
      <p>
        Wayleaf can look for faces in your photos and group them into people. Then you give them names, and see everyone's
        photos in one place.
      </p>
      <p class="quiet">
        It all happens on this computer. No photo and no face is sent anywhere.
        {#if !faces.installed}It needs a download of {megabytes(faces.bytes)}, once.{/if}
        A large library can take hours. You can stop and carry on another time.
      </p>
      <button class="button main" disabled={!!work} onclick={() => find(false)}><Icon name="people" size={18} />Find faces</button>
    </div>
  {:else if faces && !work && faces.better}
    <div class="more">
      <p>Wayleaf has learned to find faces better. Names and answers stay when you look again.</p>
      <button class="button" onclick={() => find(true)}>Look for faces again</button>
    </div>
  {:else if faces && !work && faces.left}
    <div class="more">
      <p>{count(faces.left, "photo")} still to look at.</p>
      <button class="button" onclick={() => find(false)}>{faces.looked ? "Carry on" : "Find faces"}</button>
    </div>
  {/if}

  {#if question}
    <section class="ask" aria-label="A question">
      {#if you}
        {@render row(you.faces)}
        <h2>Is this you?</h2>
        <div class="answers">
          <button class="button main" disabled={answering} onclick={() => reply({ kind: "you", id: you.person.id, yes: true })}>Yes, that's me</button>
          <button class="button" disabled={answering} onclick={() => reply({ kind: "you", id: you.person.id, yes: false })}>No</button>
        </div>
      {:else if birth}
        {@render row(birth.faces)}
        <h2>Is <bdi>{called(birth.person)}</bdi>'s birthday {birthday(birth.month_day)}?</h2>
        <p class="quiet">There are birthday photos of them on that day in {birth.years} different years.</p>
        <div class="answers">
          <button class="button main" disabled={answering} onclick={() => reply({ kind: "birthday", id: birth.person.id, month_day: birth.month_day, yes: true })}>Yes</button>
          <button class="button" disabled={answering} onclick={() => reply({ kind: "birthday", id: birth.person.id, month_day: birth.month_day, yes: false })}>No</button>
        </div>
      {:else if same}
        <div class="sides">
          {@render row(same.a_faces)}
          {@render row(same.b_faces)}
        </div>
        <h2>{#if same.a.name || same.a.you}Are these all <bdi>{called(same.a)}</bdi>?{:else}Is this the same person?{/if}</h2>
        <div class="answers">
          <button class="button main" disabled={answering} onclick={() => reply({ kind: "same", a: same.a.id, b: same.b.id, answer: "yes" })}>Yes</button>
          <button class="button" disabled={answering} onclick={() => reply({ kind: "same", a: same.a.id, b: same.b.id, answer: "no" })}>No, two people</button>
          <button class="button bare" disabled={answering} onclick={() => reply({ kind: "same", a: same.a.id, b: same.b.id, answer: "later" })}>Ask me later</button>
        </div>
      {/if}
    </section>
  {/if}

  {#if born.length}
    <section>
      <h2>Birthdays</h2>
      <ul class="born">
        {#each born as p (p.id)}
          <li><a href="/people/{p.id}" {@attach link}>{#if p.face}<img src={face(p.face)} alt="" />{/if}<bdi>{called(p)}</bdi><span class="quiet">{birthday(p.birthday!)}</span></a></li>
        {/each}
      </ul>
    </section>
  {/if}

  {#if named.length}
    <section>
      <h2>Your people</h2>
      <ul class="grid">{#each named as p (p.id)}{@render card(p)}{/each}</ul>
    </section>
  {/if}

  {#if unnamed.length}
    <section>
      <h2>Who are they?</h2>
      <ul class="grid">{#each unnamed as p (p.id)}{@render card(p)}{/each}</ul>
    </section>
  {/if}

  {#if faces?.looked && !people.length && !work}
    <p class="quiet nobody">No faces found yet.</p>
  {/if}

  {#if others.length}
    <section>
      <h2>Seen in a few photos</h2>
      {#if passing}
        <ul class="grid">{#each others.slice(0, passing) as p (p.id)}{@render card(p)}{/each}</ul>
      {/if}
      {#if passing < others.length}
        <button class="button" onclick={() => (passing += 60)}>Show {count(Math.min(60, others.length - passing), "person", "people")}{passing ? " more" : ""}</button>
      {/if}
    </section>
  {/if}

  {#if aside.length}
    <section>
      <button class="button bare" aria-expanded={showAside} onclick={() => (showAside = !showAside)}>
        {showAside ? "Hide" : "Show"} {count(aside.length, "person", "people")} set aside
      </button>
      {#if showAside}<ul class="grid">{#each aside as p (p.id)}{@render card(p)}{/each}</ul>{/if}
    </section>
  {/if}
</main>

{#if namesake}
  <SamePerson a={namesake.a} b={namesake.b} done={(m) => { namesake = null; if (m) merged(m); void load(); }} />
{/if}

<style>
  header {
    padding: 0.7rem var(--gap);
  }
  main {
    max-width: 68rem;
    margin: 0 auto;
    padding: 1rem 1.25rem 6rem;
  }
  h1 {
    font-size: 2rem;
  }
  h2 {
    font-size: 1.25rem;
  }
  section {
    margin-top: 2.25rem;
  }
  .progress {
    margin-top: 1.25rem;
  }
  .start {
    display: grid;
    justify-items: start;
    gap: 1rem;
    max-width: 38rem;
    margin-top: 1rem;
  }
  .more {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    margin-top: 1.25rem;
    padding: 0.8rem 1rem 0.8rem 1.25rem;
    border-radius: 14px;
    background: var(--panel);
  }
  .ask {
    display: grid;
    justify-items: center;
    gap: 0.9rem;
    padding: 1.75rem 1.25rem;
    border-radius: 20px;
    background: var(--leaf-soft);
    text-align: center;
  }
  .ask h2 {
    font-size: 1.5rem;
  }
  .row {
    display: flex;
    justify-content: center;
    gap: 0.6rem;
  }
  .row img {
    width: clamp(3.6rem, 17vw, 6.5rem);
    aspect-ratio: 1;
    border-radius: 50%;
    object-fit: cover;
  }
  .sides {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 0.9rem 3rem;
  }
  .sides .row img {
    width: clamp(3.4rem, 15vw, 5.5rem);
  }
  .answers {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 0.5rem;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(8.5rem, 1fr));
    gap: 1.75rem 1.25rem;
    margin: 1rem 0;
  }
  .grid li {
    display: grid;
    justify-items: center;
    align-content: start;
    gap: 0.3rem;
    min-width: 0;
    text-align: center;
  }
  .grid a {
    width: 100%;
    max-width: 9rem;
    border-radius: 50%;
  }
  .grid img,
  .none {
    display: grid;
    place-items: center;
    width: 100%;
    aspect-ratio: 1;
    border-radius: 50%;
    background: var(--panel);
    color: var(--quiet);
    object-fit: cover;
  }
  .grid strong {
    max-width: 100%;
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .grid form,
  .grid .field {
    width: 100%;
  }
  .grid .field {
    text-align: center;
  }
  .grid .quiet {
    font-size: 0.9rem;
  }
  .born {
    display: flex;
    flex-wrap: wrap;
    gap: 0.6rem;
    margin-top: 0.9rem;
  }
  .born a {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    padding: 0.35rem 1.1rem 0.35rem 0.4rem;
    border-radius: 999px;
    background: var(--panel);
    text-decoration: none;
  }
  .born img {
    width: 2.4rem;
    height: 2.4rem;
    border-radius: 50%;
  }
  section > .button {
    margin-top: 0.75rem;
  }
  .nobody {
    margin-top: 1.5rem;
  }
  @media (max-width: 34rem) {
    .grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
</style>
