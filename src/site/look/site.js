// Looking at photos one by one, and how far along the walk the page is.
(() => {
  const links = [...document.querySelectorAll("a.ph")];
  if (links.length && "HTMLDialogElement" in window) {
    const box = document.createElement("dialog");
    box.setAttribute("aria-label", "Photo");
    const button = (name, label, path) =>
      `<button type="button" class="${name}" aria-label="${label}"><svg viewBox="0 0 24 24"><path d="${path}"/></svg></button>`;
    box.innerHTML =
      '<img alt=""><p dir="auto" aria-live="polite"></p>' +
      button("prev", "Previous photo", "M15 5l-7 7 7 7") +
      button("next", "Next photo", "M9 5l7 7-7 7") +
      button("shut", "Close", "M6 6l12 12M18 6L6 18");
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
      prev.hidden = at === 0;
      next.hidden = at === links.length - 1;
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
      if (e.key === "ArrowLeft") show(at - 1);
      if (e.key === "ArrowRight") show(at + 1);
    });
    let from = null;
    box.addEventListener("pointerdown", (e) => (from = e.isPrimary && !e.target.closest("button") ? [e.clientX, e.clientY] : null));
    box.addEventListener("pointerup", (e) => {
      if (!from) return;
      const [x, y] = [e.clientX - from[0], e.clientY - from[1]];
      from = null;
      if (Math.abs(x) > 50 && Math.abs(x) > Math.abs(y) * 1.5) show(at + (x < 0 ? 1 : -1));
    });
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
