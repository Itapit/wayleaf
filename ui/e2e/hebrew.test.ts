// Hebrew sites: RTL lightbox labels, buttons, ArrowLeft/ArrowRight keys, and Hebrew home site.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { start, type Running } from "./start.ts";

let app: Running;
let hebrewTrip = "";
let englishTrip = "";

const api = (path: string, body?: unknown, method = "POST") =>
  app.page.evaluate(
    async ([path, body, method]) => {
      const r = await fetch(`/api/${path}`, {
        method: method as string,
        headers: body === null ? undefined : { "content-type": "application/json" },
        body: body === null ? undefined : JSON.stringify(body),
      });
      return r.json();
    },
    [path, body ?? null, method] as const,
  );

before(async () => {
  app = await start();
  await api("library", { path: app.photos });
  await app.page.evaluate(async () => {
    while ((await (await fetch("/api/state")).json()).jobs.some((j: any) => j.state === "running")) {
      await new Promise((r) => setTimeout(r, 200));
    }
  });
  const he = await api("trips", { start: "2026-07-11", end: "2026-07-12" });
  hebrewTrip = he.id;
  await api(
    `trips/${hebrewTrip}`,
    {
      rev: he.rev,
      title: "חופשה בים",
      subtitle: "יומיים של שקט",
      intro: "",
      cover: he.cover,
      days: he.days,
      tickets: he.tickets,
      map: he.map,
      searchable: he.searchable,
    },
    "PUT",
  );

  const en = await api("trips", { start: "2026-04-03", end: "2026-04-04" });
  englishTrip = en.id;
  await api(
    `trips/${englishTrip}`,
    {
      rev: en.rev,
      title: "Spring walk",
      subtitle: "Two days on foot",
      intro: "",
      cover: en.cover,
      days: en.days,
      tickets: en.tickets,
      map: en.map,
      searchable: en.searchable,
    },
    "PUT",
  );
});

after(() => app?.stop());

test("ArrowLeft goes to next photo on a Hebrew page and previous on an English page", async () => {
  const { page } = app;

  // Hebrew trip: ArrowLeft advances, ArrowRight goes back, labels and positions are RTL.
  await page.goto(`${app.address}/trip/${hebrewTrip}`);
  await page.getByRole("button", { name: "Full screen", exact: true }).click();
  const heSite = page.frameLocator("main iframe:not(.behind)");
  await heSite.getByRole("heading", { name: "חופשה בים" }).waitFor();
  const heLinks = heSite.locator("a.ph");
  const heFirstHref = await heLinks.nth(0).getAttribute("href");
  const heSecondHref = await heLinks.nth(1).getAttribute("href");

  await heLinks.nth(0).click();
  const heBox = heSite.getByRole("dialog", { name: "תמונה" });
  await heBox.waitFor();
  const nextBtn = heBox.getByRole("button", { name: "התמונה הבאה" });
  const closeBtn = heBox.getByRole("button", { name: "סגירה" });
  await nextBtn.waitFor();
  await closeBtn.waitFor();
  // Next button is on the left side of the screen in RTL.
  const nextPos = await nextBtn.boundingBox();
  assert.ok(nextPos && nextPos.x < 200, `expected RTL next button on the left, got ${nextPos?.x}`);

  await page.keyboard.press("ArrowLeft");
  await heSite.locator(`dialog img[src$="${heSecondHref}"], dialog img[src$="${heSecondHref?.replace(".webp", "-s.webp")}"]`).waitFor();
  const prevBtn = heBox.getByRole("button", { name: "התמונה הקודמת" });
  await prevBtn.waitFor();
  const prevPos = await prevBtn.boundingBox();
  assert.ok(prevPos && prevPos.x > 800, `expected RTL prev button on the right, got ${prevPos?.x}`);

  await page.keyboard.press("ArrowRight");
  await heSite.locator(`dialog img[src$="${heFirstHref}"], dialog img[src$="${heFirstHref?.replace(".webp", "-s.webp")}"]`).waitFor();
  await closeBtn.click();
  await heBox.waitFor({ state: "hidden" });

  // English trip: ArrowLeft goes to previous photo, ArrowRight goes to next.
  await page.goto(`${app.address}/trip/${englishTrip}`);
  await page.getByRole("button", { name: "Full screen", exact: true }).click();
  const enSite = page.frameLocator("main iframe:not(.behind)");
  await enSite.getByRole("heading", { name: "Spring walk" }).waitFor();
  const enLinks = enSite.locator("a.ph");
  const enFirstHref = await enLinks.nth(0).getAttribute("href");
  const enSecondHref = await enLinks.nth(1).getAttribute("href");

  await enLinks.nth(1).click();
  const enBox = enSite.getByRole("dialog", { name: "Photo" });
  await enBox.waitFor();
  await enBox.getByRole("button", { name: "Previous photo" }).waitFor();
  await enBox.getByRole("button", { name: "Close" }).waitFor();

  await page.keyboard.press("ArrowLeft");
  await enSite.locator(`dialog img[src$="${enFirstHref}"], dialog img[src$="${enFirstHref?.replace(".webp", "-s.webp")}"]`).waitFor();
  await page.keyboard.press("ArrowRight");
  await enSite.locator(`dialog img[src$="${enSecondHref}"], dialog img[src$="${enSecondHref?.replace(".webp", "-s.webp")}"]`).waitFor();
  await page.keyboard.press("Escape");
  await enBox.waitFor({ state: "hidden" });
});

test("home site speaks Hebrew when home_title is Hebrew", async () => {
  const { page } = app;
  await api("settings", { home_title: "הטיולים שלנו" }, "PUT");
  await page.goto(`${app.address}/trips/site`);
  const home = page.frameLocator("main iframe:not(.behind)");
  await home.getByRole("heading", { name: "הטיולים שלנו" }).waitFor();
  assert.equal(await home.locator("html").getAttribute("lang"), "he");
  assert.equal(await home.locator("html").getAttribute("dir"), "rtl");
  await home.getByText(/2 טיולים, \d+ תמונות/).waitFor();
  await home.getByRole("heading", { name: "איפה" }).waitFor();
  assert.deepEqual(app.errors, []);
});
