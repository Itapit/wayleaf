// Previewing a trip site and the all-trips site, on a computer and a phone.
import assert from "node:assert/strict";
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

test("preview the site, on a computer and a phone", async () => {
  const { page } = app;
  await page.getByLabel("Title", { exact: true }).fill("By the sea");
  await page.getByRole("button", { name: "Preview" }).click();
  const site = page.frameLocator("main iframe");
  await site.getByRole("heading", { name: "By the sea" }).waitFor();
  assert.equal(await site.locator("article").count(), 3);
  await page.getByRole("button", { name: "Phone" }).click();
  assert.equal(await page.locator("main iframe").evaluate((f) => f.clientWidth), 390);
  await page.getByRole("button", { name: "Computer" }).click();
});

test("preview chooses the design by itself", async () => {
  const { page } = app;
  assert.equal(await page.getByRole("button", { name: "Page shape" }).count(), 0);
  assert.equal(await page.getByText(/page shape|template/i).count(), 0);
});

test("look through the photos with the keyboard", async () => {
  const { page } = app;
  const site = page.frameLocator("main iframe");
  await site.locator("a.ph").first().click();
  const box = site.getByRole("dialog");
  await box.waitFor();
  const first = await box.locator("img").getAttribute("src");
  await page.keyboard.press("ArrowRight");
  assert.notEqual(await box.locator("img").getAttribute("src"), first);
  await page.keyboard.press("Escape");
  await box.waitFor({ state: "hidden" });
});

test("preview home site without publishing or Vercel", async () => {
  const { page } = app;
  assert.equal(await page.getByRole("button", { name: /publish/i }).count(), 0);
  assert.doesNotMatch(await page.locator("body").innerText(), /vercel|publish/i);
  await page.goto(`${app.address}/preview`);
  await page.frameLocator("main iframe").getByRole("link", { name: /By the sea/ }).waitFor();
  assert.equal(await page.getByRole("button", { name: /publish/i }).count(), 0);
  assert.doesNotMatch(await page.locator("body").innerText(), /vercel|publish/i);
  assert.deepEqual(app.errors, []);
});
