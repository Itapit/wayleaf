// From an empty start to an edited trip, in a real browser.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { start, type Running } from "./start.ts";

let app: Running;
before(async () => void (app = await start({ fresh: true })));
after(() => app?.stop());

const titles = () => app.page.locator('[data-day="0"] [data-index] img').evaluateAll((all) => all.map((i) => (i as HTMLImageElement).src));

test("choose the photo folder", async () => {
  const { page, photos } = app;
  for (const name of ["/", ...photos.split("/").filter(Boolean)])
    await page.getByRole("listitem").getByRole("button", { name, exact: true }).click();
  await page.getByRole("button", { name: "Use “Photos”" }).click();
  // It opens on the photos.
  await page.locator("[data-at] img").first().waitFor();
  await page.getByRole("link", { name: "Trips" }).click();
  await page.getByRole("button", { name: /Make this trip/ }).first().waitFor();
  assert.equal(await page.getByRole("button", { name: /Make this trip/ }).count(), 2);
  // The scan ends by itself.
  await page.getByRole("button", { name: "Stop" }).waitFor({ state: "detached", timeout: 60_000 });
});

test("make the trek and add its track", async () => {
  const { page, gpx } = app;
  await page.locator("li").filter({ hasText: "April 2026" }).getByRole("button", { name: /Make this trip/ }).click();
  await page.getByLabel("Title", { exact: true }).waitFor();
  await page.getByRole("tab", { name: "Route and tickets" }).click();
  await page.locator('input[type="file"]').setInputFiles(gpx);
  await page.getByText(/^\d+\.\d km, up/).waitFor();
  await page.getByRole("tab", { name: "Story" }).click();
  assert.match(await page.getByLabel("Line under the title").inputValue(), /km on foot in Israel/);
});

test("drag a photo, undo it, do it again, and find it so after loading", async () => {
  const { page } = app;
  const before = await titles();
  const tiles = page.locator('[data-day="0"] [data-index]');
  // Away from the list's edge, where dragging scrolls.
  await tiles.first().evaluate((n) => n.scrollIntoView({ block: "center" }));
  const [first, last] = [await tiles.first().boundingBox(), await tiles.last().boundingBox()];
  await page.mouse.move(first!.x + 40, first!.y + 40);
  await page.mouse.down();
  await page.mouse.move(last!.x + last!.width / 2, last!.y + 40, { steps: 6 });
  await page.mouse.move(last!.x + last!.width - 8, last!.y + 40, { steps: 3 });
  await page.mouse.up();
  const moved = await titles();
  assert.deepEqual(moved, [...before.slice(1), before[0]]);
  // A drag isn't a click.
  assert.equal(await page.getByRole("button", { name: "Crop", exact: true }).count(), 0);
  await page.getByRole("button", { name: "Undo" }).click();
  assert.deepEqual(await titles(), before);
  await page.getByRole("button", { name: "Redo" }).click();
  await page.getByText("Saved", { exact: true }).waitFor();
  await page.reload();
  await tiles.first().waitFor();
  assert.deepEqual(await titles(), moved);
});

test("crop, caption and cover", async () => {
  const { page } = app;
  await page.locator('[data-day="1"] [data-index]').first().click();
  await page.getByRole("button", { name: "Crop", exact: true }).click();
  await page.getByRole("button", { name: "Square" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Crop", exact: true }).click();
  const box = await page.locator("aside .view").boundingBox();
  assert.ok(Math.abs(box!.width / box!.height - 1) < 0.05, "square at the side");
  await page.getByLabel("Caption").fill("בוקר במאהל");
  await page.getByRole("button", { name: "Make cover" }).click();
  await page.getByRole("button", { name: "This is the cover" }).waitFor();
  await page.getByText("Saved", { exact: true }).waitFor();
  await page.getByRole("button", { name: "Trip", exact: true }).click();
});

test("choose photos, a day fewer, a flight", async () => {
  const { page } = app;
  await page.locator('[data-day="0"]').getByRole("button", { name: "Add" }).click();
  const unused = page.getByRole("dialog").locator('button[aria-pressed="false"]');
  await unused.first().waitFor();
  const n = await unused.count();
  await unused.first().click();
  assert.equal(await unused.count(), n - 1);
  await page.getByRole("button", { name: "Done" }).click();

  await page.getByRole("button", { name: "3 to 6 April 2026" }).click();
  await page.getByLabel("Last day").fill("2026-04-05");
  await page.getByText(/chosen photos? and the words/).waitFor();
  await page.getByRole("button", { name: "Change dates" }).click();
  await page.getByRole("button", { name: "3 to 5 April 2026" }).waitFor();
  assert.equal(await page.locator("[data-day]").count(), 3);

  await page.getByRole("tab", { name: "Route and tickets" }).click();
  await page.getByRole("button", { name: "Flight" }).click();
  await page.getByLabel("From").fill("Tel Aviv");
  await page.getByLabel("To", { exact: true }).fill("Chania");
  await page.getByRole("button", { name: "Done" }).click();
  await page.getByText("Tel Aviv to Chania").waitFor();
});

test("editor has no style or page shape choices", async () => {
  const { page } = app;
  assert.equal(await page.getByRole("radiogroup", { name: "Style" }).count(), 0);
  assert.equal(await page.getByRole("radiogroup", { name: "Page shape" }).count(), 0);
  assert.equal(await page.getByText(/page shape|template/i).count(), 0);
});

test("delete the trip and bring it back", async () => {
  const { page } = app;
  await page.getByRole("tab", { name: "Story" }).click();
  await page.getByLabel("Line under the title").fill("Changed just before");
  await page.getByRole("tab", { name: "Route and tickets" }).click();
  await page.getByRole("button", { name: "Delete this trip" }).click();
  await page.getByRole("button", { name: "Bring it back" }).waitFor();
  await page.waitForTimeout(300);
  await page.getByRole("button", { name: "Bring it back" }).click();
  await page.locator('a[href^="/trip/"]').waitFor();
  assert.deepEqual(app.errors, []);
});
