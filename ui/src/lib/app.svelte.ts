// What every page shares: the app's state, running work, and where we are.
import { ask, Refused, type Card, type Found, type Job, type Making, type State } from "./api";

class Shared {
  state = $state<State | null>(null);
  found = $state<Found[] | null>(null);
  trips = $state<Card[] | null>(null);
  jobs = $state<Job[]>([]);
  /** Trips that are being made by themselves. */
  making = $state.raw<Making>({ now: null, waiting: [], stopped: [] });
  /** The app was closed, or its drive unplugged. */
  gone = $state(false);
  /** Another device that has to type the code first. */
  locked = $state(false);
  path = $state(location.pathname);
  notice = $state<{ text: string; bad: boolean; action?: { label: string; run: () => void } } | null>(null);

  /** Another device only looks: nothing that changes something is shown. */
  get view() {
    return this.state?.view ?? false;
  }

  #watchers = new Set<(event: any) => void>();
  #ended = new Set<number>();
  #refreshed = 0;
  #timer = 0;

  start() {
    addEventListener("popstate", () => (this.path = location.pathname));
    void this.refresh();
    const events = new EventSource("/api/events");
    events.onopen = () => {
      if (this.gone) {
        this.#ended.clear();
        void this.refresh(true);
      }
      this.gone = false;
    };
    events.onerror = () => {
      this.gone = true;
      // It may only have been taken off the list.
      if (this.view) void this.refresh();
    };
    events.onmessage = (message) => {
      const event = JSON.parse(message.data);
      if (event.type === "job") this.#job(event.job);
      if (event.type === "making") this.#making(event.making);
      if (event.type === "library") void this.refresh();
      if (event.type === "trip" && this.path === "/trips") void this.attempt(() => this.lists());
      for (const watcher of this.#watchers) watcher(event);
    };
  }

  /** Hear about events; returns how to stop. */
  watch(watcher: (event: any) => void) {
    this.#watchers.add(watcher);
    return () => this.#watchers.delete(watcher);
  }

  #job(job: Job) {
    if (job.state === "running") this.#ended.delete(job.id);
    else this.#ended.add(job.id);
    const others = this.jobs.filter((j) => j.id !== job.id);
    this.jobs = job.state === "running" ? [...others, job] : others;
    if (job.state === "failed") this.say(job.error ?? "That didn't work.", true);
    // Photos that were left out: it ended, but not with everything.
    if (job.state === "done" && job.kind === "import" && job.result?.message) this.say(job.result.message, true);
  }

  #making(making: Making) {
    // Between two steps there is nothing for a moment: the last one stays in view.
    this.making = !making.now && making.waiting.length ? { ...making, now: this.making.now } : making;
  }

  /** Whether this trip is being made, or waits for its turn. */
  inLine(trip: string) {
    const { now, waiting } = this.making;
    return (now?.trip === trip && !now.stopping) || waiting.some((w) => w.trip === trip);
  }

  running(kind: string, trip: string | null = null) {
    return this.jobs.find((j) => j.kind === kind && (trip === null || j.trip === trip));
  }

  async refresh(reset = false) {
    const mine = ++this.#refreshed;
    try {
      const state = await ask<State>("state");
      if (mine !== this.#refreshed) return;
      this.state = state;
      this.#making(state.making);
      if (reset) {
        this.jobs = state.jobs.filter((j) => j.state === "running");
      } else {
        const seen = new Set(state.jobs.map((j) => j.id));
        const running = state.jobs.filter((j) => j.state === "running" && !this.#ended.has(j.id));
        const newer = this.jobs.filter((j) => j.state === "running" && !seen.has(j.id) && !this.#ended.has(j.id));
        this.jobs = [...running, ...newer];
      }
      await this.lists();
    } catch (e) {
      if (e instanceof Refused && e.status === 401) this.locked = true;
      // The line at the top says it already.
      else if (!(this.view && this.gone)) this.say((e as Error).message, true);
    }
  }

  #asked = 0;
  async lists() {
    const mine = ++this.#asked;
    const [trips, found] = await Promise.all([ask<Card[]>("trips"), this.view ? [] : ask<Found[]>("found")]);
    // An answer from before can come after a newer one.
    if (mine === this.#asked) [this.trips, this.found] = [trips, found];
  }

  go(path: string) {
    if (path === location.pathname) return;
    history.pushState(null, "", path);
    this.path = path;
    scrollTo(0, 0);
  }

  say(text: string, bad = false, action?: { label: string; run: () => void }) {
    this.notice = { text, bad, action };
    clearTimeout(this.#timer);
    this.#timer = window.setTimeout(() => (this.notice = null), bad || action ? 9000 : 4000);
  }

  /** Do something, and say so when it fails. */
  async attempt<T>(work: () => Promise<T>): Promise<T | undefined> {
    try {
      return await work();
    } catch (e) {
      this.say((e as Error).message, true);
    }
  }
}

export const app = new Shared();

/** Work on the whole photo folder: one at a time. */
export const libraryJob = () => app.jobs.find((j) => ["scan", "places", "reread", "look", "faces", "import"].includes(j.kind));

/** A photo's picture. The browser keeps it, so its address says which numbering its number is from. */
export const photo = (id: number, size: "s" | "m" | "full" | "sharpest" = "s") =>
  `/api/photos/${id}/${size}?of=${app.state?.library?.id.slice(0, 8) ?? ""}`;

/** For links inside the app: no reload, but still real links. */
export function link(node: HTMLAnchorElement) {
  const click = (e: MouseEvent) => {
    if (e.metaKey || e.ctrlKey || e.shiftKey || e.button) return;
    e.preventDefault();
    app.go(node.pathname);
  };
  node.addEventListener("click", click);
  return () => node.removeEventListener("click", click);
}
