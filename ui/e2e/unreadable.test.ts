// Broken photo viewer: shows privacy-safe reason and copyable details without paths or names.
import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { start, type Running } from "./start.ts";

let app: Running;
let badId = 0;

before(async () => {
  app = await start();
  const hebrew = join(app.photos, "2026", "12", "טיול");
  mkdirSync(hebrew, { recursive: true });
  writeFileSync(join(hebrew, "שבור.HEIC"), Buffer.alloc(2048, "X"));
  await app.page.evaluate(async (path) => {
    const ask = async (at: string, body?: unknown) =>
      (await fetch(`/api/${at}`, { method: body ? "POST" : "GET", headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined })).json();
    await ask("library", { path });
    while ((await ask("state")).jobs.some((j: any) => j.state === "running")) await new Promise((r) => setTimeout(r, 40));
  }, app.photos);
  badId = await app.page.evaluate(async () => {
    const days = await (await fetch("/api/gallery")).json();
    for (const d of days) {
      for (const id of d.ids) {
        const about = await (await fetch(`/api/photos/${id}/about`)).json();
        if (about.photo.path.endsWith(".HEIC")) return id;
      }
    }
    return 0;
  });
  assert.ok(badId > 0, "expected the broken HEIC photo in gallery");
});

after(() => app?.stop());

test("viewer shows safe copyable details when a photo cannot be shown", async () => {
  const { page } = app;
  await page.setViewportSize({ width: 1000, height: 700 });
  await page.goto(`${app.address}/#photo-${badId}`);
  const viewer = page.getByRole("dialog", { name: "Photo" });
  await viewer.getByText("This photo can't be shown.").waitFor();
  const reason = viewer.locator(".broken-reason");
  await reason.waitFor();
  const reasonText = (await reason.textContent())?.trim() ?? "";
  assert.ok(reasonText.length > 0, "expected a non-empty reason");
  assert.ok(!reasonText.includes("טיול") && !reasonText.includes("שבור"), `leaked Hebrew path in reason: ${reasonText}`);

  await viewer.getByRole("button", { name: "Show details" }).click();
  const details = viewer.locator(".broken-details");
  await details.waitFor();
  const detailsText = (await details.textContent()) ?? "";
  assert.ok(detailsText.includes("Wayleaf photo error (no names or places)"), detailsText);
  assert.ok(detailsText.includes("HEIC support: "), detailsText);
  assert.ok(detailsText.includes("File type: heic"), detailsText);
  assert.ok(!detailsText.includes("טיול") && !detailsText.includes("שבור"), `leaked Hebrew path in details: ${detailsText}`);

  await viewer.getByRole("button", { name: "Copy details" }).click();
  const unexpected = app.errors.filter((e) => !e.includes("status of 400 (Bad Request)"));
  assert.deepEqual(unexpected, []);
});
