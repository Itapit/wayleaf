// A trip opens as its finished site, and is changed beside it.
import assert from "node:assert/strict";
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { start, type Running } from "./start.ts";

let app: Running;
let trip = "";

before(async () => {
  app = await start();
  trip = await app.page.evaluate(async (path) => {
    const ask = async (at: string, body?: unknown) =>
      (await fetch(`/api/${at}`, { method: body ? "POST" : "GET", headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined })).json();
    await ask("library", { path });
    while ((await ask("state")).jobs.some((j: any) => j.state === "running")) await new Promise((r) => setTimeout(r, 200));
    return (await ask("trips", { start: "2026-07-11", end: "2026-07-13" })).id;
  }, app.photos);
  await app.page.goto(`${app.address}/trip/${trip}`);
});
after(async () => {
  await app?.stop();
});

const site = () => app.page.frameLocator("main iframe:not(.behind)");
const scrolled = () => app.page.evaluate(() => document.querySelector<HTMLIFrameElement>("main iframe:not(.behind)")!.contentWindow!.scrollY);
const field = (name: string) => app.page.getByLabel(name, { exact: true });

test("the site is made and shown without asking", async () => {
  const { page } = app;
  await site().locator("article").nth(2).waitFor({ timeout: 60_000 });
  assert.equal(await site().locator("article").count(), 3);
  assert.doesNotMatch(await page.locator("body").innerText(), /preview|page shape|template|publish|vercel/i);
  assert.equal(await page.getByRole("button", { name: "Phone" }).count(), 0);
});

test("a change is on the site by itself, without a jump", async () => {
  const { page } = app;
  await field("Title").fill("By the sea");
  await site().getByRole("heading", { name: "By the sea" }).waitFor();

  await site().locator("article").nth(1).evaluate((n) => n.scrollIntoView({ behavior: "instant" }));
  const before = await scrolled();
  assert.ok(before > 300);
  // Words above it make the page longer: the day in view stays where it is.
  const top = () => site().locator("article").nth(1).evaluate((n) => Math.round(n.getBoundingClientRect().top));
  const at = await top();
  await field("Opening words").fill("One line\nand another\nand a third");
  await site().getByText("and a third").waitFor({ state: "attached" });
  assert.ok(Math.abs((await top()) - at) <= 2, `${at} became ${await top()}`);
  assert.ok((await scrolled()) > before);
  await page.getByRole("button", { name: "Undo" }).click();
  await site().getByText("and a third").waitFor({ state: "detached" });
  assert.equal(await field("Opening words").inputValue(), "");
});

test("a site that is still loading keeps its files until it is there", async () => {
  const { page } = app;
  let loading = 0;
  const early: string[] = [];
  const watch = (r: { method(): string; url(): string }) => {
    if (r.method() === "POST" && r.url().endsWith(`/trips/${trip}/site`) && loading) early.push(r.url());
  };
  page.on("request", watch);
  await page.route("**/site/assets/style-*.css", async (route) => {
    loading += 1;
    await new Promise((r) => setTimeout(r, 2500));
    await route.continue();
    loading -= 1;
  });
  await field("Line under the title").fill("First");
  while (!loading) await page.waitForTimeout(50);
  // Another change while the site with the first one is on its way.
  await field("Line under the title").fill("Second");
  await site().getByText("Second", { exact: true }).waitFor();
  await page.unroute("**/site/assets/style-*.css");
  page.off("request", watch);
  assert.deepEqual(early, []);
});

test("clicking the site opens what was clicked at the side", async () => {
  const { page } = app;
  const second = site().locator("a.ph").nth(1);
  const id = await second.getAttribute("data-photo");
  await second.click();
  await field("Caption").fill("Boats at rest");
  assert.equal(await site().getByRole("dialog").count(), 0, "it doesn't open large while editing");
  await site().locator("figcaption", { hasText: "Boats at rest" }).first().waitFor({ state: "attached" });
  assert.equal(await site().locator("a.wl-on").getAttribute("data-photo"), id);

  await site().locator("h1").click();
  assert.equal(await page.evaluate(() => (document.activeElement as HTMLElement).dataset.word), "title");
  await site().locator("article .date").nth(2).click();
  assert.equal(await page.evaluate(() => (document.activeElement as HTMLElement).dataset.word), "day-3-title");
  await site().locator(".map").click({ position: { x: 5, y: 5 } });
  await page.getByRole("heading", { name: "Flights and tickets" }).waitFor();
  await page.getByRole("tab", { name: "Story" }).click();
});

test("full screen shows the site alone, and Escape comes back", async () => {
  const { page } = app;
  await page.getByRole("button", { name: "Full screen", exact: true }).click();
  await page.getByRole("button", { name: "Close full screen" }).waitFor();
  const wide = await page.locator("main iframe").evaluate((f) => [f.clientWidth, innerWidth]);
  assert.equal(wide[0], wide[1]);

  // There it is the site as it is: photos open large, and Escape closes that first.
  await site().locator("a.ph").first().click();
  const box = site().getByRole("dialog");
  await box.waitFor();
  const first = await box.locator("img").getAttribute("src");
  await page.keyboard.press("ArrowRight");
  assert.notEqual(await box.locator("img").getAttribute("src"), first);
  await page.keyboard.press("Escape");
  await box.waitFor({ state: "hidden" });
  await page.getByRole("button", { name: "Close full screen" }).waitFor();
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Close full screen" }).waitFor({ state: "detached" });
  await field("Title").waitFor();
});

test("a site from an older Wayleaf, or one that was deleted, is made again", async () => {
  const { page } = app;
  const folder = join(app.home, "Trips", trip, "site");
  const file = join(folder, "index.html");
  writeFileSync(file, readFileSync(file, "utf8").replaceAll(/ data-photo="\d+"/g, ""));
  await page.goto(`${app.address}/preview/${trip}`);
  await site().locator("a.ph[data-photo]").first().waitFor();
  rmSync(folder, { recursive: true });
  // The browser says that the page wasn't there.
  const before = app.errors.length;
  await page.reload();
  await site().getByRole("heading", { name: "By the sea" }).waitFor();
  app.errors.splice(before);
});

test("on a phone the site comes first, and Edit opens the rest", async () => {
  const { page } = app;
  await page.setViewportSize({ width: 390, height: 844 });
  await field("Title").waitFor({ state: "hidden" });
  await page.getByRole("button", { name: "Edit", exact: true }).click();
  await field("Title").waitFor();
  await page.locator("aside").getByRole("button", { name: "Close" }).click();
  await field("Title").waitFor({ state: "hidden" });
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 390);
  await page.setViewportSize({ width: 1360, height: 900 });
});

test("the site with all trips", async () => {
  const { page } = app;
  await page.goto(`${app.address}/trips/site`);
  await site().getByRole("link", { name: /By the sea/ }).waitFor();
  assert.doesNotMatch(await page.locator("body").innerText(), /preview|vercel|publish/i);
  assert.deepEqual(app.errors, []);
});
