// Photos without a date of their own are under "No date", with a hint from their folder.
import assert from "node:assert/strict";
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { start, type Running } from "./start.ts";

let app: Running;

/** The photo without what the camera wrote into it. */
function bare(jpeg: Buffer): Buffer {
  const kept = [jpeg.subarray(0, 2)];
  let at = 2;
  while (jpeg[at] === 0xff && jpeg[at + 1] !== 0xda) {
    const next = at + 2 + jpeg.readUInt16BE(at + 2);
    if (jpeg[at + 1] !== 0xe1) kept.push(jpeg.subarray(at, next));
    at = next;
  }
  return Buffer.concat([...kept, jpeg.subarray(at)]);
}

before(async () => {
  app = await start();
  const july = join(app.photos, "2026", "07");
  const [one, two] = readdirSync(july).filter((f) => f.endsWith(".jpg")).sort();
  for (const [folder, from] of [["2019/08", one!], ["Scans", two!]] as const) {
    mkdirSync(join(app.photos, folder), { recursive: true });
    writeFileSync(join(app.photos, folder, "old.jpg"), bare(readFileSync(join(july, from))));
  }
  await app.page.evaluate(async (path) => {
    const ask = async (at: string, body?: unknown) =>
      (await fetch(`/api/${at}`, { method: body ? "POST" : "GET", headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined })).json();
    await ask("library", { path });
    while ((await ask("state")).jobs.some((j: any) => j.state === "running")) await new Promise((r) => setTimeout(r, 200));
  }, app.photos);
});
after(() => app?.stop());

test("a copied photo has no date, and its folder's month is offered first", async () => {
  const { page } = app;
  await page.goto(`${app.address}/photos`);
  await page.locator("dl.stats div", { hasText: "No date" }).getByText("2", { exact: true }).waitFor();

  await page.goto(`${app.address}/trips`);
  await page.getByRole("button", { name: "New trip" }).click();
  await page.getByLabel("Trip name").fill("An old summer");
  await page.getByRole("button", { name: "Create trip" }).click();
  await page.getByRole("button", { name: "Choose from your photos" }).click();
  await page.getByRole("tab", { name: "No date (2)" }).click();
  const dialog = page.locator("dialog[open]");
  await dialog.getByText("No date", { exact: true }).waitFor();
  await dialog.locator(".grid button", { hasText: "Maybe Aug 2019" }).click();
  assert.equal(await dialog.locator("input[type='date']").inputValue(), "2019-08-01");
  await dialog.locator("input[type='date']").fill("2019-08-14");
  await dialog.getByRole("button", { name: "Add 1 photo" }).click();
  await page.locator("section.day").getByText("Wednesday 14 August").waitFor();
  assert.deepEqual(app.errors, []);
});
