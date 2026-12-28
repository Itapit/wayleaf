<script lang="ts">
  // Add new photo files into the photo folder (by year and month) and attach
  // them to this trip. Never says "Upload": files stay on this drive.
  import { ask, Refused, type FolderLayout, type Job, type LayoutInfo, type StagedFile } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { count } from "../lib/words";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";

  const PHOTO_ACCEPT = "image/*,.heic,.heif,.dng,.cr2,.cr3,.nef,.arw,.orf,.rw2,.raf";
  /** The most the app takes for one photo. */
  const MOST_BYTES = 256 * 1024 * 1024;

  let {
    tripId,
    defaultDay,
    initialFiles = [],
    close,
  }: {
    tripId: string;
    defaultDay: string;
    initialFiles?: File[];
    close: () => void;
  } = $props();

  let batchId = $state<string | null>(null);
  let layoutInfo = $state<LayoutInfo | null>(null);
  let chosenLayout = $state<FolderLayout | null>(null);
  // svelte-ignore state_referenced_locally
  let undatedDay = $state<string>(defaultDay);
  let staged = $state<StagedFile[]>([]);
  let skipped = $state<string[]>([]); // why, one for each file
  let reading = $state(false);
  let readDone = $state(0);
  let readTotal = $state(0);
  let committing = $state(false);
  let dragging = $state(false);
  let seq = 0;
  let cancelled = false;
  let fileInput: HTMLInputElement | undefined;

  const newFiles = $derived(staged.filter((f) => f.duplicate_photo_id === null));
  const reusedFiles = $derived(staged.filter((f) => f.duplicate_photo_id !== null));
  const undatedFiles = $derived(staged.filter((f) => f.date === null));
  const reasons = $derived([...new Set(skipped)]);
  const needsLayoutChoice = $derived(newFiles.length > 0 && layoutInfo !== null && layoutInfo.effective === null);

  async function ensureBatch(): Promise<string | null> {
    if (batchId) return batchId;
    const started = await app.attempt(() => ask<{ batch_id: string; layout: LayoutInfo }>(`trips/${tripId}/import/start`, {}));
    if (!started) return null;
    batchId = started.batch_id;
    layoutInfo = started.layout;
    chosenLayout = started.layout.effective;
    return batchId;
  }

  async function addFiles(list: FileList | File[]) {
    const files = [...list];
    if (!files.length) return;
    const id = await ensureBatch();
    if (!id || cancelled) return;

    reading = true;
    readDone = 0;
    readTotal = files.length;

    // Stream files in small concurrent waves so 500 files stay smooth and responsive.
    const queue = files.map((file) => ({ file, seq: ++seq }));
    const workers = Array.from({ length: Math.min(4, queue.length) }, async () => {
      while (queue.length && !cancelled) {
        const next = queue.shift()!;
        try {
          if (next.file.size > MOST_BYTES) throw new Refused(413, `${next.file.name} is larger than 256 MB`);
          const entry = await ask<StagedFile>(
            `trips/${tripId}/import/${id}/file?seq=${next.seq}&name=${encodeURIComponent(next.file.name)}&modified=${next.file.lastModified}`,
            next.file,
            "PUT",
          );
          staged = [...staged, entry];
          if (entry.date && !defaultDay) {
            undatedDay = entry.date;
          }
        } catch (e) {
          // Without an answer, the browser couldn't read the file.
          const why = e instanceof Refused && e.status ? e.message : `${next.file.name} could not be read`;
          skipped = [...skipped, why];
        } finally {
          readDone += 1;
        }
      }
    });
    await Promise.all(workers);
    reading = false;

    // Default undated day to earliest dated photo in batch if trip had no days yet.
    const earliest = staged
      .map((s) => s.date)
      .filter((d): d is string => !!d)
      .sort()[0];
    if (earliest && !undatedDay) undatedDay = earliest;
    if (!undatedDay) undatedDay = new Date().toISOString().slice(0, 10);
  }

  $effect(() => {
    if (initialFiles.length) {
      void addFiles(initialFiles);
    }
  });

  function onDrop(e: DragEvent) {
    e.preventDefault();
    dragging = false;
    if (e.dataTransfer?.files?.length) {
      void addFiles(e.dataTransfer.files);
    }
  }

  function onPick(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    if (input.files?.length) {
      void addFiles(input.files);
      input.value = "";
    }
  }

  async function cancel() {
    cancelled = true;
    const id = batchId;
    batchId = null;
    if (id) {
      void ask(`trips/${tripId}/import/${id}`, undefined, "DELETE").catch(() => {});
    }
    close();
  }

  async function commit() {
    if (!batchId || !staged.length || reading || committing) return;
    if (needsLayoutChoice && !chosenLayout) return;
    if (undatedFiles.length > 0 && !undatedDay) return;
    committing = true;
    const id = batchId;
    const job = await app.attempt(() =>
      ask<Job>(`trips/${tripId}/import/${id}/commit`, {
        layout: needsLayoutChoice ? chosenLayout : null,
        undated_day: undatedFiles.length > 0 ? undatedDay : null,
      }),
    );
    committing = false;
    if (job) {
      batchId = null;
      close();
    }
  }
</script>

