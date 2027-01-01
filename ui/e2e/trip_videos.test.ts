// Videos on a trip's site: playing by themselves or not, large with sound, and their part chosen beside the site.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import type { BrowserContextOptions, Page } from "playwright-core";
import { installFilm, settled, start, type Running } from "./start.ts";

let app: Running;
let trip = "";
const api = (path: string, body?: unknown, method = "POST") =>
  app.page.evaluate(
    async ([path, body, method]) => {
      const r = await fetch(`/api/${path}`, { method: method as string, headers: body === null ? undefined : { "content-type": "application/json" }, body: body === null ? undefined : JSON.stringify(body) });
      if (!r.ok) throw new Error(await r.text());
      return r.json();
    },
    [path, body ?? null, method] as const,
  );
const site = () => app.page.frameLocator("main iframe:not(.behind)");

/** The site by itself, on a computer or phone that is quick, or as said. */
async function visit(options: BrowserContextOptions, slow: "line" | null, look: (page: Page) => Promise<void>) {
  const context = await app.page.context().browser()!.newContext({ ...options, storageState: await app.page.context().storageState() });
  const page = await context.newPage();
  page.setDefaultTimeout(20_000);
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.addInitScript((slow) => {
    Object.defineProperty(navigator, "hardwareConcurrency", { value: 8 });
    Object.defineProperty(navigator, "connection", { value: { effectiveType: slow ? "3g" : "4g", saveData: false } });
  }, slow);
  await page.goto(`${app.address}/site/${trip}/site/index.html`);
  await look(page);
  assert.deepEqual(errors, []);
  await context.close();
}
const clip = (page: Page) => page.locator(".film").first();
const plays = (page: Page) => page.waitForFunction(() => (document.querySelector<HTMLVideoElement>(".film video")?.currentTime ?? 0) > 0.2);
const phone: BrowserContextOptions = { viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true };

before(async () => {
  app = await start();
  await api("library", { path: app.photos });
  await settled(app.page);
  trip = (await api("trips", { start: "2026-07-13", end: "2026-07-16" })).id;
});
after(() => app?.stop());

test("without what makes them small the site has the photos, and offers it", async () => {
  const { page } = app;
  await page.goto(`${app.address}/trip/${trip}`);
  await site().locator("article").first().waitFor({ timeout: 60_000 });
  assert.equal(await site().locator(".film").count(), 0);
  const offer = page.locator("section").filter({ has: page.getByRole("heading", { name: "Videos", exact: true }) });
  await offer.getByText(/To show 2 videos on the site/).waitFor();
  await page.getByRole("button", { name: /^Video 13:15|^Video \d\d:\d\d/ }).first().click();
  await page.getByText("Not on the site yet.").waitFor();
  await page.getByRole("button", { name: "Trip", exact: true }).click();
  await offer.getByRole("button", { name: "Not now" }).click();
  await offer.getByText("The site shows only the photos.").waitFor();

  installFilm(app.home);
  // Installed already: this only makes the sites again that lack theirs.
  await api("ai/install", { what: "film" });
  await site().locator(".film").nth(1).waitFor({ state: "attached", timeout: 60_000 });
  await offer.waitFor({ state: "detached" });
});

test("a video plays without sound while it is on the screen, and stops for good when asked", async () => {
  await visit(phone, null, async (page) => {
    assert.equal(await page.locator(".film video").count(), 0, "nothing loads before it is near");
    await clip(page).scrollIntoViewIfNeeded();
    await clip(page).evaluate((f) => f.scrollIntoView({ block: "center", behavior: "instant" }));
    await plays(page);
    const video = clip(page).locator("video");
    assert.deepEqual(await video.evaluate((v: HTMLVideoElement) => [v.muted, v.loop, v.playsInline]), [true, true, true]);
    const button = clip(page).getByRole("button", { name: "Pause" });
    const size = (await button.boundingBox())!;
    assert.ok(size.width >= 44 && size.height >= 44);
    await button.tap();
    await clip(page).getByRole("button", { name: "Play" }).waitFor();
    await page.evaluate(() => scrollBy({ top: 30, behavior: "instant" }));
    await page.waitForTimeout(300);
    assert.ok(await video.evaluate((v: HTMLVideoElement) => v.paused));
    // Out of sight it lets go of the file.
    await page.evaluate(() => scrollTo({ top: 0, behavior: "instant" }));
    await video.waitFor({ state: "detached" });
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 390);
  });
});

