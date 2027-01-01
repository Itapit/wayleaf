// Use the portable version as a person would, from one computer and then
// another, where the drive has another letter:
//   node --experimental-strip-types e2e/portable.ts <drive folder> [--models]
// The drive folder holds the unpacked Wayleaf folder. On Windows it becomes
// drive S: and then T: (both must be free); elsewhere it is used as it is.
// --models also downloads both local models and uses them, about 7.5 GB with 16 GB of memory.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { chromium, type Page } from "playwright-core";

const [folder, ...flags] = process.argv.slice(2);
const disk = resolve(folder);
const windows = process.platform === "win32";
const say = (text: string) => console.log(`  ${text}`);
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Where a program would leave things on the computer itself. */
const own = [process.env.APPDATA, process.env.LOCALAPPDATA, process.env.XDG_DATA_HOME ?? (process.env.HOME && join(process.env.HOME, ".local/share"))]
  .filter((d) => d !== undefined)
  .flatMap((d) => ["Wayleaf", "wayleaf", "smriti", "Smriti"].map((n) => join(d, n)));
const before = own.filter((d) => existsSync(d));

async function wait<T>(what: string, seconds: number, look: () => T | Promise<T>): Promise<NonNullable<T>> {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(250)) {
    const found = await look();
    if (found) return found;
  }
  throw new Error(`Waited ${seconds} s for ${what}`);
}

/** The app from this drive, until `use` is done with it. */
async function round(drive: string, use: (page: Page, ask: Ask) => Promise<void>) {
  console.log(`From ${drive}`);
  const home = join(drive, "Wayleaf");
  const running = join(home, "WayleafData", "running.json");
  const app = spawn(join(home, windows ? "Wayleaf.exe" : "wayleaf"), ["--no-browser", "--port", "0"], { cwd: home, stdio: "ignore" });
  const ended = new Promise<number | null>((r) => app.once("exit", r));
  const began = Date.now();
  try {
    await wait("Wayleaf to start", 60, () => app.exitCode === null && existsSync(running));
    say(`started in ${((Date.now() - began) / 1000).toFixed(1)} s`);
    const { port, key } = JSON.parse(readFileSync(running, "utf8"));
    const browser = await chromium.launch(windows ? { channel: "msedge" } : { executablePath: process.env.CHROME ?? "/usr/bin/google-chrome", args: ["--no-sandbox"] });
    const page = await browser.newPage({ viewport: { width: 1360, height: 900 } });
    page.setDefaultTimeout(60_000);
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    try {
      await page.goto(`http://127.0.0.1:${port}/open?key=${key}`);
      await use(page, (path, body) =>
        page.evaluate(
          async ([path, body]) => {
            const r = await fetch(`/api/${path}`, body === null ? {} : { method: "POST", headers: { "content-type": "application/json" }, body });
            if (!r.ok) throw new Error(`${path}: ${await r.text()}`);
            return r.json();
          },
          [path, body === undefined ? null : JSON.stringify(body)] as const,
        ),
      );
      assert.deepEqual(errors, []);
      await page.goto(`http://127.0.0.1:${port}/settings`);
      await page.getByRole("button", { name: "Close Wayleaf" }).click();
      const code = await Promise.race([ended, sleep(20_000).then(() => "still running")]);
      assert.equal(code, 0, `Wayleaf didn't close: ${code}`);
      assert.ok(!existsSync(running));
      say("closed from Settings");
    } catch (error) {
      await page.screenshot({ path: join(disk, "failed.png") }).catch(() => {});
      throw error;
    } finally {
      await browser.close();
    }
  } catch (error) {
    const log = join(home, "WayleafData", "wayleaf.log");
    if (existsSync(log)) console.log(`--- its log\n${readFileSync(log, "utf8").slice(-6000)}`);
    throw error;
  } finally {
    if (app.exitCode === null) app.kill();
  }
}
type Ask = (path: string, body?: unknown) => Promise<any>;

