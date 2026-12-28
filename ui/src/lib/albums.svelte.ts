// Favourites and albums, wherever photos are shown.
import { SvelteSet } from "svelte/reactivity";
import { ask, type Album } from "./api";
import { app } from "./app.svelte";
import { count } from "./words";

/** The favourite photos. */
export const hearts = new SvelteSet<number>();

let asked = 0;
export async function loadHearts() {
  const mine = ++asked;
  const now = await app.attempt(() => ask<number[]>("favourites"));
  // Not over a heart that was pressed meanwhile.
  if (!now || mine !== asked) return;
  const wanted = new Set(now);
  for (const id of hearts) if (!wanted.has(id)) hearts.delete(id);
  for (const id of now) hearts.add(id);
}

/** Numbers only mean something in the reading of the photos they are from. */
const of = () => `?of=${encodeURIComponent(app.state?.library?.id ?? "")}`;

/** Shows at once, and goes back when it couldn't be kept. */
export async function setHearts(photos: number[], yes: boolean) {
  asked++;
  for (const id of photos) if (yes) hearts.add(id);
  else hearts.delete(id);
  const kept = await app.attempt(async () => {
    await ask(`favourites${of()}`, { photos, yes });
    return true;
  });
  if (!kept) await loadHearts();
  return !!kept;
}

export const makeAlbum = (name: string, photos: number[] = []) => app.attempt(() => ask<Album>(`albums${of()}`, { name, photos }));

export const changeAlbum = (id: number, to: { name?: string; cover?: number }) =>
  app.attempt(() => ask<Album>(`albums/${id}${of()}`, to, "PUT"));

export const deleteAlbum = (id: number) =>
  app.attempt(async () => {
    await ask(`albums/${id}${of()}`, undefined, "DELETE");
    return true;
  });

/** Put photos in, or take them out: how many went. */
export const fillAlbum = (id: number, photos: number[], yes: boolean) =>
  app.attempt(() => ask<number>(`albums/${id}/photos${of()}`, { photos, yes }));

/** A name in a line of text: the person's own, so it can be in Hebrew, and mustn't turn the words around it. */
export const asOne = (name: string) => `\u2068${name}\u2069`;

/** With a way to go there, unless a large photo is open: nothing outside it can be pressed. */
export const sayAdded = (album: Album, added: number, go: boolean) =>
  app.say(added ? `Added ${count(added, "photo")} to ${asOne(album.name)}.` : `Already in ${asOne(album.name)}.`, false, go ? { label: "Open", run: () => app.go(`/albums/${album.id}`) } : undefined);
