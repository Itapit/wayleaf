// Choosing the photos the first time.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { start, type Running } from "./start.ts";

let app: Running;
before(async () => {
  app = await start({ fresh: true });
});
after(() => app?.stop());

test("a page opened while the folder is still opening stays open", async () => {
  const { page } = app;
  let answer = () => {};
  const held = new Promise<void>((r) => (answer = r));
  // The folder is open, and the page hears of it, before the answer comes.
  await page.route("**/api/library/samples", async (route) => {
    const opened = await page.request.post(`${app.address}/api/library`, { data: { path: app.photos } });
    await held;
    await route.fulfill({ response: opened });
  });
  await page.goto(`${app.address}/`);
  await page.getByRole("button", { name: "Try it with two sample trips" }).click();
  await page.getByRole("link", { name: "Trips" }).click();
  await page.getByRole("heading", { name: "Your trips" }).waitFor();
  const after = page.waitForResponse("**/api/found");
  answer();
  await after;
  await page.waitForTimeout(500);
  assert.equal(new URL(page.url()).pathname, "/trips");
});