<Dialog title="Add photos" close={cancel}>
  <div
    class={["drop", { dragging }]}
    role="region"
    aria-label="Drop photos here"
    ondragover={(e) => {
      e.preventDefault();
      dragging = true;
    }}
    ondragleave={() => (dragging = false)}
    ondrop={onDrop}
  >
    <input bind:this={fileInput} type="file" multiple accept={PHOTO_ACCEPT} class="sr" onchange={onPick} />
    <Icon name="photo" size={28} />
    <p>Drop photos here, or choose files from your computer.</p>
    <p class="quiet note">New photos are copied into your photo folder by year and month. Nothing already there is overwritten.</p>
    <button type="button" class="button" disabled={reading || committing} onclick={() => fileInput?.click()}>
      <Icon name="plus" size={18} />Choose files
    </button>
  </div>

  {#if reading}
    <p class="status">Checking files: {readDone} of {readTotal}</p>
  {/if}

  {#if staged.length > 0}
    <div class="summary">
      {#if newFiles.length > 0}
        <p><strong>{count(newFiles.length, "new photo")}</strong> will be copied into your photo folder.</p>
      {/if}
      {#if reusedFiles.length > 0}
        <p class="quiet">{count(reusedFiles.length, "photo")} already in your folder will be reused without copying.</p>
      {/if}
    </div>
  {/if}
  {#if skipped.length > 0}
    <div class="summary quiet">
      <p>{count(skipped.length, "file")} left out:</p>
      <ul>
        {#each reasons.slice(0, 4) as why (why)}<li><bdi>{why}</bdi></li>{/each}
        {#if reasons.length > 4}<li>and {reasons.length - 4} more</li>{/if}
      </ul>
    </div>
  {/if}

  {#if needsLayoutChoice && layoutInfo}
    <fieldset class="choice">
      <legend>How should Wayleaf name month folders?</legend>
      <p class="quiet">Asked once for this photo folder.</p>
      <div class="options">
        <label class={["opt", { on: chosenLayout === "year_month_number" }]}>
          <input type="radio" name="layout" value="year_month_number" checked={chosenLayout === "year_month_number"} onchange={() => (chosenLayout = "year_month_number")} />
          <span><strong>Numbers</strong><span class="quiet">{layoutInfo.example_number}</span></span>
        </label>
        <label class={["opt", { on: chosenLayout === "year_month_name" }]}>
          <input type="radio" name="layout" value="year_month_name" checked={chosenLayout === "year_month_name"} onchange={() => (chosenLayout = "year_month_name")} />
          <span><strong>Month names</strong><span class="quiet">{layoutInfo.example_name}</span></span>
        </label>
      </div>
    </fieldset>
  {/if}

  {#if undatedFiles.length > 0}
    <div class="undated">
      <label>
        <span class="label">
          {undatedFiles.length === 1
            ? "Which day is the photo without a date from?"
            : `Which day are the ${undatedFiles.length} photos without a date from?`}
        </span>
        <input class="field" type="date" bind:value={undatedDay} />
      </label>
    </div>
  {/if}

  {#snippet foot()}
    <button class="button" disabled={committing} onclick={cancel}>Cancel</button>
    <button
      class="button main"
      disabled={!staged.length || reading || committing || (needsLayoutChoice && !chosenLayout) || (undatedFiles.length > 0 && !undatedDay)}
      onclick={commit}
    >
      {committing ? "Starting" : staged.length ? `Add ${count(staged.length, "photo")}` : "Add photos"}
    </button>
  {/snippet}
</Dialog>

<style>
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
  .drop {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.5rem;
    padding: 1.5rem 1.25rem;
    border: 1.5px dashed var(--line);
    border-radius: 14px;
    background: var(--panel);
    text-align: center;
  }
  .drop.dragging {
    border-color: var(--leaf);
    background: var(--leaf-soft);
  }
  .note {
    max-width: 28rem;
    font-size: 0.9rem;
  }
  .status {
    margin-top: 0.9rem;
    color: var(--quiet);
  }
  .summary {
    margin-top: 1rem;
    display: grid;
    gap: 0.3rem;
  }
  .summary ul {
    margin: 0;
    padding-inline-start: 1.2rem;
    overflow-wrap: anywhere;
  }
  .choice {
    margin-top: 1rem;
    padding: 0.9rem 1rem;
    border: 1px solid var(--line);
    border-radius: 12px;
  }
  .choice legend {
    padding: 0 0.3rem;
    font-weight: 500;
  }
  .options {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.6rem;
    margin-top: 0.65rem;
  }
  .opt {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    padding: 0.65rem 0.8rem;
    border: 1px solid var(--line);
    border-radius: 10px;
    cursor: pointer;
  }
  .opt.on {
    border-color: var(--leaf);
    background: var(--leaf-soft);
  }
  .opt span {
    display: grid;
    gap: 0.1rem;
  }
  .undated {
    margin-top: 1rem;
    padding: 0.9rem 1rem;
    border-radius: 12px;
    background: var(--panel);
  }
  .undated .field {
    max-width: 14rem;
  }
  @media (max-width: 34rem) {
    .options {
      grid-template-columns: 1fr;
    }
  }
</style>
