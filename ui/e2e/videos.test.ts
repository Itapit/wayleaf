// Videos beside the photos: their pictures, playing them, and one no browser plays.
import assert from "node:assert/strict";
import { chmodSync, existsSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { settled, start, type Running } from "./start.ts";

let app: Running;
// Plays the program that opens files on this computer.
const tools = mkdtempSync(join(tmpdir(), "wayleaf-tools-"));
const opened = join(tools, "opened");
const tile = (name: RegExp) => app.page.getByRole("button", { name }).and(app.page.locator("[data-at]"));
const viewer = () => app.page.getByRole("dialog", { name: "Photo" });
const video = () => viewer().locator("video");
const days = () => app.page.evaluate(async () => (await fetch("/api/gallery")).json());
const playing = () => app.page.waitForFunction(() => (document.querySelector<HTMLVideoElement>("dialog video")?.currentTime ?? 0) > 0.2);

/** A day of the gallery, by the photo that comes first in it. */
async function goTo(day: string) {
  const { page, address } = app;
  await page.goto("about:blank");
  await page.goto(`${address}/`);
  await page.locator("[data-at]").first().waitFor();
  const rail = page.getByRole("slider", { name: "Go to a day" });
  await rail.focus();
  for (;;) {
    const at = await rail.getAttribute("aria-valuetext");
    if (at === day) return;
    await page.keyboard.press("ArrowDown");
    await page.waitForFunction((was) => document.querySelector("[role=slider]")!.getAttribute("aria-valuetext") !== was, at);
  }
}

before(async () => {
  for (const name of ["xdg-open", "gio", "gnome-open", "kde-open", "wslview"]) {
    writeFileSync(join(tools, name), `#!/bin/sh\nfor last; do :; done\nprintf %s "$last" > "${opened}"\n`);
    chmodSync(join(tools, name), 0o755);
  }
  app = await start({ env: { PATH: `${tools}:${process.env.PATH}` } });
  await app.page.evaluate((path) => fetch("/api/library", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ path }) }), app.photos);
  await settled(app.page);
  await app.page.setViewportSize({ width: 1000, height: 700 });
});
after(() => app?.stop());

test("a video lies among the photos, with a picture that is drawn once", async () => {
  const { page } = app;
  await goTo("14 July 2026");
  const sea = tile(/^Video from 14 July 2026, 0:08$/);
  await sea.locator("img").waitFor();
  assert.equal(await sea.innerText(), "0:08");
  const shape = await sea.locator("img").evaluate(async (i: HTMLImageElement) => (await i.decode(), i.naturalWidth / i.naturalHeight));
  assert.ok(Math.abs(shape - 16 / 9) < 0.02, `${shape}`);
  await page.waitForFunction(async () => (await (await fetch("/api/gallery")).json()).flatMap((d: any) => d.videos ?? []).some((v: any) => v.drawn));

  // The next time it is there already.
  let drew = 0;
  page.on("request", (r) => r.url().includes("/picture") && drew++);
  await goTo("14 July 2026");
  await sea.locator("img").waitFor();
  assert.equal(drew, 0);
});

test("it plays from the drive, in parts, and the keyboard goes on to the next", async () => {
  const { page } = app;
  await tile(/^Video from 14 July 2026/).click();
  await playing();
  // The middle of it, without all that comes before.
  await video().evaluate((v: HTMLVideoElement) => new Promise((r) => (v.addEventListener("seeked", r, { once: true }), (v.currentTime = 6))));
  assert.ok((await video().evaluate((v: HTMLVideoElement) => v.currentTime)) >= 6);
  await viewer().getByText("0:08, 640 × 360").waitFor();
  await page.keyboard.press("Space");
  await page.waitForFunction(() => document.querySelector<HTMLVideoElement>("dialog video")!.paused);
  await viewer().getByText(/^14 July 2026\. Video \d+ of \d+ photos and videos\.$/).waitFor({ state: "attached" });
  await page.keyboard.press("ArrowRight");
  await viewer().locator(".picture img").waitFor();
  await page.keyboard.press("ArrowLeft");
  await playing();
  await page.goBack();
  await viewer().waitFor({ state: "detached" });
});

test("a video held upright is upright", async () => {
  await goTo("4 April 2026");
  const view = tile(/^Video from 4 April 2026, 0:06$/);
  await view.locator("img").waitFor();
  const { width, height } = (await view.boundingBox())!;
  assert.ok(height > width);
  await view.click();
  await playing();
  assert.deepEqual(await video().evaluate((v: HTMLVideoElement) => [v.videoWidth, v.videoHeight]), [360, 640]);
  await app.page.goBack();
});

test("one that the browser can't play opens in the computer's own player", async () => {
  const { page } = app;
  await goTo("16 July 2026");
  const old = tile(/^Video from 16 July 2026, 0:04$/);
  await old.click();
  await viewer().getByText("This browser can't play this video.").waitFor();
  await viewer().getByRole("button", { name: "Open in your video player" }).click();
  await page.getByText("Opened in your video player.").waitFor();
  for (let i = 0; i < 200 && !existsSync(opened); i++) await page.waitForTimeout(20);
  assert.equal(readFileSync(opened, "utf8"), join(app.photos, "2026", "07", "20260716_131500.avi"));
  await page.goBack();
  assert.equal(await old.locator("img").count(), 0);
});

test("a video that is gone says so", async () => {
  const { page } = app;
  await goTo("14 July 2026");
  await page.route("**/api/videos/*/file**", (route) => route.fulfill({ status: 404, json: { error: "That video isn't there any more" } }));
  await tile(/^Video from 14 July 2026/).click();
  await viewer().getByText("That video isn't there. Is the drive plugged in?").waitFor();
  assert.equal(await viewer().getByRole("button", { name: "Open in your video player" }).count(), 0);
  await page.unroute("**/api/videos/*/file**");
  await page.goBack();
  app.errors.splice(0, app.errors.length, ...app.errors.filter((e) => !e.includes("404")));
});

test("hearts, albums and trips take it", async () => {
  const { page } = app;
  await goTo("14 July 2026");
  const sea = tile(/^Video from 14 July 2026/);
  const at = Number(await sea.getAttribute("data-at"));
  await page.getByRole("button", { name: "Choose photos" }).click();
  await sea.click();
  await page.getByRole("button", { name: "Make a trip" }).click();
  await page.getByText("With 1 video. Your files stay where they are.").waitFor();
  await page.getByRole("button", { name: "Cancel" }).click();
  await page.locator(`[data-at="${at + 1}"]`).click();
  await page.getByRole("button", { name: "Make a trip" }).click();
  await page.getByText("With 2 photos and videos. Your files stay where they are.").waitFor();
  await page.getByRole("button", { name: "Cancel" }).click();
  await page.getByRole("button", { name: "Favourite" }).click();
  await page.getByText("Added 2 photos and videos to favourites.").waitFor();
  await page.getByRole("link", { name: "Albums" }).click();
  await page.getByRole("link", { name: /Favourites.*2 photos and videos/ }).click();
  await sea.locator("img").waitFor();
  assert.equal((await days()).flatMap((d: any) => d.videos ?? []).length, 3);
  assert.deepEqual(app.errors, []);
});
