// The first page: all photos, one of them large, and a trip from chosen ones.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { start, type Running } from "./start.ts";

let app: Running;
const tiles = () => app.page.locator("[data-at]");
const at = (n: number) => app.page.locator(`[data-at="${n}"]`);

before(async () => {
  app = await start();
  await app.page.evaluate(async (path) => {
    const ask = async (at: string, body?: unknown) =>
      (await fetch(`/api/${at}`, { method: body ? "POST" : "GET", headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined })).json();
    await ask("library", { path });
    while ((await ask("state")).jobs.some((j: any) => j.state === "running")) await new Promise((r) => setTimeout(r, 40));
  }, app.photos);
  await app.page.setViewportSize({ width: 1000, height: 700 });
  await app.page.goto(`${app.address}/`);
  await tiles().first().waitFor();
});
after(() => app?.stop());

const newest = () => app.page.getByRole("heading", { name: "Photos, 13 November 2026" }).waitFor();

test("only what is on screen is drawn, and a day is one press away", async () => {
  const { page } = app;
  await newest();
  assert.ok((await tiles().count()) < 80, "not all 200");
  const rail = page.getByRole("slider", { name: "Go to a day" });
  await rail.focus();
  await page.keyboard.press("End");
  await page.waitForFunction(() => document.querySelector("[role=slider]")!.getAttribute("aria-valuetext") !== "13 November 2026");
  await page.getByRole("heading", { name: `Photos, ${await rail.getAttribute("aria-valuetext")}` }).waitFor();
  await at(202).waitFor();
  await page.keyboard.press("Home");
  await newest();
});

test("one photo, the next by keyboard, and back to where it was", async () => {
  const { page } = app;
  await at(2).click();
  const viewer = page.getByRole("dialog", { name: "Photo" });
  await viewer.getByText(/Tel Aviv/).waitFor();
  await page.waitForFunction(() => document.querySelector<HTMLImageElement>("dialog .picture img")!.src.includes("/sharpest"));
  for (let i = 0; i < 40; i++) await page.keyboard.press("ArrowRight");
  await viewer.getByText("Photo 43 of 203 photos and videos.").waitFor({ state: "attached" });
  await page.goBack();
  await viewer.waitFor({ state: "detached" });
  await page.waitForFunction(() => document.activeElement?.getAttribute("data-at") === "42");
  await page.keyboard.press("ArrowRight");
  await page.waitForFunction(() => document.activeElement?.getAttribute("data-at") === "43");
});

test("coming back from another page shows the same photos", async () => {
  const { page } = app;
  const deep = await page.evaluate(() => scrollY);
  assert.ok(deep > 500);
  await page.getByRole("link", { name: "People" }).click();
  await page.getByRole("heading", { name: "People" }).waitFor();
  await page.goBack();
  await tiles().first().waitFor();
  await page.waitForFunction((was) => Math.abs(scrollY - was) < 2, deep);
});

test("a month from the years", async () => {
  const { page } = app;
  await page.getByRole("button", { name: "Years" }).click();
  await page.getByRole("button", { name: /^July 2026, \d+ photos and videos$/ }).click();
  await page.getByRole("heading", { name: /^Photos, \d+ July 2026$/ }).waitFor();
  assert.equal(await page.getByRole("button", { name: "Days" }).getAttribute("aria-pressed"), "true");
});

test("months and years keep their own headings and rail labels", async () => {
  const { page } = app;
  await page.evaluate(() => scrollTo(0, 0));
  await page.getByRole("button", { name: "Months" }).click();
  await page.getByRole("heading", { name: "Photos, November 2026" }).waitFor();
  const rail = page.getByRole("slider", { name: "Go to a month" });
  assert.equal(await rail.getAttribute("aria-valuetext"), "November 2026");

  await page.getByRole("button", { name: "Years" }).click();
  await page.getByRole("heading", { name: "Photos", exact: true }).waitFor();
  await page.getByRole("button", { name: "Days" }).click();
  await page.getByRole("heading", { name: /^Photos, \d+ \w+ 2026$/ }).waitFor();
});

