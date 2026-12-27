// From the editor to an address, with a stand-in for Vercel on this computer.
import assert from "node:assert/strict";
import { createServer, type Server } from "node:http";
import { after, before, test } from "node:test";
import { start, type Running } from "./start.ts";

let app: Running;
let vercel: Server;
let trip = "";
const files = new Set<string>();

before(async () => {
  vercel = createServer(async (req, res) => {
    const parts: Buffer[] = [];
    for await (const part of req) parts.push(part as Buffer);
    const say = (code: number, body: unknown) => res.writeHead(code, { "content-type": "application/json" }).end(JSON.stringify(body));
    const at = `${req.method} ${req.url!.split("?")[0]}`;
    if (req.headers.authorization !== "Bearer e2e-token") return say(403, { error: { code: "forbidden" } });
    if (at === "POST /v11/projects") return say(200, { id: "prj_1" });
    if (at === "GET /v9/projects/prj_1" || at === "DELETE /v9/projects/prj_1") return say(200, {});
    if (at === "POST /v2/files") return files.add(req.headers["x-vercel-digest"] as string), say(200, {});
    if (at === "POST /v13/deployments") {
      const missing = JSON.parse(Buffer.concat(parts).toString()).files.map((f: any) => f.sha).filter((s: string) => !files.has(s));
      if (missing.length) return say(400, { error: { code: "missing_files", missing } });
      return say(200, { id: "dpl_1", readyState: "READY", alias: ["by-the-sea.vercel.app"] });
    }
    say(404, { error: { code: "not_found" } });
  });
  await new Promise<void>((r) => vercel.listen(0, "127.0.0.1", r));
  app = await start({ WAYLEAF_VERCEL_API: `http://127.0.0.1:${(vercel.address() as any).port}` });
  trip = await app.page.evaluate(async (path) => {
    const ask = async (at: string, body?: unknown) =>
      (await fetch(`/api/${at}`, { method: body ? "POST" : "GET", headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined })).json();
    await ask("library", { path });
    while ((await ask("state")).jobs.some((j: any) => j.state === "running")) await new Promise((r) => setTimeout(r, 200));
    return (await ask("trips", { start: "2026-07-11", end: "2026-07-13" })).id;
  }, app.photos);
  await app.page.goto(`${app.address}/trip/${trip}`);
});
after(async () => {
  await app?.stop();
  vercel?.close();
});

test("preview the site, on a computer and a phone", async () => {
  const { page } = app;
  await page.getByLabel("Title", { exact: true }).fill("By the sea");
  await page.getByRole("button", { name: "Preview" }).click();
  const site = page.frameLocator("main iframe");
  await site.getByRole("heading", { name: "By the sea" }).waitFor();
  assert.equal(await site.locator("article").count(), 3);
  await page.getByRole("button", { name: "Phone" }).click();
  assert.equal(await page.locator("main iframe").evaluate((f) => f.clientWidth), 390);
  await page.getByRole("button", { name: "Computer" }).click();
});

test("try another page shape on the same photos", async () => {
  const { page } = app;
  const site = page.frameLocator("main iframe");
  await page.getByRole("button", { name: "Page shape" }).click();
  const shapes = page.getByRole("group", { name: "Page shape" }).getByRole("button");
  assert.equal(await shapes.count(), 3);
  const photos = await site.locator("a.ph").count();
  await shapes.filter({ hasText: "Map" }).click();
  await site.locator(".sheet .here").waitFor({ state: "attached" });
  assert.equal(await site.locator("a.ph").count(), photos);
  // The ring goes where the day was.
  await site.locator("#day-3").scrollIntoViewIfNeeded();
  await site.locator(".here:not([hidden])").waitFor();
  await page.getByRole("button", { name: "Page shape" }).click();
});

test("look through the photos with the keyboard", async () => {
  const { page } = app;
  const site = page.frameLocator("main iframe");
  await site.locator("a.ph").first().click();
  const box = site.getByRole("dialog");
  await box.waitFor();
  const first = await box.locator("img").getAttribute("src");
  await page.keyboard.press("ArrowRight");
  assert.notEqual(await box.locator("img").getAttribute("src"), first);
  await page.keyboard.press("Escape");
  await box.waitFor({ state: "hidden" });
});

test("publish asks for a token first, then puts it online and takes it down", async () => {
  const { page } = app;
  await page.getByRole("button", { name: "Publish" }).click();
  await page.getByRole("link", { name: "Add a token" }).click();
  await page.getByLabel("Vercel token").fill("e2e-token");
  await page.getByLabel("Vercel token").press("Enter");
  await page.getByText("Added").waitFor();
  assert.equal(files.size, 0);
  await page.goBack();
  await page.locator("main iframe").waitFor();
  await page.getByRole("button", { name: "Publish" }).click();
  await page.getByText("Your originals stay here").waitFor();
  await page.getByRole("dialog").getByRole("button", { name: "Publish" }).click();
  await page.getByRole("link", { name: "by-the-sea.vercel.app" }).waitFor();
  assert.ok(files.size > 10);
  assert.ok(await page.getByRole("button", { name: "Published" }).isDisabled());

  await page.goto(`${app.address}/preview`);
  await page.frameLocator("main iframe").getByRole("link", { name: /By the sea/ }).waitFor();
  await page.goto(`${app.address}/preview/${trip}`);
  await page.getByRole("button", { name: "Take it off the web" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Take it off the web" }).click();
  await page.getByRole("link", { name: "by-the-sea.vercel.app" }).waitFor({ state: "hidden" });
  assert.deepEqual(app.errors, []);
});