test("a tap opens it large, with sound", async () => {
  await visit(phone, null, async (page) => {
    await clip(page).evaluate((f) => f.scrollIntoView({ block: "center", behavior: "instant" }));
    await plays(page);
    await clip(page).locator("a").tap({ position: { x: 20, y: 60 } });
    const box = page.getByRole("dialog");
    await box.locator("video").waitFor();
    await page.waitForFunction(() => document.querySelector<HTMLVideoElement>("dialog video")!.currentTime > 0.2);
    assert.deepEqual(await box.locator("video").evaluate((v: HTMLVideoElement) => [v.muted, v.controls]), [false, true]);
    assert.ok(!(await box.locator("img").isVisible()));
    assert.ok(await page.evaluate(() => [...document.querySelectorAll<HTMLVideoElement>(".film video")].every((v) => v.paused)), "two at once");
    // On to the next one, and nothing goes on behind it.
    await box.getByRole("button", { name: "Previous photo" }).tap();
    await box.locator("img").waitFor();
    assert.ok(!(await box.locator("video").isVisible()));
    await box.getByRole("button", { name: "Close" }).tap();
    await box.waitFor({ state: "hidden" });
  });
});

test("on a slow line, or with less movement asked for, it waits to be pressed", async () => {
  const waits = async (page: Page) => {
    await clip(page).evaluate((f) => f.scrollIntoView({ block: "center", behavior: "instant" }));
    await page.waitForTimeout(700);
    assert.equal(await page.locator(".film video").count(), 0);
    await clip(page).getByRole("button", { name: "Play" }).click();
    await plays(page);
  };
  await Promise.all([visit(phone, "line", waits), visit({ reducedMotion: "reduce" }, null, waits)]);
});

test("the part that plays is chosen beside the site", async () => {
  const { page } = app;
  await page.goto(`${app.address}/trip/${trip}`);
  await site().locator(".film").first().waitFor();
  // Its own button plays it. The rest of it opens it at the side.
  await site().locator(".film .mark").first().click();
  assert.equal(await page.getByRole("slider", { name: "Starts at" }).count(), 0);
  await site().locator(".film a").first().click({ position: { x: 20, y: 60 } });
  const from = page.getByRole("slider", { name: "Starts at" });
  await from.waitFor();
  assert.equal(await page.getByRole("button", { name: "Crop" }).count(), 0);
  const marked = site().locator(".film a.wl-on");
  assert.match(await marked.evaluate((a) => getComputedStyle(a, "::after").boxShadow), /5px inset/, "which one it is shows over the video");
  const was = await site().locator(".film a").first().getAttribute("href");
  await from.fill("3000");
  await page.getByRole("slider", { name: "Ends at" }).fill("5000");
  await page.getByText("0:02 plays on the site.").waitFor();
  await page.waitForFunction((was) => {
    const now = document.querySelector<HTMLIFrameElement>("main iframe:not(.behind)")?.contentDocument?.querySelector(".film a")?.getAttribute("href");
    return now && now !== was;
  }, was);
  const seconds = await page.evaluate(async () => {
    const link = document.querySelector<HTMLIFrameElement>("main iframe:not(.behind)")!.contentDocument!.querySelector<HTMLAnchorElement>(".film a")!;
    const v = document.createElement("video");
    v.src = link.href;
    await new Promise((r) => (v.onloadedmetadata = r));
    return v.duration;
  });
  assert.ok(Math.abs(seconds - 2) < 0.2, `${seconds}`);

  await page.getByRole("button", { name: "Take out" }).click();
  await page.getByText("Taken out of the trip. The video itself stays.").waitFor();
  await page.waitForFunction(() => document.querySelector<HTMLIFrameElement>("main iframe:not(.behind)")?.contentDocument?.querySelectorAll(".film").length === 1);

  // And put back from that day's photos and videos.
  await page.getByRole("button", { name: "Trip", exact: true }).click();
  await page.locator('[data-day="1"]').getByRole("button", { name: "Add" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: /^Video from 1\d:05/ }).click();
  await dialog.getByRole("button", { name: "Done" }).click();
  await page.waitForFunction(() => document.querySelector<HTMLIFrameElement>("main iframe:not(.behind)")?.contentDocument?.querySelectorAll(".film").length === 2);
  assert.deepEqual(app.errors, []);
});
