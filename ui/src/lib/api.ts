// Asking the app things. Every answer is JSON; an error has one sentence.

export class Refused extends Error {
  status: number;
  constructor(status: number, text: string) {
    super(text);
    this.status = status;
  }
}

export async function ask<T>(path: string, body?: unknown, method?: string): Promise<T> {
  let response: Response;
  const raw = body instanceof Blob;
  try {
    response = await fetch(`/api/${path}`, {
      method: method ?? (body === undefined ? "GET" : "POST"),
      headers: body === undefined || raw ? undefined : { "content-type": "application/json" },
      body: body === undefined ? undefined : raw ? body : JSON.stringify(body),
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

export const photo = (id: number, size: "s" | "m" | "full" = "s") => `/api/photos/${id}/${size}`;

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

export interface State {
  version: string;
  portable: boolean;
  library: { root: string; photos: number } | null;
  missing: string | null;
  places: boolean;
  jobs: Job[];
}

export interface Found {
  id: string;
  title: string;
  start: string;
  end: string;
  days: number;
  photos: number;
  km: number;
  cover: number | null;
  sketch: [number, number][];
}

export interface Folders {
  path: string;
  parent: string | null;
  folders: { name: string; path: string; indexed: boolean }[];
}
