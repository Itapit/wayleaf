// A trip makes itself while the person goes on. The caption model is played by a small stand-in.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { answersTake, installModel, start, type Running } from "./start.ts";

let app: Running;
const api = (path: string, body?: unknown, method = "POST") =>
  app.page.evaluate(
    async ([path, body, method]) => {
      const r = await fetch(`/api/${path}`, { method: method as string, headers: { "content-type": "application/json" }, body: body === null ? undefined : JSON.stringify(body) });
      return r.json();
    },
    [path, body ?? null, method] as const,
  );
const site = () => app.page.frameLocator("main iframe:not(.behind)");
/** Without a change that crossed a caption: the browser notes that it was refused, and the page puts the two together. */
const wrong = () => app.errors.filter((e) => !e.includes("409"));
const line = () => app.page.locator(".making");

before(async () => {
  app = await start();
  await api("library", { path: app.photos });
  await app.page.evaluate(async () => {
    while ((await (await fetch("/api/state")).json()).jobs.some((j: any) => j.state === "running")) await new Promise((r) => setTimeout(r, 200));
  });
  // Something to say about every photo.
  const { library } = await api("state", undefined, "GET");
  const days = await api("gallery", undefined, "GET");
  await api(`favourites?of=${encodeURIComponent(library.id)}`, { photos: days.flatMap((d: any) => d.ids), yes: true });
  installModel(app.home, 1);
  await api("settings", { caption_model: "small" }, "PUT");
});
after(() => app?.stop());

test("a trip makes its site and captions by itself, and what is typed meanwhile stays", async () => {
  const { page } = app;
  await page.goto(`${app.address}/trips`);
  await page.getByRole("button", { name: "Make this trip" }).first().click();
  await line().getByText("Writing captions for").waitFor();
  await site().locator("main").waitFor();
  assert.equal(await page.getByRole("button", { name: /Write/ }).count(), 0);

  // Word after word while captions come in, each of them saved.
  const story = page.locator('[data-word="day-1-text"]');
  await story.click();
  for (const word of ["We", " swam", " before", " breakfast", " and", " again", " after"]) {
    await story.pressSequentially(word);
    await page.waitForTimeout(600);
  }
  await page.getByText("Saved", { exact: true }).waitFor();
  assert.equal(await story.inputValue(), "We swam before breakfast and again after");
  await page.locator(".caption").first().waitFor();
  // The site has it without waiting for the captions.
  await site().getByText("We swam before breakfast and again after").waitFor();
  await line().waitFor();

  // Undo takes back the typing, and no caption.
  const captions = () => page.locator(".caption").count();
  const some = await captions();
  await page.getByRole("button", { name: "Undo" }).click();
  await page.waitForFunction(() => document.querySelector<HTMLTextAreaElement>('[data-word="day-1-text"]')?.value !== "We swam before breakfast and again after");
  assert.ok((await captions()) >= some);
  await page.getByRole("button", { name: "Redo" }).click();
  await page.getByText("Saved", { exact: true }).waitFor();

  // Elsewhere in the app it goes on, and says when it is done.
  const trip = new URL(page.url()).pathname;
  await page.getByRole("link", { name: "Photos", exact: true }).click();
  await line().waitFor();
  answersTake(app.home, 0);
  await page.getByText(/is ready\.$/).waitFor();
  await line().waitFor({ state: "detached" });
  await page.getByRole("button", { name: "Open", exact: true }).click();
  await page.waitForURL(`**${trip}`);
  await page.getByRole("button", { name: "Write them again" }).waitFor();
  const written = await page.locator(".caption").first().innerText();
  await site().getByText(written).first().waitFor();
  await site().getByText("We swam before breakfast and again after").waitFor();
  assert.deepEqual(wrong(), []);
});

test("it can be stopped, and goes on when asked", async () => {
  const { page } = app;
  answersTake(app.home, 1);
  await page.goto(`${app.address}/trips`);
  await page.getByRole("button", { name: "Make this trip" }).first().click();
  await page.locator(".caption").first().waitFor();
  await line().getByRole("button", { name: "Stop", exact: true }).click();
  await line().waitFor({ state: "detached" });
  const some = await page.locator(".caption").count();
  answersTake(app.home, 0);
  await page.getByRole("button", { name: "Go on writing" }).click();
  await page.getByRole("button", { name: "Write them again" }).waitFor();
  assert.ok((await page.locator(".caption").count()) > some);

  // One photo, without anything else.
  await page.locator("[data-index]:not(:has(.caption))").first().click();
  await page.getByRole("button", { name: "Write a caption" }).click();
  await page.getByText("Edit it to make it yours.").waitFor();
  // Taken away, it stays away.
  await page.getByLabel("Caption").fill("");
  await page.getByText("Saved", { exact: true }).waitFor();
  await page.getByRole("button", { name: "Write a caption" }).waitFor();
  assert.deepEqual(wrong(), []);
});
