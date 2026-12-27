// Looking at photos one by one, and how far along the walk the page is.
(() => {
  const he = document.documentElement.lang === "he";
  const links = [...document.querySelectorAll("a.ph")];
  if (links.length && "HTMLDialogElement" in window) {
    const box = document.createElement("dialog");
    box.setAttribute("aria-label", he ? "תמונה" : "Photo");
    const button = (name, label, path) =>
      `<button type="button" class="${name}" aria-label="${label}"><svg viewBox="0 0 24 24"><path d="${path}"/></svg></button>`;
    const left = "M15 5l-7 7 7 7";
    const right = "M9 5l7 7-7 7";
    box.innerHTML =
      '<img alt=""><p dir="auto" aria-live="polite"></p>' +
      button("prev", he ? "התמונה הקודמת" : "Previous photo", he ? right : left) +
      button("next", he ? "התמונה הבאה" : "Next photo", he ? left : right) +
      button("shut", he ? "סגירה" : "Close", "M6 6l12 12M18 6L6 18");
    document.body.append(box);
    const [image, words, prev, next, shut] = ["img", "p", ".prev", ".next", ".shut"].map((s) => box.querySelector(s));
    let at = 0;
    const show = (to) => {
      if (to < 0 || to >= links.length) return;
      at = to;
      const small = links[at].querySelector("img");
      // What the page has already, until the big one is here.
      image.src = small.currentSrc || small.src;
      image.alt = small.alt;
      const big = new Image();
      big.src = links[at].href;
      big.decode().then(() => links[at].href === big.src && (image.src = big.src), () => {});
      const said = links[at].parentElement.querySelector("figcaption");
      words.textContent = said ? said.textContent : "";
      const lost =
        (at === 0 && document.activeElement === prev) ||
        (at === links.length - 1 && document.activeElement === next);
      prev.hidden = at === 0;
      next.hidden = at === links.length - 1;
      if (lost) (prev.hidden ? (next.hidden ? shut : next) : prev).focus();
      if (links[at + 1]) new Image().src = links[at + 1].href;
    };
    links.forEach((link, i) =>
      link.addEventListener("click", (e) => {
        if (e.ctrlKey || e.metaKey || e.shiftKey) return;
        e.preventDefault();
        show(i);
        box.showModal();
      }),
    );
    prev.addEventListener("click", () => show(at - 1));
    next.addEventListener("click", () => show(at + 1));
    shut.addEventListener("click", () => box.close());
    box.addEventListener("click", (e) => e.target === box && box.close());
    box.addEventListener("close", () => {
      links[at].scrollIntoView({ block: "nearest" });
      links[at].focus({ preventScroll: true });
    });
    box.addEventListener("keydown", (e) => {
      if (e.key === "ArrowLeft") show(at + (he ? 1 : -1));
      if (e.key === "ArrowRight") show(at + (he ? -1 : 1));
    });
    let from = null;
    box.addEventListener("pointerdown", (e) => (from = e.isPrimary && !e.target.closest("button") ? [e.clientX, e.clientY] : null));
    box.addEventListener("pointerup", (e) => {
      if (!from) return;
      const [x, y] = [e.clientX - from[0], e.clientY - from[1]];
      from = null;
      if (Math.abs(x) > 50 && Math.abs(x) > Math.abs(y) * 1.5) show(at + (x < 0 ? 1 : -1) * (he ? -1 : 1));
    });
  }

  // Strips of photos: buttons for those who can't swipe.
  for (const strip of document.querySelectorAll(".strip")) {
    const bar = document.createElement("div");
    bar.className = "moves";
    const buttons = [
      [-1, he ? "הקודמות" : "Earlier photos", he ? "M9 5l7 7-7 7" : "M15 5l-7 7 7 7"],
      [1, he ? "הבאות" : "Later photos", he ? "M15 5l-7 7 7 7" : "M9 5l7 7-7 7"],
    ].map(([way, label, path]) => {
      const b = document.createElement("button");
      b.type = "button";
      b.setAttribute("aria-label", label);
      b.innerHTML = `<svg viewBox="0 0 24 24"><path d="${path}"/></svg>`;
      b.addEventListener("click", () => strip.scrollBy({ left: way * (he ? -1 : 1) * strip.clientWidth * 0.8, behavior: "smooth" }));
      bar.append(b);
      return b;
    });
    strip.after(bar);
    const look = () => {
      const [gone, all] = [Math.abs(strip.scrollLeft), strip.scrollWidth - strip.clientWidth];
      bar.hidden = all < 8;
      buttons[0].disabled = gone < 4;
      buttons[1].disabled = gone > all - 4;
    };
    strip.addEventListener("scroll", look, { passive: true });
    new ResizeObserver(look).observe(strip);
  }

  // The map that follows: a ring on the day being read, kept in view.
  const sheet = document.querySelector(".sheet");
  const here = sheet?.querySelector(".here");
  if (here) {
    const map = sheet.querySelector(".map");
    const days = [...document.querySelectorAll(".day")];
    let waiting = false;
    const follow = () => {
      waiting = false;
      const now = days.filter((d) => d.getBoundingClientRect().top < innerHeight * 0.6).pop();
      // A day without a place leaves the map where it was.
      const at = now && days.slice(0, days.indexOf(now) + 1).filter((d) => d.dataset.x).pop();
      here.hidden = !now?.dataset.x;
      const [x, y] = at ? [+at.dataset.x, +at.dataset.y] : [50, 50];
      if (!here.hidden) here.style.cssText = `left:${x}%;top:${y}%`;
      for (const r of map.querySelectorAll(".route")) r.classList.toggle("now", !!now && r.dataset.day === now.dataset.day);
      const slide = (at, whole, seen) => {
        const spare = Math.max(0, (whole - seen) / 2);
        return Math.max(-spare, Math.min(spare, whole / 2 - (at / 100) * whole));
      };
      map.style.transform = `translate(${slide(x, map.offsetWidth, sheet.clientWidth)}px,${slide(y, map.offsetHeight, sheet.clientHeight)}px)`;
    };
    const soon = () => waiting || ((waiting = true), requestAnimationFrame(follow));
    addEventListener("scroll", soon, { passive: true });
    addEventListener("resize", soon);
    follow();
  }

  const hill = document.querySelector(".hill");
  if (!hill) return;
  const stages = [...hill.querySelectorAll("a")].map((a) => ({ a, day: document.getElementById("day-" + a.dataset.day), from: +a.dataset.from, wide: +a.dataset.wide }));
  let waiting = false;
  const move = () => {
    waiting = false;
    const line = innerHeight * 0.45;
    let way = 0;
    let now = null;
    for (const s of stages) {
      const box = s.day.getBoundingClientRect();
      const done = Math.min(1, Math.max(0, (line - box.top) / box.height));
      if (done > 0) [way, now] = [s.from + s.wide * done, s];
    }
    hill.style.setProperty("--at", way + "%");
    for (const s of stages) s === now ? s.a.setAttribute("aria-current", "true") : s.a.removeAttribute("aria-current");
  };
  const soon = () => waiting || ((waiting = true), requestAnimationFrame(move));
  addEventListener("scroll", soon, { passive: true });
  addEventListener("resize", soon);
  move();
})();
