// The app as it ships: light on every computer, and no word of Claude.
import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { start, type Running } from "./start.ts";

let app: Running;
let trip = "";
const api = (path: string, body?: unknown, method = "POST") =>
  app.page.evaluate(
    async ([path, body, method]) => {
      const r = await fetch(`/api/${path}`, { method: method as string, headers: { "content-type": "application/json" }, body: body === null ? undefined : JSON.stringify(body) });
      return { status: r.status, body: await r.json() };
    },
    [path, body ?? null, method] as const,
  );

before(async () => {
  app = await start();
  await api("library", { path: app.photos });
  await app.page.evaluate(async () => {
    while ((await (await fetch("/api/state")).json()).jobs.some((j: any) => j.state === "running")) await new Promise((r) => setTimeout(r, 200));
  });
  trip = (await api("trips", { start: "2026-07-11", end: "2026-07-13" })).body.id;
  // A trip from before, when Claude was allowed and had written captions.
  const file = join(app.home, "Trips", trip, "trip.json");
  const saved = JSON.parse(readFileSync(file, "utf8"));
  const photos = saved.days.flatMap((d: any) => d.photos);
  photos[0].caption = "Boats at rest";
  photos[0].caption_by = "claude";
  saved.external = { allowed: true, approved: photos.map((p: any) => p.id) };
  writeFileSync(file, JSON.stringify(saved));
});
after(() => app?.stop());

test("the same light pages on a computer set to dark, with no Claude in them", async () => {
  const { page, address } = app;
  const looks: Record<string, string[]> = {};
  for (const scheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme: scheme });
    looks[scheme] = [];
    for (const [name, path, ready] of [
      ["home", "/", "h1, h2"],
      ["settings", "/settings", "text=Vercel token"],
      ["trip", `/trip/${trip}`, "text=/Fill in places and times|Write them on this computer/"],
      ["photo", "", "text=Written by an online model"],
    ] as const) {
      if (path) await page.goto(address + path);
      else await page.locator('[data-day="0"] [data-index]').first().click();
      await page.locator(ready).first().waitFor();
      assert.doesNotMatch(await page.locator("body").innerText(), /claude|anthropic/i, name);
      looks[scheme]!.push(
        await page.evaluate(() =>
          [...document.querySelectorAll("body, body *")]
            .map((e) => getComputedStyle(e))
            .map((s) => `${s.color} ${s.backgroundColor} ${s.borderTopColor} ${s.colorScheme}`)
            .filter((s, i, all) => all.indexOf(s) === i)
            .sort()
            .join("\n"),
        ),
      );
    }
  }
  assert.deepEqual(looks.dark, looks.light);
  assert.match(looks.dark![0]!, /rgb\(255, 255, 255\)/);
});

test("asking the server for Claude is refused", async () => {
  const asked = await api(`trips/${trip}/captions`, { with: "claude" });
  assert.equal(asked.status, 400);
  assert.equal((await api("keys/claude", { key: "sk-test" }, "PUT")).status, 400);
});
