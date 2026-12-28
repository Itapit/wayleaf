// Reading photos again from "Your photos": start fresh, go back, and what it says meanwhile.
import assert from "node:assert/strict";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { after, before, test } from "node:test";
import { start, type Running } from "./start.ts";

let app: Running;
const shots = process.env.SHOTS;

const settled = () =>
  app.page.evaluate(async () => {
    while ((await (await fetch("/api/state")).json()).jobs.some((j: any) => j.state === "running")) await new Promise((r) => setTimeout(r, 200));
  });
const names = () => {
  const db = new DatabaseSync(join(app.photos, ".photovault", "photovault.db"));
  const n = db.prepare("SELECT COUNT(*) AS n FROM face_clusters WHERE name = 'Dana'").get() as { n: number };
  db.close();
  return n.n;
};
async function shot(name: string) {
  if (!shots) return;
  for (const [size, width, height] of [["wide", 1360, 900], ["phone", 390, 844]] as const) {
    await app.page.setViewportSize({ width, height });
    await app.page.waitForTimeout(300);
    await app.page.screenshot({ path: join(shots, `${name}-${size}.png`), fullPage: !(await app.page.locator("dialog").count()) });
  }
  await app.page.setViewportSize({ width: 1360, height: 900 });
}

before(async () => {
  app = await start();
  await app.page.evaluate(async (path) => {
    await fetch("/api/library", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ path }) });
  }, app.photos);
  await settled();
});
after(() => app?.stop());

test("a choice says when Wayleaf does it better now, and when it was stopped", async () => {
  const { page } = app;
  const db = new DatabaseSync(join(app.photos, ".photovault", "photovault.db"));
  db.prepare("UPDATE library_meta SET value = '0' WHERE key = 'wayleaf.done.details'").run();
  db.exec("INSERT INTO face_clusters (name, face_count, photo_count, is_user_named) VALUES ('Dana', 1, 1, 1)");
  db.close();
  await page.goto(`${app.address}/photos`);
  await page.getByText("Wayleaf has learned to do this better").waitFor();
  await shot("photos");
  await page.getByRole("button", { name: "Read all photos again" }).click();
  await page.getByText("Wayleaf has learned to do this better").waitFor({ state: "detached" });
  await settled();
  assert.equal(names(), 1);
});

test("start fresh asks first, and go back brings the names in again", async () => {
  const { page } = app;
  assert.equal(await page.getByRole("button", { name: "Go back" }).count(), 0);
  await page.getByRole("button", { name: "Start fresh" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByText("What goes:").waitFor();
  await shot("fresh");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  assert.equal(names(), 1);

  await page.getByRole("button", { name: "Start fresh" }).click();
  await dialog.getByRole("button", { name: "Start fresh" }).click();
  await dialog.waitFor({ state: "detached" });
  await settled();
  assert.equal(names(), 0);

  await page.getByRole("button", { name: "Go back" }).click();
  await shot("back");
  await dialog.getByRole("button", { name: "Go back" }).click();
  await dialog.waitFor({ state: "detached" });
  await settled();
  assert.equal(names(), 1);

  // A second time, it says that the one kept goes.
  await page.getByRole("button", { name: "Start fresh" }).click();
  await dialog.getByText("Only the last one is kept.").waitFor();
  await shot("fresh-again");
  await dialog.getByRole("button", { name: "Cancel" }).click();

  // The found trips show their pictures under the new numbers.
  await page.goto(`${app.address}/trips`);
  await page.getByRole("button", { name: /Make this trip/ }).first().waitFor();
  assert.deepEqual(app.errors, []);
});