/** Wait until a kind of work is over, and hand back how it went. */
const done = (ask: Ask, kind: string, seconds: number) =>
  wait(`${kind} to end`, seconds, async () => {
    const job = (await ask("state")).jobs.find((j: any) => j.kind === kind);
    if (job?.state === "running") return null;
    assert.ok(!job?.error, `${kind}: ${job?.error}`);
    return job ?? {};
  });

let trip = "";
async function first(page: Page, ask: Ask) {
  assert.equal((await ask("state")).portable, true);
  assert.equal((await ask("state")).places, true, "the place names aren't there");
  await page.getByRole("button", { name: "Try it with two sample trips" }).click();
  // It opens once they are drawn.
  await page.getByRole("link", { name: "Trips" }).click({ timeout: 180_000 });
  await wait("two trips", 180, async () => (await page.getByRole("button", { name: /Make this trip/ }).count()) === 2);
  await done(ask, "scan", 180);
  say("drew the samples and found both trips");

  // An iPhone's photo (both the small fixture and a full-size tiled one in a Hebrew folder).
  const photosBefore = (await ask("state")).library.photos;
  copyFileSync("../tests/data/phone.heic", join(disk, "Wayleaf", "Wayleaf samples", "Photos", "2026", "07", "phone.heic"));
  const hebrewDir = join(disk, "Wayleaf", "Wayleaf samples", "Photos", "2026", "07", "טיול");
  mkdirSync(hebrewDir, { recursive: true });
  copyFileSync("../tests/data/iphone.heic", join(hebrewDir, "אייפון.HEIC"));
  // And one that became a JPEG on its way from the phone, and kept its name.
  const july = join(disk, "Wayleaf", "Wayleaf samples", "Photos", "2026", "07");
  const drawn = readdirSync(july).filter((f) => f.endsWith(".jpg")).sort()[0]!;
  writeFileSync(join(hebrewDir, "IMG_0001.HEIC"), Buffer.concat([readFileSync(join(july, drawn)), Buffer.from("copied")]));
  await ask("library/scan", {});
  await done(ask, "scan", 120);
  assert.equal((await ask("state")).library.photos, photosBefore + 3);

  const findPhoto = async (suffix: string) => {
    const days = await ask("gallery");
    for (const d of days) {
      for (const id of d.ids) {
        const about = await ask(`photos/${id}/about`);
        if (about.photo.path.endsWith(suffix)) return { id: id as number, about };
      }
    }
    throw new Error(`Could not find ${suffix} in gallery`);
  };

  // A video, read from the drive in parts, and the picture of it that the page draws.
  const sea = await findPhoto("100500.mp4");
  const address = new URL(page.url()).origin;
  await page.goto(`${address}/#photo-${sea.id}`);
  await page.waitForFunction(() => document.querySelector<HTMLVideoElement>("dialog video")?.videoWidth === 640);
  await page.locator("dialog video").evaluate((v: HTMLVideoElement) => new Promise((r) => (v.addEventListener("seeked", r, { once: true }), (v.currentTime = 6))));
  await page.keyboard.press("Escape");
  await wait("the video's picture", 60, async () => (await ask(`photos/${sea.id}/about`)).video.drawn);
  say("played a video from the drive and drew its picture");

  // What makes videos small for sites: a download, run from the drive.
  await ask("ai/install", { what: "film" });
  await done(ask, "film", 300);
  assert.ok((await ask("settings")).models.film.installed);
  const old = await findPhoto("131500.avi");
  const films = await ask("trips", { title: "Only films", photo_ids: [sea.id, old.id] });
  const { built } = await wait("the site with videos", 120, async () => ((t) => t.built && t)(await ask(`trips/${films.id}`)));
  assert.deepEqual([built.photos, built.videos, built.without ?? []], [0, 2, []]);
  const wide = await page.evaluate(async (id) => {
    const at = `/site/${id}/site/`;
    const html = new DOMParser().parseFromString(await (await fetch(`${at}index.html`)).text(), "text/html");
    return Promise.all([...html.querySelectorAll("a.clip")].map((a) => new Promise((r) => {
      const v = document.createElement("video");
      v.onloadeddata = () => r(v.videoWidth);
      v.onerror = () => r(v.error?.message);
      v.src = at + a.getAttribute("href");
    })));
  }, films.id);
  assert.ok(wide.length === 2 && wide.every((w) => Number(w) > 0), `the site's videos: ${wide}`);
  say(`made two videos small and played them (${wide.join(", ")} wide)`);
  await page.evaluate((id) => fetch(`/api/trips/${id}`, { method: "DELETE" }), films.id);

  const smallHeic = await findPhoto("phone.heic");
  const seen = await page.evaluate(async (id) => {
    const r = await fetch(`/api/photos/${id}/full`);
    return r.ok ? (await createImageBitmap(await r.blob())).width : await r.text();
  }, smallHeic.id);
  assert.equal(seen, 640, `the HEIC photo: ${seen}`);

  const jpegInside = await findPhoto("IMG_0001.HEIC");
  for (const size of ["s", "sharpest"]) {
    const wide = await page.evaluate(async ([id, size]) => {
      const r = await fetch(`/api/photos/${id}/${size}`);
      return r.ok ? (await createImageBitmap(await r.blob())).width : await r.text();
    }, [jpegInside.id, size] as const);
    assert.ok(Number(wide) > 0, `the JPEG named HEIC, ${size}: ${wide}`);
  }
  say("a JPEG named HEIC opens");

  const fullHeic = await findPhoto("אייפון.HEIC");
  assert.equal(fullHeic.about.photo.w, 4284);
  assert.equal(fullHeic.about.photo.h, 5712);
  assert.equal(fullHeic.about.camera, "Apple iPhone 15");

  const checkUpright = async (selector: string, inFrame: boolean) => {
    const evalPage = async ([sel, frame]: readonly [string, boolean]) => {
      const root = frame ? document.querySelector<HTMLIFrameElement>("main iframe:not(.behind)")?.contentDocument : document;
      if (!root) return { ok: false, why: "no frame" };
      const img = root.querySelector<HTMLImageElement>(sel);
      if (!img) return { ok: false, why: "not found" };
      if (!img.complete || img.naturalWidth === 0) {
        img.scrollIntoView();
        return { ok: false, why: "not loaded" };
      }
      if (img.naturalHeight <= img.naturalWidth) return { ok: false, why: `not portrait: ${img.naturalWidth}x${img.naturalHeight}` };
      const c = document.createElement("canvas");
      c.width = img.naturalWidth;
      c.height = img.naturalHeight;
      const ctx = c.getContext("2d")!;
      ctx.drawImage(img, 0, 0);
      const px = (xf: number, yf: number) => [...ctx.getImageData(Math.floor(c.width * xf), Math.floor(c.height * yf), 1, 1).data];
      const tr = px(0.85, 0.15);
      const br = px(0.85, 0.85);
      const tl = px(0.15, 0.15);
      const redOk = tr[0]! > 170 && tr[1]! < 90 && tr[2]! < 90;
      const greenOk = br[1]! > 140 && br[0]! < 100;
      const tlOk = !(tl[0]! > 170 && tl[1]! < 90 && tl[2]! < 90);
      if (!redOk || !greenOk || !tlOk) {
        return { ok: false, why: `wrong orientation tr=${tr} br=${br} tl=${tl} (${c.width}x${c.height})` };
      }
      return { ok: true, why: `${c.width}x${c.height}` };
    };
    const res = await wait(selector, 60, async () => {
      const r = await page.evaluate(evalPage, [selector, inFrame] as const);
      return r.ok ? r : null;
    });
    return res.why;
  };

  // Grid check: navigate to July 2026 and confirm the HEIC tile loads upright.
  await page.goto(new URL("/", page.url()).href);
  await page.getByRole("button", { name: "Years" }).click();
  await page.getByRole("button", { name: /^July 2026, \d+ photos and videos$/ }).click();
  await page.getByRole("heading", { name: /^Photos, \d+ July 2026$/ }).waitFor();
  const gridSel = `img[src^="/api/photos/${fullHeic.id}/s"]`;
  await wait("the HEIC tile in the grid", 30, async () => {
    if ((await page.locator(gridSel).count()) > 0) return true;
    await page.evaluate(() => window.scrollBy(0, 400));
    return false;
  });
  await page.locator(gridSel).scrollIntoViewIfNeeded();
  const gridSize = await checkUpright(gridSel, false);

  // Large viewer check: click the tile and verify upright pixels plus details.
  await page.locator(gridSel).click();
  const viewer = page.getByRole("dialog", { name: "Photo" });
  await viewer.getByText("4284 × 5712").waitFor();
  await viewer.getByText("Apple iPhone 15").waitFor();
  const viewerSize = await checkUpright('dialog .picture img[src*="/sharpest"]', false);
  await page.keyboard.press("Escape");
  await viewer.waitFor({ state: "detached" });

  // Trip site check: make a trip with the HEIC photo and verify the built site image is upright.
  const heicTrip = await ask("trips", { title: "iPhone check", photo_ids: [fullHeic.id] });
  await page.goto(new URL(`/trip/${heicTrip.id}`, page.url()).href);
  await page.frameLocator("main iframe:not(.behind)").getByRole("heading", { name: "iPhone check" }).waitFor();
  const siteSize = await checkUpright(`a.ph[data-photo="${fullHeic.id}"] img`, true);
  say(`an iPhone photo opens in grid (${gridSize}), viewer (${viewerSize}), and site (${siteSize})`);
  await page.evaluate((id) => fetch(`/api/trips/${id}`, { method: "DELETE" }), heicTrip.id);

  await page.goto(new URL("/trips", page.url()).href);
  await page.locator("li").filter({ hasText: "July 2026" }).getByRole("button", { name: /^Make this trip/ }).click();
  await page.getByLabel("Title", { exact: true }).fill("On the drive");
  await page.getByText("Saved", { exact: true }).waitFor();
  trip = new URL(page.url()).pathname.split("/").at(-1)!;
  const began = Date.now();
  await page.frameLocator("main iframe:not(.behind)").getByRole("heading", { name: "On the drive" }).waitFor();
  say(`made a trip and its site in ${((Date.now() - began) / 1000).toFixed(1)} s`);
  await addPhotos(page, ask);
}

