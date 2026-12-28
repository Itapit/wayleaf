// The app as it ships: light on every computer, and no word of Claude or Vercel.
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
      let parsed: any = null;
      try {
        parsed = await r.json();
      } catch {
        // 404/422 responses may have no JSON body.
      }
      return { status: r.status, body: parsed };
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
  // It makes its site first, which writes in the same file.
  await app.page.evaluate(async () => {
    for (;;) {
      const { making } = await (await fetch("/api/state")).json();
      if (!making.now && !making.waiting.length) break;
      await new Promise((r) => setTimeout(r, 100));
    }
  });
  // A trip from before, when Claude and Vercel existed.
  const file = join(app.home, "Trips", trip, "trip.json");
  const saved = JSON.parse(readFileSync(file, "utf8"));
  const photos = saved.days.flatMap((d: any) => d.photos);
  photos[0].caption = "Boats at rest";
  photos[0].caption_by = "claude";
  saved.external = { allowed: true, approved: photos.map((p: any) => p.id) };
  saved.published = { at: "2026-07-15T10:00:00Z", rev: saved.rev, project: "prj_old", url: "https://old.vercel.app" };
  writeFileSync(file, JSON.stringify(saved));
});
after(() => app?.stop());

test("the same light pages on a computer set to dark, with no Claude or Vercel in them", async () => {
  const { page, address } = app;
  const looks: Record<string, string[]> = {};
  for (const scheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme: scheme });
    looks[scheme] = [];
    for (const [name, path, ready] of [
      ["photos", "/", "[data-at] img"],
      ["one photo", "/#photo-1", "dialog aside h2"],
      ["trips", "/trips", "h1, h2"],
      ["settings", "/settings", "text=On this computer"],
      ["trip", `/trip/${trip}`, "text=/It downloads/"],
      ["photo", "", "label:has-text('Caption')"],
      ["all trips", "/trips/site", "main iframe"],
    ] as const) {
      if (path) await page.goto(address + path);
      else await page.locator('[data-day="0"] [data-index]').first().click();
      await page.locator(ready).first().waitFor();
      // The trip's site makes itself first.
      if (name === "trip") await page.locator("main iframe").waitFor();
      assert.doesNotMatch(await page.locator("body").innerText(), /claude|anthropic|vercel|publish/i, name);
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

test("removed external endpoints are gone", async () => {
  assert.equal((await api(`trips/${trip}/captions`, { with: "claude" })).status, 422);
  assert.equal((await api("keys/claude", { key: "sk-test" }, "PUT")).status, 404);
  assert.equal((await api("keys/vercel", { key: "v-test" }, "PUT")).status, 404);
  assert.equal((await api(`trips/${trip}/external`, { allowed: true, approved: [] }, "PUT")).status, 404);
  assert.equal((await api(`trips/${trip}/publish`, {})).status, 404);
  assert.equal((await api("home/publish", {})).status, 404);
});
