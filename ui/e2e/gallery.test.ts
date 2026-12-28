// The first page: all photos, one of them large, and a trip from chosen ones.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { start, type Running } from "./start.ts";

let app: Running;
const tiles = () => app.page.locator("[data-at]");
const at = (n: number) => app.page.locator(`[data-at="${n}"]`);

before(async () => {
  app = await start();
  await app.page.evaluate(async (path) => {
    const ask = async (at: string, body?: unknown) =>
      (await fetch(`/api/${at}`, { method: body ? "POST" : "GET", headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined })).json();
    await ask("library", { path });
    while ((await ask("state")).jobs.some((j: any) => j.state === "running")) await new Promise((r) => setTimeout(r, 200));
  }, app.photos);
  await app.page.setViewportSize({ width: 1000, height: 700 });
  await app.page.goto(`${app.address}/`);
  await tiles().first().waitFor();
});
after(() => app?.stop());

const newest = () => app.page.getByRole("heading", { name: "Photos, November 2026" }).waitFor();

test("only what is on screen is drawn, and a month is one press away", async () => {
  const { page } = app;
  await newest();
  assert.ok((await tiles().count()) < 80, "not all 200");
  const rail = page.getByRole("slider", { name: "Go to a month" });
  await rail.focus();
  await page.keyboard.press("End");
  await page.waitForFunction(() => document.querySelector("[role=slider]")!.getAttribute("aria-valuetext") !== "November 2026");
  await page.getByRole("heading", { name: `Photos, ${await rail.getAttribute("aria-valuetext")}` }).waitFor();
  await at(199).waitFor();
  await page.keyboard.press("Home");
  await newest();
});

test("one photo, the next by keyboard, and back to where it was", async () => {
  const { page } = app;
  await at(2).click();
  const viewer = page.getByRole("dialog", { name: "Photo" });
  await viewer.getByText(/Tel Aviv/).waitFor();
  await page.waitForFunction(() => document.querySelector<HTMLImageElement>("dialog .picture img")!.src.includes("/sharpest"));
  for (let i = 0; i < 40; i++) await page.keyboard.press("ArrowRight");
  await viewer.getByText("Photo 43 of 200 photos.").waitFor({ state: "attached" });
  await page.goBack();
  await viewer.waitFor({ state: "detached" });
  await page.waitForFunction(() => document.activeElement?.getAttribute("data-at") === "42");
  await page.keyboard.press("ArrowRight");
  await page.waitForFunction(() => document.activeElement?.getAttribute("data-at") === "43");
});

test("coming back from another page shows the same photos", async () => {
  const { page } = app;
  const deep = await page.evaluate(() => scrollY);
  assert.ok(deep > 500);
  await page.getByRole("link", { name: "People" }).click();
  await page.getByRole("heading", { name: "People" }).waitFor();
  await page.goBack();
  await tiles().first().waitFor();
  await page.waitForFunction((was) => Math.abs(scrollY - was) < 2, deep);
});

test("a month from the years", async () => {
  const { page } = app;
  await page.getByRole("button", { name: "Years" }).click();
  await page.getByRole("button", { name: /^July 2026, \d+ photos$/ }).click();
  await page.getByRole("heading", { name: "Photos, July 2026" }).waitFor();
  assert.equal(await page.getByRole("button", { name: "Days" }).getAttribute("aria-pressed"), "true");
});

test("choose photos and make a trip, which then shows on the photo", async () => {
  const { page } = app;
  await page.getByRole("button", { name: "Choose photos" }).click();
  // From July, where the page is. Shift takes all between.
  const first = Number(await page.evaluate(() => [...document.querySelectorAll<HTMLElement>("[data-at]")].find((e) => e.getBoundingClientRect().top > 80)!.dataset.at));
  await at(first).click();
  await at(first + 4).click({ modifiers: ["Shift"] });
  await page.getByText("5 chosen").waitFor();
  await at(first + 1).click();
  await page.getByText("4 chosen").waitFor();
  await page.getByRole("button", { name: "Make a trip" }).click();
  await page.getByLabel("Trip name").fill("Chosen by hand");
  await page.getByRole("button", { name: "Make trip" }).click();
  await page.waitForURL(/\/trip\//);
  assert.equal(await page.evaluate(async () => (await (await fetch(`/api/trips/${location.pathname.split("/").at(-1)}`)).json()).days.flatMap((d: any) => d.photos).length), 4);

  await page.getByRole("link", { name: "Photos" }).click();
  await at(first).click();
  await page.getByRole("dialog", { name: "Photo" }).getByRole("link", { name: "Chosen by hand" }).click();
  await page.waitForURL(/\/trip\//);
  assert.deepEqual(app.errors, []);
});
