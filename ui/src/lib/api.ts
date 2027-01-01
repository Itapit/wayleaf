// Asking the app things. Every answer is JSON; an error has one sentence.

export class Refused extends Error {
  status: number;
  constructor(status: number, text: string) {
    super(text);
    this.status = status;
  }
}

export async function ask<T>(path: string, body?: unknown, method?: string, signal?: AbortSignal): Promise<T> {
  let response: Response;
  const raw = body instanceof Blob;
  try {
    response = await fetch(`/api/${path}`, {
      method: method ?? (body === undefined ? "GET" : "POST"),
      headers: body === undefined || raw ? undefined : { "content-type": "application/json" },
      body: body === undefined ? undefined : raw ? body : JSON.stringify(body),
      signal,
    });
  } catch {
    throw new Refused(0, "Wayleaf isn't running any more. Start it again from its icon.");
  }
  const text = await response.text();
  let value: unknown = null;
  try {
    value = text ? JSON.parse(text) : null;
  } catch {
    // Handled below: only an error answers with something else.
  }
  if (!response.ok) {
    const said = (value as { error?: string } | null)?.error;
    throw new Refused(response.status, said ?? `That didn't work (${response.status}).`);
  }
  return value as T;
}

export interface Job {
  id: number;
  kind: string;
  trip: string | null;
  step: string;
  done: number;
  total: number;
  state: "running" | "done" | "failed" | "stopped";
  error: string | null;
  result: any;
}

/** Trips that are being made by themselves, one after the other. */
export interface Making {
  now: { trip: string; title: string; stage: "site" | "captions" | "finish"; photo: string | null; job: number; stopping: boolean } | null;
  /** `photo` is the hash of the one a caption was asked for. */
  waiting: { trip: string; photo: string | null }[];
  stopped: string[];
}

export interface LibraryStats {
  /** Another one after a fresh start, when photos have new numbers. */
  id: string;
  root: string;
  photos: number;
  videos: number;
  no_date: number;
  no_place: number;
  last_looked: string | null;
}

/** What can be read again, and what can be gone back to. */
export interface Again {
  steps: { id: "details" | "look" | "faces"; outdated: boolean; unfinished: boolean }[];
  can_look: boolean;
  takeout: boolean;
  kept: { at: string | null; replaced: boolean } | null;
}

/** Other devices at home that may look. */
export interface Sharing {
  on: boolean;
  port: number | null;
  /** What to open on them, the likeliest first. */
  addresses: string[];
  devices: { id: number; name: string; added: string }[];
  /** To type on a new one. */
  code: string | null;
}

export interface State {
  /** This is another device: it only looks. */
  view: boolean;
  version: string;
  portable: boolean;
  native_picker: boolean;
  library: LibraryStats | null;
  missing: string | null;
  places: boolean;
  jobs: Job[];
  making: Making;
}

export interface PickResult {
  path?: string;
  cancelled?: boolean;
  busy?: boolean;
  unsupported?: boolean;
}

export interface Found {
  id: string;
  trip: string | null;
  title: string;
  start: string;
  end: string;
  days: number;
  photos: number;
  km: number;
  cover: number | null;
  sketch: [number, number][];
  /** The person said it isn't a trip. */
  not: boolean;
  /** Higher is more surely a trip. */
  sure: number;
  /** Others it could be one trip with, the nearest in time first. */
  near: string[];
}

export interface FoundDay {
  date: string;
  photos: number;
  first: number;
}

export interface FacesState {
  installed: boolean;
  bytes: number;
  looked: boolean;
  left: number;
  with_faces: number;
  better: boolean;
}

export interface Face {
  id: number;
  v: string;
}

export const face = (f: Face) => `/api/faces/${f.id}?v=${f.v}`;

export interface Person {
  id: number;
  name: string | null;
  photos: number;
  face: Face | null;
  you: boolean;
  /** "MM-DD" */
  birthday: string | null;
  close: boolean;
  aside: boolean;
}

export type Question =
  | { kind: "you"; person: Person; faces: Face[] }
  | { kind: "same"; a: Person; b: Person; a_faces: Face[]; b_faces: Face[] }
  | { kind: "birthday"; person: Person; faces: Face[]; month_day: string; years: number };

export interface Merged {
  person: Person;
  undo: number;
}

export interface PersonPage {
  person: Person;
  photos: (Photo & { at: [number, number, number, number] })[];
  total: number;
}

export interface Folders {
  path: string;
  parent: string | null;
  folders: { name: string; path: string; indexed: boolean }[];
}

export type Style = "trek" | "beach" | "city" | "road" | "classic";
export type Size = "auto" | "wide" | "small";

