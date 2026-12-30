// Hearts and albums, from the photos and from one of them.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { start, type Running } from "./start.ts";

let app: Running;
const tiles = () => app.page.locator("[data-at]");
const at = (n: number) => app.page.locator(`[data-at="${n}"]`);
const button = (name: string | RegExp) => app.page.getByRole("button", { name, exact: true });
const nav = (name: string) => app.page.getByRole("navigation").getByRole("link", { name }).click();

before(async () => {
  app = await start();
  await app.page.evaluate(async (path) => {
    const ask = async (at: string, body?: unknown) =>
      (await fetch(`/api/${at}`, { method: body ? "POST" : "GET", headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined })).json();
    await ask("library", { path });
    while ((await ask("state")).jobs.some((j: any) => j.state === "running")) await new Promise((r) => setTimeout(r, 40));
  }, app.photos);
  await app.page.goto(`${app.address}/`);
  await tiles().first().waitFor();
});
after(() => app?.stop());

test("a heart on an open photo, and it stays open when the heart goes", async () => {
  const { page } = app;
  await at(1).click();
  const viewer = page.getByRole("dialog", { name: "Photo" });
  await viewer.getByRole("button", { name: "Favourite" }).click();
  await viewer.locator("[aria-label=Favourite][aria-pressed=true]").waitFor();
  await page.keyboard.press("ArrowRight");
  await viewer.locator("[aria-label=Favourite][aria-pressed=false]").waitFor();
  await page.keyboard.press("f");
  await viewer.locator("[aria-label=Favourite][aria-pressed=true]").waitFor();
  await page.keyboard.press("Escape");
  await page.locator("[data-at] .heart").nth(1).waitFor();

  await nav("Favourites");
  await page.getByRole("heading", { name: "Favourites" }).waitFor();
  await page.waitForFunction(() => document.querySelectorAll("[data-at]").length === 2);
  await at(0).click();
  await viewer.getByRole("button", { name: "Favourite" }).click();
  await viewer.locator("[aria-label=Favourite][aria-pressed=false]").waitFor();
  await page.waitForTimeout(400);
  assert.ok(await viewer.isVisible());
  await page.keyboard.press("Escape");
  await page.waitForFunction(() => document.querySelectorAll("[data-at]").length === 1);
});

test("chosen photos go in a new album, and it can be changed", async () => {
  const { page } = app;
  await nav("Photos");
  await button("Choose photos").click();
  await at(0).click();
  await at(3).click({ modifiers: ["Shift"] });
  await button("Add to album").click();
  await page.getByLabel("New album").fill("סבתא");
  await button("Create").click();
  await page.getByText(/Added 4 photos to/).waitFor();
  await button("Open").click();
  await page.getByRole("heading", { name: "סבתא" }).waitFor();
  await page.waitForFunction(() => document.querySelectorAll("[data-at]").length === 4);

  // Its cover.
  await button("Choose photos").click();
  await at(2).click();
  await button("Use as cover").click();
  await page.getByText("That is the album's cover now.").waitFor();
  const cover = await page.evaluate(async () => (await (await fetch(`/api/${location.pathname.slice(1)}`)).json()).cover);
  assert.ok((await at(2).locator("img").getAttribute("src"))!.includes(`/photos/${cover}/`));

  // One out, and back.
  await button("Choose photos").click();
  await at(0).click();
  await button("Take out").click();
  await page.waitForFunction(() => document.querySelectorAll("[data-at]").length === 3);
  await button("Undo").click();
  await page.waitForFunction(() => document.querySelectorAll("[data-at]").length === 4);

  await button("Edit album").click();
  await page.getByLabel("Album name").fill("Grandma");
  await button("Save").click();
  await page.getByRole("heading", { name: "Grandma" }).waitFor();
});

test("the open photo goes in an album, and says which it is in", async () => {
  const { page } = app;
  await nav("Photos");
  await at(6).click();
  const viewer = page.getByRole("dialog", { name: "Photo" });
  await viewer.getByRole("button", { name: "Add to album" }).click();
  await button(/Grandma/).click();
  await page.getByText(/Added 1 photo to/).waitFor();
  await viewer.getByRole("link", { name: "Grandma" }).click();
  await page.waitForFunction(() => document.querySelectorAll("[data-at]").length === 5);
});

test("an empty album says what to do, and deleting one leaves its photos", async () => {
  const { page } = app;
  await nav("Albums");
  await page.getByRole("link", { name: /Favourites 1 photo/ }).waitFor();
  await button("New album").click();
  await page.getByLabel("Album name").fill("Later");
  await button("Create album").click();
  await page.getByText(/No photos in it yet/).waitFor();
  await nav("Albums");
  await page.getByRole("link", { name: /Grandma 5 photos/ }).click();
  await button("Edit album").click();
  await button("Delete").click();
  await button("Delete album").click();
  await page.getByText(/Grandma. was deleted/).waitFor();
  await page.getByRole("link", { name: /Later/ }).waitFor();
  assert.equal(await page.getByRole("link", { name: /Grandma/ }).count(), 0);
  await nav("Photos");
  await page.getByText("203 photos and videos").waitFor();
  assert.deepEqual(app.errors, []);
});

test("photos chosen before a fresh start aren't chosen after it", async () => {
  const { page } = app;
  await button("Choose photos").click();
  await at(0).click();
  await page.getByText("1 chosen").waitFor();
  // The same numbers are other photos now.
  await page.evaluate(() => fetch("/api/library/fresh", { method: "POST", headers: { "content-type": "application/json" }, body: "{}" }));
  await page.getByText("1 chosen").waitFor({ state: "detached" });
  assert.deepEqual(app.errors, []);
});
