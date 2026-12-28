// Starts a real Wayleaf on drawn samples, and a real browser at it.
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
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

export async function start(env: Record<string, string> = {}): Promise<Running> {
  const home = mkdtempSync(join(tmpdir(), "wayleaf-e2e-"));
  // Drawn once, until how they are drawn changes.
  const how = createHash("sha1").update(readFileSync("../src/samples.rs")).digest("hex").slice(0, 12);
  const kept = resolve(`../target/e2e-samples-${how}`);
  if (!whole(kept)) {
    // Test files run side by side: each draws its own, the first to finish wins.
    const making = `${kept}-${process.pid}`;
    const drawn = spawnSync(program, ["samples", making, "--small"], { encoding: "utf8" });
    if (drawn.status !== 0) throw new Error(drawn.stderr);
    writeFileSync(join(making, "count"), String(files(join(making, "Photos"))));
    if (!whole(kept)) {
      rmSync(kept, { recursive: true, force: true });
      renameSync(making, kept);
    } else rmSync(making, { recursive: true });
  }
  cpSync(kept, join(home, "Samples"), { recursive: true });
  const app: ChildProcess = spawn(program, ["--no-browser", "--port", "0"], {
    env: { ...process.env, SMRITI_ASSET_DIR: join(home, "assets"), WAYLEAF_OFFLINE: "1", ...env, WAYLEAF_HOME: home },
    stdio: "ignore",
  });
  const file = join(home, "WayleafData", "running.json");
  for (let i = 0; i < 100 && !existsSync(file); i++) await new Promise((r) => setTimeout(r, 100));
  const { port, key } = JSON.parse(readFileSync(file, "utf8"));
  const address = `http://127.0.0.1:${port}`;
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
      app.kill();
      await new Promise((r) => app.once("exit", r));
      rmSync(home, { recursive: true, force: true });
    },
  };
}
