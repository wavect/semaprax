import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_FLAGS_ROOT;
test("summary counts true flags and renders hostile markup as text", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_FLAGS_ROOT to the flags.spx projection");
  const fixture = await start(resolve(root));
  const url = (hash) => new URL(hash, fixture.baseURL).href;
  const label = "Note <img src=x onerror=alert(1)> & details";
  const note = page.getByRole("textbox", { name: label, exact: true });
  const enabled = page.getByRole("checkbox", { name: "Enabled", exact: true });
  const form = async () => {
    await expect(page.locator("form label")).toHaveText([label, "Enabled"]);
    await expect(page.locator("form img")).toHaveCount(0);
    await expect(note).toBeVisible();
    await expect(enabled).toBeVisible();
  };
  const writes = [];
  page.on("request", (req) => {
    if (["POST", "PUT"].includes(req.method())) writes.push([req.method(), req.url(), req.postData()]);
  });
  try {
    for (const [id, active, count] of [[1, false, 0], [2, true, 1], [3, true, 2]]) {
      await page.goto(url("#/flag/new"));
      await form();
      await expect(note).toHaveValue("<img src=x onerror=alert(1)> & draft");
      await expect(enabled).toBeChecked();
      await enabled.setChecked(active);
      if (id === 1) {
        await note.fill("");
        await page.getByRole("button", { name: "Create" }).click();
        await expect(note).toHaveAccessibleDescription(/string_len\(note\) > 0/);
        await expect(note).toHaveValue("");
        await expect(enabled).not.toBeChecked();
        expect(writes).toEqual([]);
      }
      await note.fill("Flag " + id);
      await page.getByRole("button", { name: "Create" }).click();
      await expect(page).toHaveURL(url("#/flag/" + id));
      expect(writes).toEqual([["POST", url("api/flag"), JSON.stringify({ active, note: "Flag " + id })]]);
      writes.length = 0;
      const totals = page.waitForResponse(url("api/~dashboard"));
      await page.goto(url("#/"));
      const response = await totals;
      expect(response.request().headers()["x-semaprax-session"]).toBeUndefined();
      expect(await response.json()).toEqual({ flag: { inputs: { count_active: String(count) } } });
      const card = page.locator(".summary");
      await expect(card.getByRole("heading")).toHaveText("<img src=x onerror=alert(1)> & active flags");
      await expect(card.locator("img")).toHaveCount(0);
      await expect(card.locator(".big")).toHaveText(String(count));
    }
    await page.goto(url("#/flag/1/edit"));
    await form();
    await expect(note).toHaveValue("Flag 1");
    await expect(enabled).not.toBeChecked();
    await page.goto(url("#/flag/3/edit"));
    await form();
    await expect(note).toHaveValue("Flag 3");
    await expect(enabled).toBeChecked();
    await enabled.uncheck();
    await note.fill("Changed");
    await page.getByRole("button", { name: "Save" }).click();
    await expect(page).toHaveURL(url("#/flag/3"));
    expect(writes).toEqual([["PUT", url("api/flag/3"), '{"active":false,"note":"Changed"}']]);
    const stored = await page.request.get(url("api/flag/3"));
    expect(await stored.json()).toEqual({ id: 3, active: false, note: "Changed" });
    await page.goto(url("#/"));
    await expect(page.locator(".summary .big")).toHaveText("1");
  } finally { await stop(fixture); }
});