test("a month of 2,000 photos shows the day while scrolling and dragging on desktop and phone", async () => {
  const { page, address } = app;
  const may2025 = Array.from({ length: 25 }, (_, i) => ({
    day: `2025-05-${String(25 - i).padStart(2, "0")}`,
    ids: Array.from({ length: 80 }, (__, j) => 10_000 + i * 80 + j),
    shapes: Array.from({ length: 80 }, (__, j) => (j % 3 === 0 ? 75 : 150)),
  }));
  // Serve valid sample bytes for synthetic gallery IDs so console errors stay empty.
  const tiny = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==", "base64");
  await page.route("**/api/gallery", (route) => route.fulfill({ json: may2025 }));
  await page.route("**/api/photos/1**", (route) => route.fulfill({ contentType: "image/png", body: tiny }));
  try {
    await page.setViewportSize({ width: 1000, height: 700 });
    await page.goto(`${address}/`);
    await page.getByRole("heading", { name: "Photos, 25 May 2025" }).waitFor();
    const rail = page.getByRole("slider", { name: "Go to a day" });
    await rail.waitFor();

    // Scrolling updates the heading to another day in May 2025.
    await page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight * 0.45));
    await page.waitForFunction(() => {
      const text = document.querySelector("h1")?.textContent ?? "";
      return /^Photos, \d+ May 2025$/.test(text) && text !== "Photos, 25 May 2025";
    });

    // Dragging the rail to the middle shows the day in both bubble and heading.
    const box = (await rail.boundingBox())!;
    await page.mouse.move(box.x + box.width / 2, box.y + box.height * 0.1);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width / 2, box.y + box.height * 0.5, { steps: 6 });
    const bubble = page.locator(".bubble");
    await bubble.waitFor();
    const midBubble = (await bubble.textContent())!.trim();
    assert.match(midBubble, /^\d+ May 2025$/);
    await page.getByRole("heading", { name: `Photos, ${midBubble}` }).waitFor();

    // Dragging to the bottom lands on 1 May 2025 in both bubble and heading.
    await page.mouse.move(box.x + box.width / 2, box.y + box.height - 2, { steps: 4 });
    await page.waitForFunction(() => document.querySelector(".bubble")?.textContent?.trim() === "1 May 2025");
    await page.getByRole("heading", { name: "Photos, 1 May 2025" }).waitFor();
    await page.mouse.up();

    // Phone widths: no overflow, unclipped day heading, rail handle drags inside the viewport.
    for (const width of [375, 360]) {
      await page.setViewportSize({ width, height: 667 });
      // Wait for PhotoGrid's resize restore effect to finish before jumping to the top.
      await page.waitForFunction((w) => document.querySelector(".photos")!.clientWidth <= w, width);
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      await page.evaluate(() => scrollTo(0, 0));
      await page.getByRole("heading", { name: "Photos, 25 May 2025" }).waitFor();
      await page.waitForTimeout(100);
      const fit = await page.evaluate(() => {
        const h1 = document.querySelector("h1")!;
        return {
          overflow: document.documentElement.scrollWidth > window.innerWidth,
          clipped: h1.scrollWidth > h1.clientWidth + 1,
        };
      });
      assert.deepEqual(fit, { overflow: false, clipped: false }, `width ${width}`);

      await page.evaluate(() => scrollTo(0, 600));
      await rail.waitFor();
      const phoneBox = (await rail.boundingBox())!;
      const handleY = await page.evaluate(() => {
        const r = document.querySelector(".here")!.getBoundingClientRect();
        return r.top + r.height / 2;
      });
      const x = phoneBox.x + phoneBox.width - 10;
      await page.mouse.move(x, handleY);
      await page.mouse.down();
      await page.mouse.move(x, phoneBox.y + phoneBox.height * 0.6, { steps: 6 });
      await bubble.waitFor();
      const bText = (await bubble.textContent())!.trim();
      assert.match(bText, /^\d+ May 2025$/);
      const bBox = (await bubble.boundingBox())!;
      assert.ok(bBox.x >= 0 && bBox.x + bBox.width <= width, `bubble inside viewport at ${width}`);
      assert.ok(bBox.y >= 0 && bBox.y + bBox.height <= 667, `bubble height inside viewport at ${width}`);
      await page.getByRole("heading", { name: `Photos, ${bText}` }).waitFor();
      await page.mouse.up();
    }
  } finally {
    await page.goto("about:blank");
    await page.unroute("**/api/photos/1**");
    await page.unroute("**/api/gallery");
    await page.setViewportSize({ width: 1000, height: 700 });
    await page.goto(`${address}/`);
    await tiles().first().waitFor();
    await page.getByRole("button", { name: "Years" }).click();
    await page.getByRole("button", { name: /^July 2026, \d+ photos and videos$/ }).click();
    await page.getByRole("heading", { name: /^Photos, \d+ July 2026$/ }).waitFor();
  }
});

test("choose photos and make a trip, which then shows on the photo", async () => {
  const { page } = app;
  await page.getByRole("button", { name: "Choose photos" }).click();
  // From July, where the page is. Shift takes all between.
  const first = Number(await page.evaluate(() => [...document.querySelectorAll<HTMLElement>("[data-at]")].find((e) => e.getBoundingClientRect().top > 80)!.dataset.at));
  await at(first).click();
  await at(first + 4).click({ modifiers: ["Shift"] });
  await page.getByText("5 chosen").waitFor();
  await at(first + 1).click();
  await page.getByText("4 chosen").waitFor();
  await page.getByRole("button", { name: "Make a trip" }).click();
  await page.getByLabel("Trip name").fill("Chosen by hand");
  await page.getByRole("button", { name: "Make trip" }).click();
  await page.waitForURL(/\/trip\//);
  assert.equal(await page.evaluate(async () => (await (await fetch(`/api/trips/${location.pathname.split("/").at(-1)}`)).json()).days.flatMap((d: any) => d.photos).length), 4);

  await page.getByRole("link", { name: "Photos" }).click();
  await at(first).click();
  await page.getByRole("dialog", { name: "Photo" }).getByRole("link", { name: "Chosen by hand" }).click();
  await page.waitForURL(/\/trip\//);
  assert.deepEqual(app.errors, []);
});
