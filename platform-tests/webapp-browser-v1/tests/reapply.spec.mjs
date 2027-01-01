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
    expect(await response.json()).toEqual({ id: 1, ...fields });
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
    async function remote(fields, tag) {
      const csrf = await page.request.get(url("api/session/csrf"));
      const other = await page.request.put(row, {
        headers: { "x-csrf-token": (await csrf.json()).token, [guard]: tag }, data: fields,
      });
      expect(other.status()).toBe(200);
      return stored(fields);
    }
    const latestTag = await remote(latest, openedTag);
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
    await check({ changes, reapply, message, note, urgent, writes, openedTag, latestTag, save, stored, unchanged, remote });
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

test("Tickets reapply requires reviewed choices for every conflicting draft value", async ({ page }) => {
  await staleTicket(page, async ({ changes, reapply, message, note, writes, latestTag, save, stored, unchanged, remote }) => {
    const localNote = 'Local "A"';
    const revised = "New <b>draft</b>\nSecond line";
    const field = name => changes.getByRole("group", { name, exact: true });
    const mineChoice = group => group.getByRole("radio", { name: /Keep mine/ });
    const latestChoice = group => group.getByRole("radio", { name: /Use latest/ });
    const body = field("Message"), code = field("Note code");
    const reviewed = async (group, draft, current) => {
      await expect(group.locator("legend")).toBeVisible();
      const text = await group.textContent();
      expect(text).toContain(JSON.stringify(draft));
      expect(text).toContain(JSON.stringify(current));
      await expect(mineChoice(group)).not.toBeChecked();
      await expect(latestChoice(group)).not.toBeChecked();
    };

    await note.fill(localNote);
    await reapply.click();
    await expect(changes).toContainText("Both edits changed Message");
    await reviewed(body, mine, latest.message);
    await reviewed(code, localNote, latest.note_code);

    // One decision cannot silently settle another field.
    await mineChoice(body).check();
    await reapply.click();
    await expect(mineChoice(body)).toBeChecked();
    await reviewed(code, localNote, latest.note_code);
    await expect(message).toHaveValue(mine);
    await expect(note).toHaveValue(localNote);

    // Only the decision for the changed draft must be reconsidered.
    await latestChoice(code).check();
    await message.fill(revised);
    await reapply.click();
    await reviewed(body, revised, latest.message);
    await expect(body.locator("b").filter({ hasText: "draft" })).toHaveCount(0);
    await expect(latestChoice(code)).toBeChecked();
    await expect(note).toHaveValue(localNote);

    // A new comparison starts a new review even for the same stored row.
    await mineChoice(body).check();
    await changes.getByRole("button", { name: "Compare changes" }).click();
    await expect(body).toHaveCount(0);
    await reapply.click();
    await reviewed(body, revised, latest.message);
    await reviewed(code, localNote, latest.note_code);
    await mineChoice(body).check();
    await latestChoice(code).check();
    await reapply.click();
    await expect(changes).toHaveCount(0);
    await expect(message).toHaveValue(revised);
    await expect(note).toHaveValue(" B\nC ");
    expect(writes).toHaveLength(1);
    unchanged();

    // Save sends the exact reviewed CRLF and guard, so a newer edit wins.
    const newer = { ...latest, urgent: true };
    const newTag = await remote(newer, latestTag);
    expect(newTag).not.toBe(latestTag);
    await save(412, latestTag, { ...latest, message: revised });
    await expect(message).toHaveValue(revised);
    await expect(note).toHaveValue(" B\nC ");
    expect(await stored(newer)).toBe(newTag);
  });
});

test("Interrupted ticket save compares stored values before reviewed reapply", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_TICKETS_ROOT to the tickets.spx projection");
  const fixture = await start(root, {
    version: 1, rows: { ticket: [{ id: "1", ...initial }] }, next: { ticket: "2" },
  });
  const url = path => new URL(path, fixture.baseURL).href;
  const row = url("api/ticket/1");
  const button = name => page.getByRole("button", { name, exact: true });
  const message = page.getByLabel("Message", { exact: true });
  const urgent = page.getByLabel("Urgent", { exact: true });
  let writes = 0;
  page.on("request", req => { if (req.url() === row && req.method() === "PUT") writes++; });
  try {
    await page.goto(url("#/ticket/1/edit"));
    await expect(message).toHaveValue(initial.message);
    await message.fill(mine);
    await page.route(row, async route => {
      if (route.request().method() !== "PUT") return route.continue();
      const response = await route.fetch();
      expect(response.status()).toBe(200);
      await route.abort();
    }, { times: 1 });
    await button("Save").click();
    await expect(button("Compare changes")).toBeVisible();
    expect(writes).toBe(1);

    const saved = await page.request.get(row);
    expect((await saved.json()).message).toBe(mine);
    const csrf = await page.request.get(url("api/session/csrf"));
    const remote = await page.request.put(row, {
      headers: { "x-csrf-token": (await csrf.json()).token, [guard]: saved.headers()["x-semaprax-row"] },
      data: { ...initial, message: mine, urgent: true },
    });
    expect(remote.status()).toBe(200);

    await page.route(row, route => route.fulfill({ status: 200, contentType: "application/json", body: "{broken" }), { times: 1 });
    await button("Compare changes").click();
    await expect(page.getByText("Could not compare changes.")).toBeVisible();
    await expect(button("Reapply my edits")).toHaveCount(0);
    await button("Compare changes").click();
    await expect(page.getByText("Stored values differ from your submission.")).toBeVisible();
    await expect(button("Reapply my edits")).toBeVisible();
    await button("Reapply my edits").click();
    await expect(message).toHaveValue(mine);
    await expect(urgent).toBeChecked();
    expect(writes).toBe(1);
    await button("Save").click();
    await expect(page).toHaveURL(/#\/ticket\/1$/);
    expect(writes).toBe(2);
    expect(await (await page.request.get(row)).json()).toEqual({ id: 1, ...initial, message: mine, urgent: true });
  } finally { await stop(fixture); }
});
