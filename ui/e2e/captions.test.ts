// Captions from facts, and the screens that keep Claude out until asked in.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { start, type Running } from "./start.ts";

let app: Running;
let trip = "";
const api = (path: string, body?: unknown, method = "POST") =>
  app.page.evaluate(
    async ([path, body, method]) => {
      const r = await fetch(`/api/${path}`, { method: method as string, headers: { "content-type": "application/json" }, body: body === null ? undefined : JSON.stringify(body) });
      return r.json();
    },
    [path, body ?? null, method] as const,
  );

before(async () => {
  // Claude is put away; these screens are kept working for when it is back.
  app = await start({ WAYLEAF_CLAUDE: "on" });
  await api("library", { path: app.photos });
  await app.page.evaluate(async () => {
    while ((await (await fetch("/api/state")).json()).jobs.some((j: any) => j.state === "running")) await new Promise((r) => setTimeout(r, 200));
  });
  trip = (await api("trips", { start: "2026-07-11", end: "2026-07-13" })).id;
  await app.page.goto(`${app.address}/trip/${trip}`);
});
after(() => app?.stop());

test("fill in places and times", async () => {
  const { page } = app;
  await page.getByRole("button", { name: /Fill in places and times|Write them on this computer/ }).waitFor();
  await page.getByRole("button", { name: "Fill in places and times" }).click();
  await page.locator(".caption").filter({ hasText: "Chania" }).first().waitFor();
});

test("steer one photo's caption from the photo panel without overwriting your own words", async () => {
  const { page } = app;
  // Click the first photo to open the photo panel.
  await page.locator('[data-day="0"] [data-index]').first().click();
  const box = page.getByLabel("Caption");
  await box.waitFor();

  // Clear any existing caption so the single-photo button offers to fill it in.
  await box.fill("");
  await page.getByRole("button", { name: "Fill in place and time" }).click();
  await page.getByRole("button", { name: "Fill in again" }).waitFor();
  const filled = await box.inputValue();
  assert.ok(filled.includes("Chania"), `expected Chania in "${filled}"`);

  // Writing your own words hides the regenerate button so they stay safe.
  await box.fill("Our morning coffee");
  await page.getByRole("button", { name: /Fill in/ }).waitFor({ state: "hidden" });

  // Return to the trip panel for subsequent tests.
  await page.getByRole("button", { name: "Trip" }).click();
});

test("Claude is off, and then sees nothing that wasn't approved", async () => {
  const { page } = app;
  const box = page.getByLabel(/Let Claude help with this trip/);
  assert.equal(await box.isChecked(), false);
  await box.click();
  await page.getByRole("link", { name: "Add your Claude key" }).click();
  await page.getByLabel("Claude key").fill("sk-test");
  await page.getByLabel("Claude key").press("Enter");
  await page.getByText("Added").waitFor();
  await page.goBack();
  await page.getByRole("button", { name: "Choose what Claude may see" }).click();
  await page.getByText("Nothing approved yet").waitFor();
  assert.ok(await page.getByRole("button", { name: /^Send/ }).isDisabled());
  await page.getByRole("dialog").locator('button[aria-pressed="false"]').first().click();
  await page.getByText("1 photo approved").waitFor();
  await page.getByRole("button", { name: "Close" }).last().click();
  await box.click();
  await page.getByRole("button", { name: "Choose what Claude may see" }).waitFor({ state: "hidden" });
  const now = await api(`trips/${trip}`, undefined, "GET");
  assert.deepEqual(now.external, { allowed: false, approved: [] });
  assert.deepEqual(app.errors, []);
});