/** Two new photos with one name: on a drive like this one there may be no hard links. */
async function addPhotos(page: Page, ask: Ask) {
  const july = join(disk, "Wayleaf", "Wayleaf samples", "Photos", "2026", "07");
  const some = readdirSync(july).filter((f) => f.endsWith(".jpg")).sort();
  const name = "IMG_20260713_120000.jpg";
  assert.ok(!some.includes(name));
  const added = async (copies: number, extra: string) => {
    const photos = (await ask("state")).library.photos;
    const file = join(disk, name);
    writeFileSync(file, Buffer.concat([readFileSync(join(july, some[0]!)), Buffer.from(extra)]));
    await page.goto(new URL(`/trip/${trip}`, page.url()).href);
    await page.getByRole("button", { name: "Add photos" }).click();
    await page.locator("dialog[open] input[type='file']").setInputFiles([file]);
    await page.locator("dialog[open]").getByRole("button", { name: "Add 1 photo" }).click();
    await wait("the new photo", 60, async () => (await ask("state")).library.photos === photos + 1);
    const { result } = await done(ask, "import", 120);
    assert.deepEqual([result.copied, result.left_out], [1, 0]);
    assert.equal(readdirSync(july).filter((f) => f.startsWith("IMG_20260713_120000")).length, copies);
    rmSync(file);
  };
  await added(1, "one");
  await added(2, "two");
  assert.ok(!readdirSync(july).some((f) => f.endsWith(".part")));
  say("added two photos with the same name, and kept both");
}

