// Starts a real Wayleaf on drawn samples, and a real browser at it.
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, copyFileSync, cpSync, existsSync, linkSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, statSync, symlinkSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { chromium, type Browser, type Page } from "playwright-core";

const program = process.env.WAYLEAF ?? resolve("../target/debug/wayleaf");
const chrome = process.env.CHROME ?? "/usr/bin/google-chrome";

export interface Running {
  page: Page;
  home: string;
  photos: string;
  gpx: string;
  address: string;
  /** What went wrong in the page, if anything. */
  errors: string[];
  stop: () => Promise<void>;
}

const files = (dir: string) => readdirSync(dir, { recursive: true, withFileTypes: true }).filter((e) => e.isFile()).length;

/** Kept samples with all their photos: a build cache can keep the folders and drop the files in them. */
const whole = (kept: string) => existsSync(join(kept, "count")) && readFileSync(join(kept, "count"), "utf8") === String(files(join(kept, "Photos")));

/** Test files run side by side: each makes its own, and the first to finish wins. */
async function keep(kept: string, make: (into: string) => Promise<void>) {
  if (whole(kept)) return;
  const making = `${kept}-${process.pid}`;
  await make(making);
  writeFileSync(join(making, "count"), String(files(join(making, "Photos"))));
  if (!whole(kept)) {
    rmSync(kept, { recursive: true, force: true });
    renameSync(making, kept);
  } else rmSync(making, { recursive: true });
}

function copyFileWithTime(from: string, to: string) {
  copyFileSync(from, to);
  const st = statSync(from);
  utimesSync(to, st.atime, st.mtime);
}

function copyDir(from: string, to: string, linkPhotos = true) {
  mkdirSync(to, { recursive: true });
  for (const entry of readdirSync(from, { withFileTypes: true })) {
    const src = join(from, entry.name);
    const dst = join(to, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === ".photovault" || !linkPhotos) {
        cpSync(src, dst, { recursive: true, preserveTimestamps: true });
      } else {
        copyDir(src, dst, true);
      }
    } else if (linkPhotos && process.platform !== "win32" && entry.name.toLowerCase().endsWith(".jpg")) {
      try {
        linkSync(src, dst);
      } catch {
        copyFileWithTime(src, dst);
      }
    } else {
      copyFileWithTime(src, dst);
    }
  }
}

const copy = (from: string, to: string) => copyDir(from, to, true);

/** Wait until all running jobs finish. */
export const settled = (page: Page) =>
  page.evaluate(async () => {
    while ((await (await fetch("/api/state")).json()).jobs.some((j: any) => j.state === "running")) {
      await new Promise((r) => setTimeout(r, 40));
    }
  });

/** Drawn once, until how they are drawn changes. */
async function drawn(): Promise<string> {
  const from = createHash("sha1").update(readFileSync("../src/samples.rs"));
  for (const clip of readdirSync("../src/clips").sort()) from.update(readFileSync(join("../src/clips", clip)));
  const how = from.digest("hex").slice(0, 12);
  const kept = resolve(`../target/e2e-samples-${how}`);
  await keep(kept, async (making) => {
    const drawn = spawnSync(program, ["samples", making, "--small"], { encoding: "utf8" });
    if (drawn.status !== 0) throw new Error(drawn.stderr);
  });
  return kept;
}

/** The samples as this build of Wayleaf reads them. Reading takes seconds, so it is done once and copied to each test. */
export async function scanned(): Promise<string> {
  const from = await drawn();
  const { mtimeMs, size } = statSync(program);
  const kept = `${from}-read-${Math.round(mtimeMs)}-${size}`;
  await keep(kept, async (making) => {
    copy(from, making);
    const home = mkdtempSync(join(tmpdir(), "wayleaf-e2e-"));
    const { address, key, stop } = await run(home);
    const headers = { "content-type": "application/json", cookie: `wayleaf=${key}` };
    const opened = await fetch(`${address}/api/library`, { method: "POST", headers, body: JSON.stringify({ path: join(making, "Photos") }) });
    if (!opened.ok) throw new Error(await opened.text());
    for (;;) {
      const { jobs } = (await (await fetch(`${address}/api/state`, { headers })).json()) as { jobs: { state: string }[] };
      if (jobs.some((j) => j.state === "failed")) throw new Error(JSON.stringify(jobs));
      if (jobs.length && jobs.every((j) => j.state !== "running")) break;
      await new Promise((r) => setTimeout(r, 30));
    }
    await stop();
    rmSync(home, { recursive: true, force: true });
  });
  return kept;
}

async function run(home: string, env: Record<string, string> = {}) {
  const app: ChildProcess = spawn(program, ["--no-browser", "--port", "0"], {
    env: { ...process.env, SMRITI_ASSET_DIR: join(home, "assets"), WAYLEAF_OFFLINE: "1", ...env, WAYLEAF_HOME: home },
    stdio: "ignore",
  });
  const file = join(home, "WayleafData", "running.json");
  for (let i = 0; i < 500 && !existsSync(file); i++) await new Promise((r) => setTimeout(r, 20));
  const { port, key } = JSON.parse(readFileSync(file, "utf8")) as { port: number; key: string };
  const stop = async () => {
    app.kill();
    await new Promise((r) => app.once("exit", r));
  };
  return { address: `http://127.0.0.1:${port}`, key, stop };
}

/** Something that plays the caption model, and takes this many seconds for each answer. */
export function installModel(home: string, seconds: number) {
  const ai = join(home, "WayleafData", "ai");
  const assistant = join(ai, "assistant");
  mkdirSync(assistant, { recursive: true });
  cpSync("../tests/data/llama-server", join(assistant, "llama-server"));
  chmodSync(join(assistant, "llama-server"), 0o755);
  for (const file of ["Qwen3.5-4B-Q4_K_M.gguf", "Qwen3.5-4B-eyes.gguf", "Hy-MT3-7B-Q4_K_M.gguf"]) writeFileSync(join(ai, file), "");
  answersTake(home, seconds);
}
export const answersTake = (home: string, seconds: number) => writeFileSync(join(home, "WayleafData", "ai", "assistant", "pause"), String(seconds));

/** What makes the small copies of videos, as `./scripts/get_video_tool.sh` got it. */
export function installFilm(home: string) {
  const film = join(home, "WayleafData", "ai", "film");
  mkdirSync(film, { recursive: true });
  symlinkSync(resolve("../target/video-tool/ffmpeg"), join(film, "ffmpeg"));
}

/** People with this many photos each, without a face model. */
export function madeUpPeople(folder: string, groups: number[]) {
  const db = new DatabaseSync(join(folder, ".photovault", "photovault.db"));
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

/** `fresh` is a folder that no Wayleaf has read yet. */
export async function start({ fresh = false, env = {} }: { fresh?: boolean; env?: Record<string, string> } = {}): Promise<Running> {
  const home = mkdtempSync(join(tmpdir(), "wayleaf-e2e-"));
  copy(await (fresh ? drawn() : scanned()), join(home, "Samples"));
  const { address, key, stop } = await run(home, env);
  const browser: Browser = await chromium.launch({ executablePath: chrome, args: ["--no-sandbox"] });
  const page = await browser.newPage({ viewport: { width: 1360, height: 900 } });
  page.setDefaultTimeout(20_000);
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(`${address}/open?key=${key}`);
  return {
    page,
    home,
    photos: join(home, "Samples", "Photos"),
    gpx: join(home, "Samples", "sea-to-sea.gpx"),
    address,
    errors,
    stop: async () => {
      await browser.close();
      await stop();
      rmSync(home, { recursive: true, force: true });
    },
  };
}
