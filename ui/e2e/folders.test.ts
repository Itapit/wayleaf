// Two photo folders: each shows its own trips, and says where the others are.
import assert from "node:assert/strict";
import { copyFileSync, mkdirSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { settled, start, type Running } from "./start.ts";

let app: Running;
let holiday: string;
const shots = process.env.SHOTS;

async function shot(name: string) {
  if (!shots) return;
  const { page } = app;
  const browser = page.context().browser()!;
  for (const [size, width, height] of [["desktop", 1440, 900], ["phone", 390, 844]] as const) {
    const context = await browser.newContext({ storageState: await page.context().storageState(), viewport: { width, height }, deviceScaleFactor: 2 });
    const other = await context.newPage();
    await other.goto(page.url());
    await other.waitForTimeout(1200);
    await other.screenshot({ path: join(shots, `${name}_${size}.png`), fullPage: true });
    const wide = await other.evaluate(() => document.documentElement.scrollWidth > innerWidth);
    await context.close();
    assert.ok(!wide, `${name} is wider than the ${size}`);
  }
}

const open = (path: string) =>
  app.page.evaluate(async (path) => {
    const body = JSON.stringify({ path });
    await fetch("/api/library", { method: "POST", headers: { "content-type": "application/json" }, body });
  }, path);

before(async () => {
  app = await start();
  holiday = join(app.home, "חופשה בכרתים");
  mkdirSync(holiday);
  const july = join(app.photos, "2026", "07");
  for (const name of readdirSync(july)) copyFileSync(join(july, name), join(holiday, name));
  await open(app.photos);
  await settled(app.page);
});
after(() => app?.stop());

test("a trip is shown with its own folder, and the other one is a click away", async () => {
  const { page } = app;
  await page.goto(`${app.address}/trips`);
  await page.getByRole("button", { name: /^Make this trip/ }).first().click();
  await page.getByLabel("Title", { exact: true }).waitFor();
  const trip = page.url();
  // A picture of a video that is being drawn now would belong to the folder before.
  await page.waitForFunction(() => {
    const clips = [...document.querySelectorAll(".photo .clip")];
    return clips.length > 0 && clips.every((c) => c.querySelector("img, .none"));
  });

  await open(holiday);
  await settled(page);
  await page.goto(`${app.address}/trips`);
  await page.getByText("None yet.").waitFor();
  await page.getByRole("heading", { name: "In other photo folders" }).waitFor();
  await page.getByText("1 trip", { exact: true }).waitFor();
  await shot("trips");

  // An old address of the other folder's trip says where it is.
  await page.goto(trip);
  await page.getByText(/photos are in another folder/).first().waitFor();
  assert.ok(app.errors.splice(0).every((e) => e.includes("400")), "only the refused trip");

  await page.goto(`${app.address}/trips`);
  await page.getByRole("button", { name: /^Open / }).click();
  await page.locator(`a[href="${new URL(trip).pathname}"]`).waitFor();
  await page.getByRole("heading", { name: "In other photo folders" }).waitFor({ state: "detached" });
  await settled(page);
  assert.deepEqual(app.errors, []);
});

test("Your photos and Settings use the whole window", async () => {
  const { page } = app;
  for (const [path, heading] of [["photos", "Your photos"], ["settings", "Settings"]]) {
    await page.goto(`${app.address}/${path}`);
    await page.getByRole("heading", { name: heading, level: 1 }).waitFor();
    const main = await page.locator("main").last().boundingBox();
    assert.ok(main!.width > 1000, `${path} is ${main!.width} wide`);
    await shot(path!);
  }
});
