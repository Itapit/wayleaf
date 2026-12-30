// Make a trip yourself, choose existing photos (including from "No date"), and
// add new photos safely into the library without ever saying "Upload".
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { after, before, test } from "node:test";
import { start, type Running } from "./start.ts";

let app: Running;

before(async () => {
  app = await start();
  await app.page.evaluate(async (path) => {
    const ask = async (at: string, body?: unknown) =>
      (await fetch(`/api/${at}`, { method: body ? "POST" : "GET", headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined })).json();
    await ask("library", { path });
    while ((await ask("state")).jobs.some((j: any) => j.state === "running")) await new Promise((r) => setTimeout(r, 40));
  }, app.photos);
  await app.page.goto(`${app.address}/trips`);
});
after(() => app?.stop());

test("create a named trip, pick an undated photo, and add new + duplicate files", async () => {
  const { page, photos, home } = app;

  // Mark one photo as undated so the "No date" list has an item to pick.
  const dbPath = join(photos, ".photovault", "photovault.db");
  const db = new DatabaseSync(dbPath);
  const undated = db.prepare("SELECT id, file_path FROM photos WHERE media_type = 'photo' ORDER BY id LIMIT 1").get() as { id: number; file_path: string };
  db.prepare("UPDATE photos SET date_taken = NULL WHERE id = ?").run(undated.id);
  db.close();

  // Click "New trip" on the first page and give only a name.
  await page.getByRole("button", { name: "New trip" }).click();
  await page.getByLabel("Trip name").fill("My Galilee Story");
  await page.getByRole("button", { name: "Create trip" }).click();
  await page.getByRole("heading", { name: "Start adding photos" }).waitFor();
  assert.equal(await page.getByText(/\bupload\b/i).count(), 0);

  // Choose an undated photo already in Wayleaf from the "No date" tab.
  await page.getByRole("button", { name: "Choose from your photos" }).click();
  await page.getByRole("tab", { name: /No date/ }).click();
  await page.locator("dialog[open] .grid button").first().click();
  await page.locator("dialog[open] input[type='date']").fill("2026-04-04");
  await page.getByRole("button", { name: /Add 1 photo/ }).click();
  await page.locator("section.day").first().waitFor();
  assert.equal(await page.locator("section.day .photo").count(), 1);

  // Prepare 2 files to add via "Add photos":
  // 1) An exact copy of an existing library photo (should be reused, NOT copied).
  // 2) A brand-new JPEG with slightly modified trailing bytes and no EXIF date.
  const existingDiskPath = join(photos, undated.file_path);
  const existingBytes = readFileSync(existingDiskPath);
  const dupFile = join(home, "already_there_renamed.jpg");
  writeFileSync(dupFile, existingBytes);

  // Pick a second existing JPEG and append a JPEG comment byte? Even simpler: take another
  // sample JPEG, strip nothing, and append a benign byte after EOI so its content hash is new
  // while remaining a valid JPEG, and give it a filename date so one is dated and one is undated.
  const newDated = join(home, "IMG_20260720_120000.jpg");
  writeFileSync(newDated, Buffer.concat([existingBytes, Buffer.from("wayleaf-test-new-1")]));

  const countAll = (dir: string): number =>
    readdirSync(dir, { recursive: true, withFileTypes: true }).filter((e) => e.isFile() && !e.parentPath.includes(".photovault")).length;
  const beforeFiles = countAll(photos);

  await page.getByRole("button", { name: "Add photos" }).click();
  assert.equal(await page.getByText(/\bupload\b/i).count(), 0);
  await page.locator("dialog[open] input[type='file']").setInputFiles([dupFile, newDated]);
  await page.getByText(/1 new photo/).waitFor();
  await page.getByText(/1 photo already in your folder will be reused/).waitFor();
  await page.locator("dialog[open]").getByRole("button", { name: /Add 2 photos/ }).click();

  // Wait for background import job to finish and attach the new photo.
  await page.evaluate(async () => {
    for (let i = 0; i < 1500; i++) {
      const s = await (await fetch("/api/state")).json();
      if (s.jobs.some((j: any) => j.kind === "import" && j.state === "done")) return;
      await new Promise((r) => setTimeout(r, 40));
    }
    throw new Error("import job did not finish");
  });

  // Editor refreshes with the newly added photo on its EXIF date.
  await page.locator("section.day .photo").nth(1).waitFor();
  assert.equal(await page.locator("section.day .photo").count(), 2);
  // Only the 1 new photo was copied into the photo folder; the duplicate was NOT copied.
  assert.equal(countAll(photos), beforeFiles + 1);
  assert.deepEqual(app.errors, []);
});

test("says why a file is left out, and keeps the photos that work", async () => {
  const { page, photos, home } = app;
  const some = readdirSync(join(photos, "2026", "04")).find((f) => f.endsWith(".jpg"))!;
  const good = join(home, "IMG_20260405_101500.jpg");
  writeFileSync(good, Buffer.concat([readFileSync(join(photos, "2026", "04", some)), Buffer.from("wayleaf-test-new-2")]));
  const lost = join(home, "IMG_20260405_101600.jpg");
  writeFileSync(lost, Buffer.concat([readFileSync(good), Buffer.from("3")]));
  const [notes, empty] = [join(home, "notes.txt"), join(home, "empty.jpg")];
  writeFileSync(notes, "words");
  writeFileSync(empty, "");

  const before = await page.locator("section.day .photo").count();
  await page.getByRole("button", { name: "Add photos" }).click();
  const dialog = page.locator("dialog[open]");
  await dialog.locator("input[type='file']").setInputFiles([good, lost, notes, empty]);
  await dialog.getByText("2 files left out:").waitFor();
  await dialog.getByText("notes.txt is not a supported photo file").waitFor();
  await dialog.getByText("empty.jpg is empty").waitFor();

  // One of the two goes missing before it is copied.
  const staging = join(home, "WayleafData", "staging");
  const kept = readdirSync(staging, { recursive: true }).map(String).find((f) => f.endsWith("101600.jpg"))!;
  rmSync(join(staging, kept));
  await dialog.getByRole("button", { name: "Add 2 photos" }).click();
  await page.getByText("1 photo added, 1 left out. IMG_20260405_101600.jpg could not be copied.").waitFor();
  await page.waitForFunction((n) => document.querySelectorAll("section.day .photo").length === n, before + 1);
  assert.ok(existsSync(join(photos, "2026", "04", "IMG_20260405_101500.jpg")));
  // The refused files answer with an error, and the browser notes each one.
  assert.deepEqual(app.errors.filter((e) => !e.includes("400 (Bad Request)")), []);
});
