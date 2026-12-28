// Captions at the side of the site, on a computer without the caption model.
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
  app = await start();
  await api("library", { path: app.photos });
  await app.page.evaluate(async () => {
    while ((await (await fetch("/api/state")).json()).jobs.some((j: any) => j.state === "running")) await new Promise((r) => setTimeout(r, 200));
  });
  trip = (await api("trips", { start: "2026-07-11", end: "2026-07-13" })).id;
  await app.page.goto(`${app.address}/trip/${trip}`);
});
after(() => app?.stop());

test("nothing offers places and times as captions, only the model", async () => {
  const { page } = app;
  await page.getByRole("link", { name: "add the caption model" }).waitFor();
  assert.equal(await page.getByText(/fill in/i).count(), 0);
  assert.equal(await page.getByRole("button", { name: /Write/ }).count(), 0);
});

test("your own words are on the site, and stay when captions are written", async () => {
  const { page } = app;
  await page.locator('[data-day="0"] [data-index]').first().click();
  await page.getByLabel("Caption").fill("Our morning coffee");
  await page.getByText("Saved", { exact: true }).waitFor();
  await page.frameLocator("main iframe").getByText("Our morning coffee").waitFor();
  await page.getByRole("button", { name: "Trip", exact: true }).click();

  await api(`trips/${trip}/captions`, { with: "facts", rewrite: true });
  await page.locator(".caption").filter({ hasText: "Chania" }).first().waitFor();
  await page.locator(".caption").filter({ hasText: "Our morning coffee" }).waitFor();
  // One that Wayleaf wrote says so, and becomes yours when edited.
  await page.locator('[data-day="0"] [data-index]').nth(1).click();
  await page.getByText("Edit it to make it yours.").waitFor();
  await page.getByLabel("Caption").fill("The harbour");
  await page.getByText("Edit it to make it yours.").waitFor({ state: "detached" });
  assert.deepEqual(app.errors, []);
});
