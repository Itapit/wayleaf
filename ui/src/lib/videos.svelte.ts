// Videos among the photos. The app can't take a picture out of one, but the
// browser can: it draws one here, once, and hands it over to be kept.
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { untrack } from "svelte";
import { ask, type Clip, type GalleryDay } from "./api";
import { app } from "./app.svelte";
import { amount, count } from "./words";

/** Those the page knows of, by number. */
export const clips = new SvelteMap<number, Clip>();
/** Those this browser can't open. Another one may, so nothing remembers it. */
export const closed = new SvelteSet<number>();

/** Pictures drawn on another device. It keeps them to itself: it only looks. */
export const drawnHere = new SvelteMap<number, string>();

let of = "";
export function known(library: string) {
  if (library === of) return;
  of = library;
  clips.clear();
  closed.clear();
  for (const url of drawnHere.values()) URL.revokeObjectURL(url);
  drawnHere.clear();
  waiting.length = 0;
}

export function learn(days: GalleryDay[]) {
  for (const day of days)
    for (const clip of day.videos ?? []) {
      const was = clips.get(clip.id);
      if (was?.drawn !== clip.drawn || was.seconds !== clip.seconds) clips.set(clip.id, clip);
    }
}

/** Hear about these videos where there is no gallery to tell of them. */
export function meet(ids: number[]) {
  const library = app.state?.library?.id;
  if (!library) return;
  untrack(() => {
    known(library);
    const unknown = ids.filter((id) => !clips.has(id));
    if (!unknown.length) return;
    // Without an answer they have no picture here, and nothing else is missing.
    ask<Clip[]>("videos", unknown).then((found) => library === of && found.forEach((clip) => clips.set(clip.id, clip)), () => {});
  });
}

const isVideo = (id: number) => clips.has(id);

/** What these are: "3 photos", "1 video", "4 photos and videos". */
export function said(ids: number[]) {
  const videos = ids.filter(isVideo).length;
  return amount(ids.length - videos, videos);
}

/** That many of these, when it isn't known which. */
export function some(ids: number[], many: number) {
  const videos = ids.filter(isVideo).length;
  if (many === ids.length || !videos) return said(ids.slice(0, many));
  return videos === ids.length ? count(many, "video") : count(many, "photo or video", "photos and videos");
}

export const videoFile = (id: number) => `/api/videos/${id}/file?of=${app.state?.library?.id.slice(0, 8) ?? ""}`;

/** A video that answers, or null when this browser can't show its pictures. */
export const plays = (video: HTMLVideoElement) => video.videoWidth > 0 && video.videoHeight > 0;

/** Let go of the file: a browser keeps only a few open at once. */
export function release(video: HTMLVideoElement) {
  video.pause();
  video.removeAttribute("src");
  video.load();
}

const LONGEST = 860;
const PATIENCE = 20_000;

function happens(video: HTMLVideoElement, event: string) {
  return new Promise<void>((yes, no) => {
    const timer = setTimeout(() => no(new Error("slow")), PATIENCE);
    const over = (then: () => void) => () => {
      clearTimeout(timer);
      then();
    };
    video.addEventListener(event, over(yes), { once: true });
    video.addEventListener("error", over(() => no(new Error("closed"))), { once: true });
  });
}

async function draw(id: number) {
  const library = of;
  const video = document.createElement("video");
  video.muted = true;
  video.playsInline = true;
  video.preload = "auto";
  try {
    const opened = happens(video, "loadeddata");
    video.src = videoFile(id);
    await opened;
    if (!plays(video)) throw new Error("closed");
    // The first moment is often black, or the phone being lifted.
    const length = Number.isFinite(video.duration) ? video.duration : 0;
    if (length) {
      const there = happens(video, "seeked");
      video.currentTime = Math.min(1, length / 3);
      await there;
    }
    const [w, h] = [video.videoWidth, video.videoHeight];
    const size = Math.min(1, LONGEST / Math.max(w, h));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(w * size));
    canvas.height = Math.max(1, Math.round(h * size));
    canvas.getContext("2d")!.drawImage(video, 0, 0, canvas.width, canvas.height);
    const picture = await new Promise<Blob | null>((r) => canvas.toBlob(r, "image/jpeg", 0.85));
    if (!picture || library !== of) return;
    if (app.view) return void drawnHere.set(id, URL.createObjectURL(picture));
    const about = new URLSearchParams({ of: library, ms: String(Math.round(length * 1000)), w: String(w), h: String(h) });
    const kept = await fetch(`/api/videos/${id}/picture?${about}`, { method: "POST", headers: { "content-type": "image/jpeg" }, body: picture });
    if (!kept.ok || library !== of) throw new Error("not kept");
    const was = clips.get(id);
    clips.set(id, { id, seconds: was?.seconds ?? (length ? Math.max(1, Math.floor(length)) : null), drawn: true });
  } catch {
    if (library === of) closed.add(id);
  } finally {
    release(video);
  }
}

const waiting: number[] = [];
let drawing = 0;

/** Draw this one when its turn comes: one at a time, and those seen last first. */
export function wantPicture(id: number) {
  if (!clips.get(id)?.drawn && !drawnHere.has(id) && !closed.has(id) && drawing !== id && !waiting.includes(id)) waiting.push(id);
  void next();
  // It went off the screen.
  return () => {
    const at = waiting.indexOf(id);
    if (at >= 0) waiting.splice(at, 1);
  };
}

async function next() {
  if (drawing) return;
  drawing = waiting.pop() ?? 0;
  if (!drawing) return;
  await draw(drawing);
  drawing = 0;
  void next();
}
