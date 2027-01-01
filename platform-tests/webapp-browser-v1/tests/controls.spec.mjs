import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

test("Tickets keeps hints, validation and multiline values attached to the right fields", async ({ page }) => {
  const root = process.env.SEMAPRAX_TICKETS_ROOT;
  test.skip(!root, "set SEMAPRAX_TICKETS_ROOT to the tickets.spx projection");
  const legacy = { contact: "old@example.test", message: "Earlier", note_code: " A\r\nB ", urgent: false };
  const fixture = await start(root, {
    version: 1, rows: { ticket: [{ id: "1", ...legacy }] }, next: { ticket: "2" },
  });
  const url = path => new URL(path, fixture.baseURL).href;
  const form = page.locator("#main form");
  const controls = form.locator("input, textarea");
  const [contact, message, note, urgent] = [0, 1, 2, 3].map(i => controls.nth(i));
  const contactHint = "We reply to this address.";
  const messageHint = "Include <b>literal</b> text and line breaks.";
  const button = name => page.getByRole("button", { name, exact: true });
  const edit = page.getByRole("link", { name: "Edit", exact: true });
  const writes = [], errors = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("request", r => {
    if (["POST", "PUT"].includes(r.method()) && r.url().startsWith(url("api/ticket"))) {
      writes.push(r.postDataJSON());
    }
  });
  const checkRow = async (id, fields) => {
    await expect(page).toHaveURL(url("#/ticket/" + id));
    await expect(edit).toBeVisible();
    const response = await page.request.get(url("api/ticket/" + id));
    expect(response.status()).toBe(200);
    expect(await response.json()).toEqual({ id, ...fields });
  };
  try {
    await page.goto(url("#/ticket"));
    await page.getByRole("link", { name: "+ New Ticket", exact: true }).click();
    await expect(controls).toHaveCount(4);
    await expect(contact).toHaveAccessibleName("Contact email");
    await expect(contact).toHaveJSProperty("type", "text");
    await expect(contact).toHaveAttribute("inputmode", "email");
    await expect(contact).toHaveAccessibleDescription(contactHint);
    await expect(message).toHaveAccessibleName("Message");
    await expect(message).toHaveJSProperty("tagName", "TEXTAREA");
    await expect(message).toHaveJSProperty("rows", 4);
    await expect(message).toHaveAccessibleDescription(messageHint);
    await expect(form.getByText(messageHint, { exact: true })).toBeVisible();
    await expect(form.locator("b")).toHaveCount(0);
    await expect(note).toHaveAccessibleName("Note code");
    await expect(note).toHaveJSProperty("type", "text");
    await expect(urgent).toHaveAccessibleName("Urgent");
    await expect(urgent).toHaveRole("checkbox");
    await expect(urgent).toHaveAttribute("aria-describedby", /\S+/);
    await expect(urgent).toHaveAccessibleDescription("Use for service outages.");

    await contact.fill("missing-at");
    await button("Create").click();
    await expect(contact).toBeFocused();
    for (const [control, hint, rule] of [
      [contact, contactHint, /string_contains/], [message, messageHint, /string_len/],
    ]) {
      await expect(control).toHaveAttribute("aria-invalid", "true");
      await expect(control).toHaveAttribute("aria-describedby", /\S+\s+\S+/);
      await expect(control).toHaveAccessibleDescription(rule);
      await expect(control).toHaveAccessibleDescription(new RegExp(hint.replaceAll(".", "\\.")));
    }
    expect(writes).toEqual([]);

    const created = {
      contact: " user@example.test ", message: "  first line\n\nsecond line  ", note_code: "  A-19  ", urgent: true,
    };
    await contact.fill(created.contact);
    await message.fill(created.message);
    await note.fill(created.note_code);
    await urgent.check();
    await button("Create").click();
    await checkRow(2, created);

    await edit.click();
    await expect(contact).toHaveValue(created.contact);
    await expect(message).toHaveValue(created.message);
    await expect(message).toHaveAccessibleDescription(messageHint);
    await expect(note).toHaveJSProperty("type", "text");
    await expect(note).toHaveValue(created.note_code);
    await expect(urgent).toBeChecked();
    const changed = { ...created, message: "  revised\n  indented\n", urgent: false };
    await message.fill(changed.message);
    await urgent.uncheck();
    await button("Save").click();
    await checkRow(2, changed);

    // An explicit single-line control must still preserve stored CRLF on unrelated edits.
    await page.goto(url("#/ticket/1/edit"));
    await expect(note).toHaveAccessibleName("Note code");
    await expect(note).toHaveJSProperty("tagName", "TEXTAREA");
    await expect(note).toHaveValue(" A\nB ");
    await urgent.check();
    await button("Save").click();
    const preserved = { ...legacy, urgent: true };
    await checkRow(1, preserved);
    expect(writes).toEqual([created, changed, preserved]);
    expect(errors).toEqual([]);
  } finally { await stop(fixture); }
});