export interface Crop {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface Photo {
  id: number;
  path: string;
  hash: string;
  taken: string | null;
  /** Without a date: the month its folder is for, "2019-07". */
  folder_month?: string;
  lat: number | null;
  lon: number | null;
  alt: number | null;
  city: string | null;
  country: string | null;
  w: number;
  h: number;
  favorite: boolean;
  /** For a video: how long it is, in milliseconds, or 0 when nobody knows. */
  video?: number;
}

export interface MonthCount {
  year: number;
  month: number;
  count: number;
}

export interface PhotoMonths {
  months: MonthCount[];
  undated: number;
}

export interface PhotoPage {
  photos: Photo[];
  total: number;
}

/** One day of the gallery, the newest photo first. */
export interface GalleryDay {
  /** Null for the photos without a date, which come last. */
  day: string | null;
  ids: number[];
  /** Width for height, in hundredths. */
  shapes: number[];
  /** Those that are videos. */
  videos?: Clip[];
}

/** A video among the photos. */
export interface Clip {
  id: number;
  seconds: number | null;
  /** Whether there is a picture of it. */
  drawn: boolean;
}

export interface About {
  photo: Photo;
  video: Clip | null;
  camera: string | null;
  bytes: number;
  people: Person[];
  trips: { id: string; title: string }[];
  albums: { id: number; name: string }[];
}

export interface PhotoWhy {
  reason: string;
  details: string;
}

export interface Album {
  id: number;
  name: string;
  photos: number;
  videos: number;
  cover: number | null;
  start: string | null;
  end: string | null;
}

export interface Albums {
  favourites: { photos: number; videos: number; cover: number | null };
  albums: Album[];
}

export type FolderLayout = "year_month_number" | "year_month_name";

export interface LayoutInfo {
  saved: FolderLayout | null;
  detected: FolderLayout | null;
  effective: FolderLayout | null;
  prefix: string | null;
  example_number: string;
  example_name: string;
}

export interface StagedFile {
  seq: number;
  name: string;
  size: number;
  content_hash: string;
  date: string | null;
  duplicate_photo_id: number | null;
  stored: string | null;
}

/** The part of a video that the site plays, in milliseconds. */
export interface Cut {
  from: number;
  to: number;
}

export interface TripPhoto extends Photo {
  caption: string;
  caption_by: "you" | "local" | "facts" | null;
  crop: Crop | null;
  size: Size;
  /** When the person chose the part themselves. */
  clip?: Cut;
  missing: boolean;
}

export interface Day {
  date: string;
  title: string;
  text: string;
  yours: boolean;
  photos: TripPhoto[];
}

export type TicketKind = "flight" | "train" | "bus" | "ferry" | "car" | "stay" | "entry" | "other";

export interface Ticket {
  id: string;
  kind: TicketKind;
  title: string;
  from: string;
  to: string;
  starts: string | null;
  ends: string | null;
  detail: string;
  private: string;
  file: string | null;
  shown: boolean;
}

export interface Track {
  file: string;
  name: string;
  km: number;
  up_m: number;
  down_m: number;
}

export interface Built {
  at: string;
  rev: number;
  bytes: number;
  photos: number;
  videos: number;
  /** Videos that aren't on the site, by what they are. */
  without?: { hash: string; why: "tool" | "unread" | "room" }[];
}

export interface Trip {
  id: string;
  rev: number;
  title: string;
  subtitle: string;
  intro: string;
  start: string;
  end: string;
  style: Style | null;
  shape: Shape | null;
  fits: Style;
  fits_because: string;
  cover: number | null;
  days: Day[];
  tickets: Ticket[];
  tracks: Track[];
  map: "exact" | "rough" | "off";
  searchable: boolean;
  built: Built | null;
}

export interface Card {
  id: string;
  title: string;
  subtitle: string;
  start: string;
  end: string;
  style: Style;
  photos: number;
  videos: number;
  cover: number | null;
  sketch: [number, number][];
  changed_since_built: boolean;
  built: Built | null;
}

/** A photo folder that isn't open, and has trips. */
export interface Elsewhere {
  path: string;
  trips: number;
}

export type Shape = "story" | "strip" | "wall" | "atlas";

export type ModelSize = "small" | "medium" | "large";

export interface Settings {
  home_title: string;
  site_budget_mb: number;
  language: string;
  /** null: whatever fits the computer. */
  caption_model: ModelSize | null;
  /** Nobody said "not now" to the caption model yet. */
  offer_captions: boolean;
  /** The same, for what puts videos on sites. */
  offer_videos: boolean;
  models: {
    eye: Model;
    pen: Model;
    film: Model;
    size: ModelSize;
    fits: ModelSize;
    fits_bytes: number;
    /** What uses the graphics card, when there is a card that helps. */
    card: Model | null;
    card_failed: boolean;
    computer: { memory: number; free: number; cores: number; card: { name: string; memory: number } | null };
    unused: number;
  };
}

export interface Model {
  installed: boolean;
  bytes: number;
}
