// The "Your photos" page: stats, navigation back, plain copy, and rereading safely.
import assert from "node:assert/strict";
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
  await app.page.goto(`${app.address}/`);
});
after(() => app?.stop());

test("open Your photos from the count, inspect stats, visit folder picker, and come back", async () => {
  const { page } = app;
  await page.getByRole("link", { name: /photos/ }).click();
  await page.getByRole("heading", { name: "Your photos" }).waitFor();
  await page.getByText("Last looked").waitFor();
  await page.getByText("No date").waitFor();
  await page.getByText("No place").waitFor();
  // Plain words only: no internal jargon.
  assert.equal(await page.getByText(/\b(Smriti|index|indexed|scan|scanning)\b/i).count(), 0);

  // Choose another folder has a consistent way back at the top.
  await page.getByRole("link", { name: "Choose another folder" }).click();
  await page.getByRole("heading", { name: "Where are your photos?" }).waitFor();
  await page.getByRole("link", { name: "Your photos" }).click();
  await page.getByRole("heading", { name: "Your photos" }).waitFor();

  // Back to Trips in one click.
  await page.getByRole("link", { name: "Trips" }).click();
  await page.getByRole("heading", { name: /Are these trips/ }).waitFor();
});

test("read all photos again and keep a favourite and a named person", async () => {
  const { page, photos } = app;
  const dbPath = join(photos, ".photovault", "photovault.db");
  const db = new DatabaseSync(dbPath);
  const first = db.prepare("SELECT id FROM photos WHERE media_type = 'photo' ORDER BY id LIMIT 1").get() as { id: number };
  db.prepare("UPDATE photos SET is_favorite = 1, date_taken = NULL WHERE id = ?").run(first.id);
  const cluster = db
    .prepare("INSERT INTO face_clusters (name, face_count, photo_count, is_user_named) VALUES ('Dana', 1, 1, 1)")
    .run();
  db.prepare(
    "INSERT INTO faces (photo_id, bbox_x, bbox_y, bbox_width, bbox_height, embedding, cluster_id, user_confirmed) VALUES (?, 0.2, 0.2, 0.3, 0.3, zeroblob(16), ?, 1)",
  ).run(first.id, cluster.lastInsertRowid);
  db.close();

  await page.goto(`${app.address}/photos`);
  await page.getByRole("heading", { name: "Your photos" }).waitFor();
  // Confirm the page sees the missing date before rereading.
  await page.locator("dl.stats div", { hasText: "No date" }).getByText("1", { exact: true }).waitFor();
  await page.getByRole("button", { name: "Read all photos again" }).click();
  // Wait for the reread job to finish and restore the missing date.
  await page.evaluate(async () => {
    for (let i = 0; i < 1500; i++) {
      const s = await (await fetch("/api/state")).json();
      const done = s.jobs.some((j: any) => j.kind === "reread" && j.state === "done");
      if (done && s.library?.no_date === 0) return;
      await new Promise((r) => setTimeout(r, 40));
    }
    throw new Error("reread job did not finish");
  });
  await page.locator("dl.stats div", { hasText: "No date" }).getByText("0", { exact: true }).waitFor();

  const check = new DatabaseSync(dbPath);
  const row = check
    .prepare(
      `SELECT p.is_favorite, p.date_taken, c.name
       FROM photos p
       JOIN faces f ON f.photo_id = p.id
       JOIN face_clusters c ON c.id = f.cluster_id
       WHERE p.id = ?`,
    )
    .get(first.id) as { is_favorite: number; date_taken: string | null; name: string };
  check.close();
  assert.equal(row.is_favorite, 1);
  assert.ok(row.date_taken);
  assert.equal(row.name, "Dana");
  assert.deepEqual(app.errors, []);
});

test("copy a count-only report without leaking paths, dates, places or names", async () => {
  const { page, photos } = app;
  await page.goto(`${app.address}/photos`);
  await page.getByRole("heading", { name: "Your photos" }).waitFor();
  await page.getByRole("button", { name: "Copy a report" }).click();
  const reportEl = page.locator("pre.report-text");
  await reportEl.waitFor();
  const text = (await reportEl.textContent()) ?? "";
  assert.match(text, /Wayleaf library report \(counts only\)/);
  assert.match(text, /Photos:\s+\d+/);
  assert.match(text, /Found trips:\s+2/);
  assert.match(text, /Trip 1:/);
  assert.match(text, /Trip 2:/);
  for (const secret of [photos, "2026", "Israel", "Greece", "Chania", "Shlomi", "Dana"]) {
    assert.ok(!text.includes(secret), `report should not contain ${secret}:\n${text}`);
  }
  // Plain copy check still holds with the report visible.
  assert.equal(await page.getByText(/\b(Smriti|index|indexed|scan|scanning)\b/i).count(), 0);
  await page.getByRole("button", { name: "Hide" }).click();
  assert.equal(await reportEl.count(), 0);
  assert.deepEqual(app.errors, []);
});
