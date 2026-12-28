// Dragging a photo with mouse, pen or a long touch.
import type { TripPhoto } from "./api";
import type { Editing } from "./editing.svelte";
import { move, type Spot } from "./order";
import { photo } from "./app.svelte";

class Drag {
  id = $state<number | null>(null);
  over = $state<Spot | null>(null);
  /** A drag just ended: the click that follows isn't one. */
  moved = false;

  start(e: PointerEvent, editing: Editing, p: TripPhoto, day: number, index: number) {
    // Fingers scroll; on a touch screen photos move with the panel's buttons.
    if (e.button !== 0 || e.pointerType === "touch") return;
    this.moved = false;
    const [x0, y0] = [e.clientX, e.clientY];
    let ghost: HTMLImageElement | null = null;
    let last = { x: x0, y: y0 };
    let frame = 0;

    const list = (e.currentTarget as HTMLElement).closest("[data-scrolls]");
    const scroll = () => {
      const edge = 90;
      const box = list?.getBoundingClientRect() ?? { top: 0, bottom: innerHeight };
      const by = last.y < box.top + edge ? last.y - box.top - edge : last.y > box.bottom - edge ? last.y - box.bottom + edge : 0;
      if (by) {
        (list ?? window).scrollBy(0, by / 5);
        this.over = this.#at(last.x, last.y);
      }
      frame = requestAnimationFrame(scroll);
    };
    const go = (m: PointerEvent) => {
      last = { x: m.clientX, y: m.clientY };
      if (!ghost) {
        if (Math.hypot(m.clientX - x0, m.clientY - y0) < 7) return;
        this.moved = true;
        this.id = p.id;
        ghost = new Image();
        ghost.src = photo(p.id);
        ghost.style.cssText =
          "position:fixed;z-index:80;height:110px;border-radius:8px;pointer-events:none;box-shadow:0 10px 30px rgb(0 0 0/.35);left:0;top:0";
        document.body.append(ghost);
        document.body.style.cursor = "grabbing";
        frame = requestAnimationFrame(scroll);
      }
      ghost.style.transform = `translate(${m.clientX + 12}px, ${m.clientY + 12}px)`;
      this.over = this.#at(m.clientX, m.clientY);
    };
    const end = (drop: boolean) => {
      removeEventListener("pointermove", go);
      removeEventListener("pointerup", up);
      removeEventListener("pointercancel", cancel);
      removeEventListener("keydown", escape, true);
      cancelAnimationFrame(frame);
      ghost?.remove();
      document.body.style.cursor = "";
      if (drop && ghost && this.over) {
        move(editing.trip.days, { day, index }, this.over);
        editing.changed();
      }
      this.id = null;
      this.over = null;
      setTimeout(() => (this.moved = false), 0);
    };
    const up = () => end(true);
    const cancel = () => end(false);
    const escape = (k: KeyboardEvent) => k.key === "Escape" && end(false);
    addEventListener("pointermove", go);
    addEventListener("pointerup", up);
    addEventListener("pointercancel", cancel);
    addEventListener("keydown", escape, true);
  }

  #at(x: number, y: number): Spot | null {
    const under = document.elementFromPoint(x, y);
    const box = under?.closest<HTMLElement>("[data-day]");
    if (!box) return null;
    const day = Number(box.dataset.day);
    const on = under?.closest<HTMLElement>("[data-index]");
    if (on) {
      const r = on.getBoundingClientRect();
      return { day, index: Number(on.dataset.index) + (x > r.left + r.width / 2 ? 1 : 0) };
    }
    return { day, index: box.querySelectorAll("[data-index]").length };
  }
}

export const drag = new Drag();
