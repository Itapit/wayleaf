// The finished site, shown inside the app: what was clicked on it, and where it was scrolled to.

/** What can be changed at the side for a place on the site. */
export type Picked =
  | { photo: number; caption: boolean }
  | { cover: true }
  | { word: string }
  | { panel: "route" };

/** What a click on the site is about. `null` leaves the click to the site itself. */
export function picked(target: Element): Picked | null {
  // Ways around the page: pins on the map, stages of a walk, moving a strip of photos, playing a video.
  if (target.closest("a.pin, .spine, .moves, .mark, dialog")) return null;
  if (target.closest(".ticket, .map")) return { panel: "route" };
  const figure = target.closest("a.ph, figcaption")?.closest("figure");
  if (figure) {
    const id = Number(figure.querySelector<HTMLElement>("a.ph")?.dataset.photo);
    return id ? { photo: id, caption: !!target.closest("figcaption") } : null;
  }
  if (target.closest("h1")) return { word: "title" };
  if (target.closest(".sub")) return { word: "subtitle" };
  if (target.closest(".intro")) return { word: "intro" };
  if (target.closest(".cover, .top")) return { cover: true };
  const day = target.closest<HTMLElement>("article.day");
  if (day && target.closest("header")) return { word: `day-${day.dataset.day}-${target.closest(".text") ? "text" : "title"}` };
  return null;
}

/** Only while editing, and never part of the site's own files. */
export const EDITING = `
.wl-edit :is(h1,h2,.sub,.date,.text,.intro p,.ticket,figcaption,.map,.cover,a.ph){cursor:pointer}
.wl-edit :is(h1,h2,.sub,.date,.text,.intro p,.ticket,figcaption):hover{outline:2px solid #1f7a4d;outline-offset:5px;border-radius:3px}
.wl-edit a.ph:hover{outline:3px solid #1f7a4d;outline-offset:-3px}
.wl-edit a.ph.wl-on{outline:5px solid #1f7a4d;outline-offset:-5px}
.wl-edit a.clip:is(:hover,.wl-on)::after{content:"";position:absolute;inset:0;border-radius:inherit;box-shadow:inset 0 0 0 3px #1f7a4d}
.wl-edit a.clip.wl-on::after{box-shadow:inset 0 0 0 5px #1f7a4d}
`;

/** Put a newly made site where the one before it was scrolled to. */
export function settle(next: Window, last: Window) {
  if (last.scrollY > 2) {
    // The photo or day nearest to the top holds its place, so changes above it don't move the page.
    const near = [...last.document.querySelectorAll<HTMLElement>("a.ph[data-photo], article.day")]
      .map((e) => ({ e, top: e.getBoundingClientRect().top }))
      .sort((a, b) => Math.abs(a.top) - Math.abs(b.top));
    let to = last.scrollY;
    for (const { e, top } of near) {
      const twin = e.id ? next.document.getElementById(e.id) : next.document.querySelector(`a.ph[data-photo="${e.dataset.photo}"]`);
      if (!twin) continue;
      to = next.scrollY + twin.getBoundingClientRect().top - top;
      break;
    }
    next.scrollTo({ top: to, behavior: "instant" });
  }
  for (const strip of last.document.querySelectorAll<HTMLElement>(".day .strip"))
    next.document.getElementById(strip.closest(".day")!.id)?.querySelector(".strip")?.scrollTo({ left: strip.scrollLeft, behavior: "instant" });
}

/** The pictures on screen are there, or it has taken long enough. */
export function drawn(site: Window): Promise<unknown> {
  const here = [...site.document.images].filter((i) => {
    const box = i.getBoundingClientRect();
    return !i.complete && box.bottom > 0 && box.top < site.innerHeight;
  });
  const all = Promise.all([site.document.fonts.ready, ...here.map((i) => i.decode().catch(() => {}))]);
  return Promise.race([all, new Promise((r) => setTimeout(r, 1500))]);
}
