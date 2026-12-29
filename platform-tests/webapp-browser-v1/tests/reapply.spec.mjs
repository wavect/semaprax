import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_TICKETS_ROOT;
const initial = { contact: "owner@example.test", message: "Opened", note_code: "A", urgent: false };
const latest = { ...initial, message: "Stored by someone else", note_code: " B\r\nC " };
const mine = "My draft";
const guard = "x-semaprax-if-row";

async function staleTicket(page, check) {
  test.skip(!root, "set SEMAPRAX_TICKETS_ROOT to the tickets.spx projection");
  const fixture = await start(root, {
    version: 1, rows: { ticket: [{ id: "1", ...initial }] }, next: { ticket: "2" },
  });
  const url = path => new URL(path, fixture.baseURL).href;
  const row = url("api/ticket/1");
  const button = name => page.getByRole("button", { name, exact: true });
  const changes = page.getByRole("region", { name: "Stored changes" });
  const reapply = changes.getByRole("button", { name: "Reapply my edits", exact: true });
  const message = page.getByLabel("Message", { exact: true });
  const note = page.getByLabel("Note code", { exact: true });
  const urgent = page.getByLabel("Urgent", { exact: true });
  const snapshot = () => readFileSync(join(fixture.dataDir, "state.json"), "utf8");
  const writes = [], errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("request", req => {
    if (req.method() !== "GET") writes.push(req);
  });
  async function save(status, expectedTag, fields) {
    const before = writes.length;
    const [response] = await Promise.all([
      page.waitForResponse(r => r.url() === row && r.request().method() === "PUT"),
      button("Save").click(),
    ]);
    expect(response.status()).toBe(status);
    expect(writes).toHaveLength(before + 1);
    expect(response.request().headers()[guard]).toBe(expectedTag);
    expect(response.request().postDataJSON()).toEqual(fields);
  }
  async function stored(fields) {
    const response = await page.request.get(row);
    expect(response.status()).toBe(200);
    expect(await response.json()).toEqual({ id: "1", ...fields });
    const tag = response.headers()["x-semaprax-row"];
    expect(tag).toMatch(/^[a-f0-9]{64}$/);
    return tag;
  }
  try {
    await page.goto(url("#/ticket/1/edit"));
    await expect(message).toHaveValue(initial.message);
    await message.fill(mine);
    const openedTag = await stored(initial);
    // A separate HTTP client changes two fields while the browser is editing.
    const csrf = await page.request.get(url("api/session/csrf"));
    const other = await page.request.put(row, {
      headers: { "x-csrf-token": (await csrf.json()).token, [guard]: openedTag }, data: latest,
    });
    expect(other.status()).toBe(200);
    const latestTag = await stored(latest);
    expect(latestTag).not.toBe(openedTag);
    const committed = snapshot();
    const unchanged = () => expect(snapshot()).toBe(committed);
    await save(412, openedTag, { ...initial, message: mine });
    await expect(reapply).toHaveCount(0);
    await changes.getByRole("button", { name: "Compare changes" }).click();
    await expect(changes).toContainText(latest.message);
    await expect(reapply).toBeVisible();
    expect(writes).toHaveLength(1);
    unchanged();
    await check({ changes, reapply, message, note, urgent, writes, openedTag, latestTag, save, stored, unchanged });
    expect(writes).toHaveLength(2);
    expect(errors).toEqual([]);
  } finally { await stop(fixture); }
}

test("Tickets reapply reads the current draft and preserves stored CRLF until explicit Save", async ({ page }) => {
  await staleTicket(page, async ({ changes, reapply, message, note, urgent, writes, latestTag, save, stored, unchanged }) => {
    await reapply.click();
    await expect(changes).toContainText("Both edits changed Message");
    await expect(message).toHaveValue(mine);
    await expect(note).toHaveValue(initial.note_code);
    await expect(urgent).not.toBeChecked();

    // Resolve the overlap and add an independent edit after the comparison.
    await message.fill(latest.message);
    await urgent.check();
    await reapply.click();
    await expect(note).toHaveValue(" B\nC ");
    await expect(message).toHaveValue(latest.message);
    await expect(urgent).toBeChecked();
    expect(writes).toHaveLength(1);
    expect(await stored(latest)).toBe(latestTag);
    unchanged();

    const merged = { ...latest, urgent: true };
    await save(200, latestTag, merged);
    await expect(page).toHaveURL(/#\/ticket\/1$/);
    await stored(merged);
  });
});

test("Tickets reapply rejects an invalid draft and a conflict without replacing the original guard", async ({ page }) => {
  await staleTicket(page, async ({ changes, reapply, message, note, writes, openedTag, save, stored, unchanged }) => {
    const contact = page.getByLabel("Contact email", { exact: true });
    await contact.fill("missing-at");
    await reapply.click();
    await expect(changes).toContainText("Check your draft");
    await expect(contact).toHaveValue("missing-at");
    await expect(message).toHaveValue(mine);
    await contact.fill(initial.contact);
    await reapply.click();
    await expect(changes).toContainText("Both edits changed Message");
    await expect(note).toHaveValue(initial.note_code);
    expect(writes).toHaveLength(1);
    await save(412, openedTag, { ...initial, message: mine });
    await expect(message).toHaveValue(mine);
    await stored(latest);
    unchanged();
  });
});
