// Say which found trips are trips, split one and join it again.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { start, type Running } from "./start.ts";

let app: Running;

before(async () => {
  app = await start();
  await app.page.evaluate(async (path) => {
    const ask = async (at: string, body?: unknown) =>
      (await fetch(`/api/${at}`, { method: body ? "POST" : "GET", headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined })).json();
    await ask("library", { path });
    while ((await ask("state")).jobs.some((j: any) => j.state === "running")) await new Promise((r) => setTimeout(r, 200));
  }, app.photos);
  await app.page.goto(`${app.address}/trips`);
  await app.page.getByRole("heading", { name: "Are these trips?" }).waitFor();
});
after(() => app?.stop());

const trips = () => app.page.getByRole("button", { name: /^Make this trip/ });
const expect = (n: number) => app.page.waitForFunction((n) => document.querySelectorAll("[data-not]").length === n, n);

test("say no with the keyboard, undo it, and bring one back later", async () => {
  const { page } = app;
  await expect(2);
  await page.getByRole("button", { name: /^Not a trip/ }).first().focus();
  await page.keyboard.press("Enter");
  await expect(1);
  await page.getByRole("heading", { name: "Is this a trip?" }).waitFor();
  // The keyboard is at the next one.
  assert.match((await page.evaluate(() => document.activeElement?.getAttribute("aria-label"))) ?? "", /^Not a trip/);
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(2);

  await page.getByRole("button", { name: /^Not a trip/ }).first().click();
  await expect(1);
  await page.reload();
  await expect(1);
  await page.getByRole("button", { name: "Show the one that isn't a trip" }).click();
  await page.getByRole("button", { name: /^Bring back/ }).click();
  await expect(2);
});

test("split a trip at a day, and join it again", async () => {
  const { page } = app;
  await page.locator("li").filter({ hasText: "July 2026" }).first().getByRole("button", { name: /^Split or join/ }).click();
  const dialog = page.locator("dialog[open]");
  await dialog.getByRole("button", { name: /^Split here/ }).first().waitFor();
  assert.equal(await dialog.getByRole("button", { name: /^Split here/ }).count(), 6);
  await dialog.getByRole("button", { name: /^Split here, from Tuesday 14 July/ }).click();
  await expect(3);
  await page.getByText("14 to 17 July 2026").waitFor();

  await page.locator("li").filter({ hasText: "July 2026" }).first().getByRole("button", { name: /^Split or join/ }).click();
  await dialog.getByRole("button", { name: /^Join with/ }).click();
  await expect(2);
  await page.getByText("11 to 17 July 2026").waitFor();
  assert.equal(await trips().count(), 2);
  assert.deepEqual(app.errors, []);
});
