// A trip being edited: every change is kept by itself, and can be undone.
import { ask, Refused, type Photo, type Trip, type TripPhoto } from "./api";
import { app } from "./app.svelte";
import { takeCaptions } from "./merge";

const FIELDS = ["title", "subtitle", "intro", "cover", "days", "tickets", "map", "searchable"] as const;
type Draft = Pick<Trip, (typeof FIELDS)[number]>;

const draft = (trip: Trip) => JSON.stringify(Object.fromEntries(FIELDS.map((f) => [f, trip[f]])));

/** Something else changed the trip since it was read. */
const outdated = (e: unknown) => e instanceof Refused && e.status === 409;

export class Editing {
  trip = $state() as Trip;
  saving = $state<"saved" | "waiting" | "saving" | "failed" | "behind">("saved");
  /** The trip as this page last changed it. What Wayleaf wrote since is newer. */
  own = $state(-1);
  #past = $state<string[]>([]);
  #next = $state<string[]>([]);
  /** The draft as last put on the undo list, and as last saved. */
  #known: string;
  #saved: string;
  #timer = 0;
  #busy: Promise<void> | null = null;

  constructor(trip: Trip) {
    this.trip = trip;
    this.#known = this.#saved = draft(trip);
  }

  /** Call after changing `trip`. Quick changes in a row are undone together. */
  changed() {
    const now = draft(this.trip);
    if (now === this.#known) return;
    if (this.saving !== "waiting") this.#past = [...this.#past.slice(-60), this.#known];
    this.#next = [];
    this.#known = now;
    this.#later();
  }

  get undoable() {
    return this.#past.length > 0;
  }
  get redoable() {
    return this.#next.length > 0;
  }

  #step(from: string[], to: string[]) {
    const state = from.at(-1);
    if (!state) return [from, to] as const;
    const now = draft(this.trip);
    Object.assign(this.trip, JSON.parse(state) as Draft);
    this.#known = state;
    this.#later();
    return [from.slice(0, -1), [...to, now]] as const;
  }
  undo() {
    [this.#past, this.#next] = this.#step(this.#past, this.#next) as [string[], string[]];
  }
  redo() {
    [this.#next, this.#past] = this.#step(this.#next, this.#past) as [string[], string[]];
  }

  #later() {
    if (this.saving === "behind") return;
    this.saving = "waiting";
    clearTimeout(this.#timer);
    this.#timer = window.setTimeout(() => void this.save(), 700);
  }

  /** Save now what hasn't been yet. */
  async save(): Promise<void> {
    clearTimeout(this.#timer);
    if (this.#busy) await this.#busy;
    if (this.saving === "behind") return;
    const now = draft(this.trip);
    if (now === this.#saved) {
      this.saving = "saved";
      return;
    }
    this.saving = "saving";
    this.#busy = (async () => {
      try {
        await this.#send();
      } catch (e) {
        const behind = outdated(e);
        this.saving = behind ? "behind" : "failed";
        app.say((e as Error).message, true, behind ? { label: "Load again", run: () => location.reload() } : { label: "Try again", run: () => void this.save() });
      }
    })();
    await this.#busy;
    this.#busy = null;
  }

  async #send(): Promise<void> {
    for (let tries = 1; ; tries++) {
      const now = draft(this.trip);
      try {
        return this.#take(await ask<Trip>(`trips/${this.trip.id}`, { rev: this.trip.rev, ...JSON.parse(now) }, "PUT"), now);
      } catch (e) {
        // Wayleaf wrote a caption meanwhile: that and the changes here go together.
        if (!outdated(e) || tries > 5 || !this.#join(await ask<Trip>(`trips/${this.trip.id}`))) throw e;
      }
    }
  }

  /** Bring in captions written meanwhile. False when something else changed too. */
  #join(trip: Trip): boolean {
    const base = JSON.parse(this.#saved) as Draft;
    const before = JSON.parse(this.#saved) as Draft;
    takeCaptions(base.days, trip.days, before.days);
    if (JSON.stringify(before) !== draft(trip)) return false;
    takeCaptions(base.days, trip.days, this.trip.days);
    this.#written(base, trip);
    this.trip.rev = trip.rev;
    this.#saved = draft(trip);
    this.#known = draft(this.trip);
    return true;
  }

  /** Undo takes back what the person did, not what Wayleaf wrote since. */
  #written(base: Draft, trip: Trip) {
    const into = (state: string) => {
      const old = JSON.parse(state) as Draft;
      takeCaptions(base.days, trip.days, old.days);
      return JSON.stringify(old);
    };
    this.#past = this.#past.map(into);
    this.#next = this.#next.map(into);
  }

  /** What the app made of it, unless there are newer changes here. */
  #take(trip: Trip, sent: string) {
    this.own = trip.rev;
    this.#saved = draft(trip);
    if (draft(this.trip) === sent) {
      this.trip = trip;
      this.#known = this.#saved;
      this.saving = "saved";
    } else {
      this.trip.rev = trip.rev;
      this.#later();
    }
  }

  /** Something the app does to the trip itself: other dates, a track. */
  async act(work: (rev: number) => Promise<Trip>): Promise<boolean> {
    await this.save();
    if (this.saving !== "saved") return false;
    const before = this.#saved;
    const trip = await app.attempt(() =>
      work(this.trip.rev).catch(async (e) => {
        if (!outdated(e)) throw e;
        this.replace(await ask<Trip>(`trips/${this.trip.id}`));
        return work(this.trip.rev);
      }),
    );
    if (!trip) return false;
    this.own = trip.rev;
    this.#past = [...this.#past, before];
    this.#next = [];
    this.trip = trip;
    this.#known = this.#saved = draft(trip);
    // Its days may be others now: what came before can't be put back.
    if (JSON.parse(before).days.length !== trip.days.length) this.#past = [];
    return true;
  }

  /** The trip as the app has it, after something else changed it. */
  replace(trip: Trip) {
    if (this.saving !== "saved" || trip.rev <= this.trip.rev) return;
    // After the photos were read anew they have other numbers: what came
    // before would bring back the old ones.
    const before = this.used;
    if (!trip.days.every((d) => d.photos.every((p) => before.has(p.id)))) this.#past = this.#next = [];
    else this.#written(JSON.parse(this.#saved) as Draft, trip);
    this.trip = trip;
    this.#known = this.#saved = draft(trip);
  }

  get used(): Set<number> {
    return new Set(this.trip.days.flatMap((d) => d.photos.map((p) => p.id)));
  }
}

export const added = (photo: Photo): TripPhoto => ({
  ...photo,
  caption: "",
  caption_by: null,
  crop: null,
  size: "auto",
  missing: false,
});

export const aspect = (p: TripPhoto) => (p.crop ? (p.w * p.crop.w) / (p.h * p.crop.h) : p.w / Math.max(1, p.h)) || 1;
