// People: naming, birthdays, a wrong photo, and one person found twice. The
// faces are made up, so this needs no face model.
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
});
after(() => app?.stop());

function people(groups: number[]) {
  const db = new DatabaseSync(join(app.photos, ".photovault", "photovault.db"));
  // Not videos: they have no faces, and the order is the one the disk lists files in.
  const photos = db.prepare("SELECT id FROM photos WHERE media_type = 'photo' ORDER BY id").all() as { id: number }[];
  let at = 0;
  groups.forEach((many, who) => {
    const { lastInsertRowid: person } = db.prepare("INSERT INTO face_clusters (face_count, photo_count) VALUES (?, ?)").run(many, many);
    for (let i = 0; i < many; i++) {
      // Each person looks one way, so grouping again keeps them apart.
      const looks = new Float32Array(512);
      looks[who] = 1;
      looks[100 + at] = 0.3;
      db.prepare(
        `INSERT INTO faces (photo_id, bbox_x, bbox_y, bbox_width, bbox_height, confidence, embedding, cluster_id, sharpness, quality)
         VALUES (?, 0.3, 0.2, 0.2, 0.3, 0.9, ?, ?, 400, 25)`,
      ).run(photos[at++].id, new Uint8Array(looks.buffer), person);
    }
  });
  db.exec("UPDATE photos SET faces_processed = TRUE");
  db.close();
}

test("offers to find faces, and says it stays on this computer", async () => {
  const { page } = app;
  await page.goto(`${app.address}/`);
  await page.getByRole("link", { name: "People" }).click();
  await page.getByRole("button", { name: "Find faces" }).waitFor();
  await page.getByText("No photo and no face is sent anywhere.").waitFor();
  await page.goto(`${app.address}/photos`);
  await page.getByRole("button", { name: "Find faces" }).waitFor();
});

test("name people, and put one found twice together", async () => {
  const { page } = app;
  people([7, 6, 5, 1]);
  await page.goto(`${app.address}/people`);
  await page.getByRole("heading", { name: "Who are they?" }).waitFor();
  const names = page.getByPlaceholder("Add a name");
  assert.equal(await names.count(), 3, "someone in one photo isn't asked about");
  await names.first().fill("Dana");
  await names.first().press("Enter");
  await page.getByRole("heading", { name: "Your people" }).waitFor();
  await page.getByRole("link", { name: "Dana, 7 photos" }).waitFor();

  await names.first().fill("dana");
  await names.first().press("Enter");
  await page.getByRole("button", { name: "Yes, the same" }).click();
  await page.getByRole("link", { name: "Dana, 13 photos" }).waitFor();
  await page.getByRole("button", { name: "Undo" }).click();
  await page.getByRole("link", { name: "Dana, 7 photos" }).waitFor();

  await page.getByRole("button", { name: "Show 1 person" }).click();
  assert.equal(await page.getByPlaceholder("Add a name").count(), 2);
});

test("a birthday, and a photo that isn't them", async () => {
  const { page } = app;
  await page.getByRole("link", { name: "Dana, 7 photos" }).click();
  await page.getByRole("heading", { name: "7 photos" }).waitFor();
  await page.getByLabel("Day", { exact: true }).selectOption("14");
  await page.getByLabel("Month", { exact: true }).selectOption("March");
  await page.getByRole("button", { name: /^Open photo/ }).first().click();
  await page.getByRole("button", { name: "This isn't Dana" }).click();
  await page.getByText(/^Taken out\./).waitFor();
  const left = Number((await page.getByRole("heading", { name: /photos?$/ }).textContent())!.split(" ")[0]);
  assert.ok(left < 7);
  await page.getByRole("button", { name: "Undo" }).click();
  await page.getByRole("heading", { name: "7 photos" }).waitFor();

  await page.getByRole("link", { name: "People" }).click();
  await page.getByRole("heading", { name: "Birthdays" }).waitFor();
  await page.getByText("14 March").waitFor();
  await page.reload();
  await page.getByText("14 March").waitFor();
  assert.deepEqual(app.errors, []);
});