async function again(page: Page, ask: Ask) {
  const state = await wait("the photos", 30, async () => ((s) => s.library && s)(await ask("state")));
  assert.equal(state.missing, null);
  await page.getByRole("link", { name: "Trips" }).click();
  await page.locator("a").filter({ hasText: "On the drive" }).first().click();
  await page.getByLabel("Title", { exact: true }).waitFor();
  assert.equal(await page.getByLabel("Title", { exact: true }).inputValue(), "On the drive");
  await wait("its photos", 30, () => page.evaluate(() => [...document.querySelectorAll<HTMLImageElement>("[data-index] img")].some((i) => i.naturalWidth > 0)));
  await page.frameLocator("main iframe:not(.behind)").getByRole("heading", { name: "On the drive" }).waitFor();
  say("the trip, its photos and its site are still there");

  // Windows won't move a folder with an open file in it: all must be let go.
  const cover = async () => {
    const t = await ask(`trips/${trip}`);
    return t.days.flatMap((d: any) => d.photos).find((p: any) => p.id === t.cover).path;
  };
  const before = await cover();
  await page.goto(new URL("/photos", page.url()).href);
  await page.getByRole("button", { name: "Start fresh" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Start fresh" }).click();
  await page.getByRole("button", { name: "Go back" }).waitFor();
  await done(ask, "scan", 180);
  assert.equal(await cover(), before);
  await page.getByRole("button", { name: "Go back" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Go back" }).click();
  await page.getByRole("dialog").waitFor({ state: "detached" });
  await done(ask, "scan", 180);
  assert.equal(await cover(), before);
  say("started fresh and went back");
}

async function models(_: Page, ask: Ask) {
  await ask("ai/install", { what: "eye" });
  await done(ask, "eye", 1200);
  say("the visual model looked at every photo");
  await ask("ai/install", { what: "pen" });
  await done(ask, "pen", 1200);
  // What uses a graphics card, on a computer without one: the processor writes.
  await ask("ai/install", { what: "card" });
  await done(ask, "card", 300);
  if (windows) assert.ok(existsSync(join(disk, "Wayleaf", "WayleafData", "ai", "assistant-card", "llama-server.exe")));
  const { models } = await ask("settings");
  say(`a graphics card: ${models.computer.card?.name ?? "none that helps"}`);
  const day = await ask("trips", { start: "2026-07-12", end: "2026-07-12" });
  const began = Date.now();
  // By itself, once the trips that waited for the model have theirs.
  await wait("the line of trips", 3600, async () => {
    const { making } = await ask("state");
    assert.deepEqual(making.stopped, []);
    return !making.now && !making.waiting.length;
  });
  const { days, rev, built } = await ask(`trips/${day.id}`);
  assert.equal(built.rev, rev);
  const photos = days.flatMap((d: any) => d.photos);
  const written = photos.filter((p: any) => p.caption_by === "local").length;
  say(`the caption model wrote ${written} of ${photos.length} captions in ${Math.round((Date.now() - began) / 1000)} s`);
  for (const p of photos) say(`  ${p.caption_by}: ${p.caption}`);
  assert.ok(written > 0 && written <= 3);
}

const letters = windows ? ["S:", "T:"] : [disk, disk];
const rounds = [first, again, ...(flags.includes("--models") ? [models] : [])];
for (const [i, use] of rounds.entries()) {
  const letter = letters[i % 2];
  if (windows) execFileSync("subst", [letter, disk]);
  try {
    await round(windows ? `${letter}\\` : letter, use);
  } finally {
    if (windows) execFileSync("subst", [letter, "/d"]);
  }
}
assert.ok(existsSync(join(disk, "Wayleaf", "Trips", trip, "site", "index.html")));
assert.deepEqual(own.filter((d) => existsSync(d) && !before.includes(d)), [], "left on the computer");
console.log(`On the drive: ${readdirSync(join(disk, "Wayleaf")).join(", ")}`);
if (!windows) rmSync(join(disk, "failed.png"), { force: true });
console.log("The portable version works.");
