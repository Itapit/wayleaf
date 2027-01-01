// Another device at home: it types the code, looks at everything, and finds nothing to change.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import type { Page } from "playwright-core";
import { madeUpPeople, start, type Running } from "./start.ts";

let app: Running;
let phone: Page;
let door: string;
let many = 0;
const errors: string[] = [];
const nav = (page: Page, name: string) => page.getByRole("navigation").getByRole("link", { name }).click();

before(async () => {
  app = await start();
  many = await app.page.evaluate(async (path) => {
    const ask = async (at: string, body?: unknown) =>
      (await fetch(`/api/${at}`, { method: body ? "POST" : "GET", headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined })).json();
    const settled = async () => {
      for (;;) {
        const { jobs, making } = await ask("state");
        if (!making.now && !making.waiting.length && !jobs.some((j: any) => j.state === "running")) return;
        await new Promise((r) => setTimeout(r, 60));
      }
    };
    await ask("library", { path });
    await settled();
    await ask("trips", { journey: (await ask("found"))[0].id });
    await settled();
    // Its site is made in a job of its own.
    while (!(await ask("trips"))[0].built) await new Promise((r) => setTimeout(r, 60));
    const { id } = (await ask("state")).library;
    const [day] = await ask("gallery");
    await ask(`albums?of=${id}`, { name: "הים שלנו", photos: day.ids });
    return day.ids.length;
  }, app.photos);
  madeUpPeople(app.photos, [7, 6]);
  // The first has a name and a birthday.
  await app.page.evaluate(async () => {
    const { people } = await (await fetch("/api/people")).json();
    const body = JSON.stringify({ name: "Dana", birthday: "05-12" });
    await fetch(`/api/people/${people[0].id}`, { method: "PUT", headers: { "content-type": "application/json" }, body });
  });
});
after(() => app?.stop());

test("the switch in Settings shows an address and a code", async () => {
  const { page } = app;
  await page.goto(`${app.address}/settings`);
  const box = page.getByRole("switch");
  assert.equal(await box.isChecked(), false);
  await box.click();
  await page.getByRole("button", { name: "Add a device" }).click();
  const { port, addresses } = await page.evaluate(async () => (await fetch("/api/devices")).json());
  // None where the test runs on a machine without a home network.
  if (addresses.length) assert.equal(await page.locator(".devices .address").innerText(), addresses[0]);
  else await page.getByText("isn't on a home network").waitFor();
  for (const address of addresses) assert.match(address, new RegExp(`^http://(10|172|192)[\\d.]+:${port}$`));
  door = `http://127.0.0.1:${port}`;
  assert.match(await page.locator(".code strong").innerText(), /^\d{3} \d{3}$/);
});

test("a phone types the code, and is on the list", async () => {
  const context = await app.page.context().browser()!.newContext({
    viewport: { width: 390, height: 844 },
    hasTouch: true,
    userAgent: "Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36 Chrome/143.0 Mobile Safari/537.36",
  });
  phone = await context.newPage();
  phone.setDefaultTimeout(20_000);
  phone.on("pageerror", (e) => errors.push(e.message));
  await phone.goto(door);
  const code = await app.page.locator(".code strong").innerText();
  await phone.getByLabel("Code").fill(code === "111 111" ? "222222" : "111111");
  await phone.getByRole("button", { name: "Open Wayleaf" }).click();
  await phone.getByText("That isn't the code. Try again.").waitFor();
  await phone.getByLabel("Code").fill(code);
  await phone.getByRole("button", { name: "Open Wayleaf" }).click();
  await phone.locator("[data-at] img").first().waitFor();
  await app.page.locator(".devices li", { hasText: "Android phone" }).waitFor();
  await app.page.getByRole("button", { name: "Add a device" }).waitFor();
});

/** Every control on the page, by name. */
const controls = () => phone.locator("button:visible, a:visible, input:visible, select:visible").evaluateAll((all) => all.map((n) => n.getAttribute("aria-label") ?? n.textContent!.trim()));
const changing = /choose|new |edit|favourite$|add |look for|settings|remove|delete|find|full reading|this isn't/i;

test("it looks at everything, and nothing there changes anything", async () => {
  assert.deepEqual((await controls()).filter((c) => changing.test(c)), []);
  // Opened large, it gets the sharp copy.
  await phone.locator("[data-at='1']").click();
  const viewer = phone.getByRole("dialog", { name: "Photo" });
  await viewer.locator("img[src*=sharpest]").waitFor();
  await viewer.getByRole("button", { name: "Details" }).click();
  await viewer.getByRole("heading", { name: "File" }).waitFor();
  assert.deepEqual((await controls()).filter((c) => changing.test(c)), []);
  await phone.keyboard.press("f");
  await viewer.getByRole("button", { name: "Close", exact: true }).click();
  assert.equal(await app.page.evaluate(async () => (await (await fetch("/api/favourites")).json()).length), 0);

  for (const place of ["Albums", "People", "Trips"]) {
    await nav(phone, place);
    await phone.locator("main h1").waitFor();
    assert.deepEqual((await controls()).filter((c) => changing.test(c)), [], place);
  }
  await nav(phone, "People");
  await phone.getByRole("link", { name: "Dana, 7 photos" }).click();
  await phone.getByText("Birthday on 12 May").waitFor();
  await phone.locator(".photos button").first().click();
  await phone.getByRole("dialog").locator("img").waitFor();
  assert.deepEqual((await controls()).filter((c) => changing.test(c)), []);
  await phone.keyboard.press("Escape");
  await nav(phone, "Trips");
  await phone.locator(".made a").first().click();
  const site = phone.frameLocator("main iframe:not(.behind)");
  await site.locator("h1").first().waitFor();
  assert.deepEqual((await controls()).filter((c) => changing.test(c)), []);
  await nav(phone, "Albums");
  await phone.getByText("הים שלנו").click();
  await phone.waitForFunction((many) => document.querySelectorAll("[data-at]").length === many, many);
  // Where the main computer has Settings there is nothing here.
  await phone.goto(`${door}/settings`);
  await phone.locator("[data-at] img").first().waitFor();
});

test("what changes on the main computer shows, and a removed device is out", async () => {
  await phone.goto(`${door}/albums`);
  await phone.getByText("הים שלנו").waitFor();
  await app.page.evaluate(async () => {
    const { id } = (await (await fetch("/api/state")).json()).library;
    await fetch(`/api/albums?of=${id}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ name: "Later" }) });
  });
  await phone.getByText("Later").waitFor();
  await app.page.getByRole("button", { name: "Remove Android phone" }).click();
  await phone.getByRole("heading", { name: "Look at the photos here" }).waitFor();
  assert.deepEqual(errors, []);
});
