// Looking at photos one by one, videos that play as they pass, and how far
// along the walk the page is.
(() => {
  const he = document.documentElement.lang === "he";
  // Set below, when there are videos: an open one makes the page's own wait.
  let waitForLarge = () => {};
  const links = [...document.querySelectorAll("a.ph")];
  if (links.length && "HTMLDialogElement" in window) {
    const box = document.createElement("dialog");
    box.setAttribute("aria-label", he ? "תמונה" : "Photo");
    const button = (name, label, path) =>
      `<button type="button" class="${name}" aria-label="${label}"><svg viewBox="0 0 24 24"><path d="${path}"/></svg></button>`;
    const left = "M15 5l-7 7 7 7";
    const right = "M9 5l7 7-7 7";
    box.innerHTML =
      '<img alt=""><video controls loop playsinline hidden></video><p dir="auto" aria-live="polite"></p>' +
      button("prev", he ? "התמונה הקודמת" : "Previous photo", he ? right : left) +
      button("next", he ? "התמונה הבאה" : "Next photo", he ? left : right) +
      button("shut", he ? "סגירה" : "Close", "M6 6l12 12M18 6L6 18");
    document.body.append(box);
    const [image, film, words, prev, next, shut] = ["img", "video", "p", ".prev", ".next", ".shut"].map((s) => box.querySelector(s));
    let at = 0;
    const firstButton = () => (prev.hidden ? (next.hidden ? shut : next) : prev);
    const isClip = (link) => link.classList.contains("clip");
    const quiet = () => {
      film.pause();
      film.removeAttribute("src");
      film.load();
    };
    const show = (to) => {
      if (to < 0 || to >= links.length) return;
      at = to;
      const small = links[at].querySelector("img");
      // What the page has already, until the big one is here.
      image.src = small.currentSrc || small.src;
      image.alt = small.alt;
      const fromFilm = document.activeElement === film;
      const clip = isClip(links[at]);
      image.hidden = clip;
      film.hidden = !clip;
      quiet();
      if (clip) {
        // Opening it is asking for its sound.
        film.poster = image.src;
        film.setAttribute("aria-label", links[at].getAttribute("aria-label"));
        film.src = links[at].href;
        film.play().catch(() => {});
      } else {
        const big = new Image();
        big.src = links[at].href;
        big.decode().then(() => links[at].href === big.src && (image.src = big.src), () => {});
      }
      const said = links[at].closest("figure").querySelector("figcaption");
      words.textContent = said ? said.textContent : "";
      const lost =
        fromFilm ||
        (at === 0 && document.activeElement === prev) ||
        (at === links.length - 1 && document.activeElement === next);
      prev.hidden = at === 0;
      next.hidden = at === links.length - 1;
      if (lost) firstButton().focus();
      if (links[at + 1] && !isClip(links[at + 1])) new Image().src = links[at + 1].href;
    };
    links.forEach((link, i) =>
      link.addEventListener("click", (e) => {
        if (e.ctrlKey || e.metaKey || e.shiftKey) return;
        e.preventDefault();
        waitForLarge(true);
        show(i);
        box.showModal();
        // Or a browser takes the video, even while it is hidden.
        firstButton().focus();
      }),
    );
    prev.addEventListener("click", () => show(at - 1));
    next.addEventListener("click", () => show(at + 1));
    shut.addEventListener("click", () => box.close());
    box.addEventListener("click", (e) => e.target === box && box.close());
    box.addEventListener("close", () => {
      quiet();
      waitForLarge(false);
      links[at].scrollIntoView({ block: "nearest" });
      links[at].focus({ preventScroll: true });
    });
    box.addEventListener("keydown", (e) => {
      if (e.key === "ArrowLeft") show(at + (he ? 1 : -1));
      if (e.key === "ArrowRight") show(at + (he ? -1 : 1));
    });
    let from = null;
    box.addEventListener("pointerdown", (e) => (from = e.isPrimary && !e.target.closest("button, video") ? [e.clientX, e.clientY] : null));
    box.addEventListener("pointerup", (e) => {
      if (!from) return;
      const [x, y] = [e.clientX - from[0], e.clientY - from[1]];
      from = null;
      if (Math.abs(x) > 50 && Math.abs(x) > Math.abs(y) * 1.5) show(at + (x < 0 ? 1 : -1) * (he ? -1 : 1));
    });
  }

  // Videos play without sound while they are on the screen, one at a time. Not
  // on a slow phone or line, nor for someone who asked for less movement: there
  // each waits for its button.
  const films = [...document.querySelectorAll(".film")];
  if (films.length) {
    const line = navigator.connection;
    let byHand =
      matchMedia("(prefers-reduced-motion: reduce)").matches ||
      (!!line && (line.saveData || /2g|3g/.test(line.effectiveType))) ||
      navigator.deviceMemory <= 2 ||
      navigator.hardwareConcurrency <= 2;
    let large = false;
    let now = null;
    const icons = { play: "M8 5.5v13l10.5-6.5z", pause: "M7 5h3.5v14H7zM13.5 5H17v14h-3.5z" };
    const all = films.map((place) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "mark";
      place.querySelector(".mark").replaceWith(button);
      // `wish`: what the person pressed, until it is off the screen.
      return { place, button, link: place.querySelector("a"), video: null, seen: 0, wish: null };
    });
    const mark = (f, on) => {
      f.place.classList.toggle("on", on);
      f.button.setAttribute("aria-label", on ? (he ? "השהיה" : "Pause") : he ? "ניגון" : "Play");
      f.button.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${on ? icons.pause : icons.play}"/></svg>`;
    };
    const leave = (f) => {
      clearTimeout(f.timer);
      if (!f.video) return;
      f.video.pause();
      f.video.removeAttribute("src");
      f.video.load();
      f.video.remove();
      f.video = null;
      mark(f, false);
    };
    const begin = (f) => {
      if (!f.video) {
        const video = document.createElement("video");
        f.video = video;
        video.muted = video.loop = video.playsInline = true;
        video.setAttribute("aria-hidden", "true");
        video.tabIndex = -1;
        // Over its first picture, and only once there is more to show.
        video.addEventListener("playing", () => f.video === video && !video.paused && (video.classList.add("there"), mark(f, true)));
        video.src = f.link.href;
        f.link.append(video);
        if (f.wish !== "play") f.timer = setTimeout(() => keepsUp(f, video), 4000);
      }
      f.video.play().catch(() => {});
    };
    // Nothing came yet, or many pictures were skipped: this phone is slow.
    const keepsUp = (f, video) => {
      if (f.video !== video || video.paused || document.hidden) return;
      const { droppedVideoFrames: lost, totalVideoFrames: whole } = video.getVideoPlaybackQuality?.() ?? {};
      if (video.currentTime > 0.5 && !(whole > 30 && lost / whole > 0.3)) return;
      byHand = true;
      turn();
    };
    const turn = () => {
      const may = all.filter((f) => f.seen > 0.5 && f.wish !== "pause" && (f.wish === "play" || !byHand));
      const next = large ? null : may.sort((a, b) => (b.wish === "play") - (a.wish === "play") || b.seen - a.seen)[0];
      // The one that plays goes on until it is hardly there.
      const stays = now && may.includes(now) && !large && next?.wish !== "play" ? now : next;
      if (now && now !== stays) {
        if (now.seen && now.video) {
          now.video.pause();
          mark(now, false);
        } else leave(now);
      }
      now = stays ?? null;
      if (now && (!now.video || now.video.paused)) begin(now);
    };
    const eye = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          const f = all.find((f) => f.place === e.target);
          // Of the film or of the screen, for one that is higher than that.
          f.seen = Math.max(e.intersectionRatio, e.rootBounds ? e.intersectionRect.height / e.rootBounds.height : 0);
          if (!f.seen) {
            f.wish = null;
            leave(f);
          }
        }
        turn();
      },
      { threshold: [0, 0.25, 0.51, 0.75, 1] },
    );
    for (const f of all) {
      mark(f, false);
      f.button.addEventListener("click", () => {
        const on = now === f && f.video && !f.video.paused;
        for (const other of all) if (other.wish === "play") other.wish = null;
        f.wish = on ? "pause" : "play";
        turn();
      });
      eye.observe(f.place);
    }
    waitForLarge = (open) => {
      large = open;
      turn();
    };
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
